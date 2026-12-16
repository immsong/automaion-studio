//! Job 정의를 `jobs/<job_id>/job.json`에 두고 목록과 상세를 제공한다.
//!
//! Job ID는 디렉터리 이름이다. 한 번 만들면 바꾸지 않고, 표시 이름만 수정한다.
//! 같은 Job의 수정·삭제와 Snapshot 로드는 서로 겹치지 않게 잠근다.
//! 잠금은 Snapshot을 만드는 동안만 잡고, Run이 실행되는 동안에는 놓는다.
//! 대기 중인 Run은 여기서 지우지 않는다. Run 기록은 Job 디렉터리 밖에 있다.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use thiserror::Error;

use super::{Job, JobId};

const JOB_FILE: &str = "job.json";

#[derive(Debug, Error)]
pub enum JobStoreError {
    #[error("job {id} was not found")]
    NotFound { id: JobId },

    #[error("job {id} already exists")]
    AlreadyExists { id: JobId },

    #[error("job directory `{directory}` does not match job id `{id}`")]
    IdMismatch { directory: String, id: String },

    #[error("job id `{id}` is duplicated")]
    DuplicateId { id: String },

    #[error("job {id} image `{reference}` was not found")]
    MissingImage { id: JobId, reference: String },

    #[error("image reference `{reference}` for job {id} escapes the images directory")]
    ImageEscape { id: JobId, reference: String },

    #[error("job definition {path} is missing")]
    MissingDefinition { path: PathBuf },

    #[error("invalid job {path}: {message}")]
    InvalidJob { path: PathBuf, message: String },

    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to create directory {path}: {source}")]
    CreateDirectory {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to delete job {id}: {source}")]
    Delete { id: JobId, source: std::io::Error },

    #[error("job {id} image reference `{reference}` is invalid: {message}")]
    InvalidImageReference {
        id: JobId,
        reference: String,
        message: String,
    },

    #[error("job {id} image `{reference}` is not a loadable PNG: {message}")]
    InvalidPng {
        id: JobId,
        reference: String,
        message: String,
    },

    #[error("job {id} has an image file name that is not Unicode")]
    InvalidImageName { id: JobId },

    #[error("failed to delete image `{reference}` for job {id}: {source}")]
    DeleteImage {
        id: JobId,
        reference: String,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobProblem {
    directory: String,
    message: String,
}

impl JobProblem {
    pub fn directory(&self) -> &str {
        &self.directory
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

/// 읽어 들인 Job과, 디렉터리마다 발견한 정의 오류.
#[derive(Debug, Clone, PartialEq)]
pub struct JobList {
    jobs: Vec<Job>,
    problems: Vec<JobProblem>,
}

impl JobList {
    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    pub fn problems(&self) -> &[JobProblem] {
        &self.problems
    }
}

struct CatalogEntry {
    directory_name: String,
    job: Job,
}

struct Catalog {
    entries: Vec<CatalogEntry>,
    problems: Vec<JobProblem>,
}

#[derive(Clone)]
pub struct JobStore {
    inner: Arc<Inner>,
}

struct Inner {
    jobs_dir: PathBuf,
    /// 디렉터리 목록을 읽고 정의를 쓰는 작업은 이 잠금 아래에서만 한다.
    catalog: Mutex<()>,
    /// Job 하나마다 Snapshot 로드와 정의 변경이 동시에 나가지 않게 한다.
    gates: Mutex<HashMap<JobId, Arc<Mutex<()>>>>,
}

impl JobStore {
    pub fn new(jobs_dir: impl Into<PathBuf>) -> Self {
        Self {
            inner: Arc::new(Inner {
                jobs_dir: jobs_dir.into(),
                catalog: Mutex::new(()),
                gates: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn jobs_dir(&self) -> &Path {
        &self.inner.jobs_dir
    }

    /// 유효한 Job은 ID 순으로 돌려준다. 깨진 디렉터리는 `problems`에 남긴다.
    pub fn list(&self) -> Result<JobList, JobStoreError> {
        let _catalog = self.lock_catalog();
        let catalog = self.read_catalog()?;
        Ok(assemble_list(catalog))
    }

    pub fn get(&self, id: &JobId) -> Result<Job, JobStoreError> {
        let _catalog = self.lock_catalog();
        self.ensure_single_directory(id)?;
        read_matching_job(&self.job_directory(id), id)
    }

    /// 새 Job 디렉터리와 빈 `images/`를 만들고 `job.json`을 쓴다.
    ///
    /// 이미지 Step이 있으면 그 PNG가 이미 같은 디렉터리 안에 있어야 한다.
    /// 이미지를 아직 등록하지 않은 Job은 Step 없이 만든 뒤 수정으로 저장한다.
    pub fn create(&self, job: &Job) -> Result<(), JobStoreError> {
        let _catalog = self.lock_catalog();
        let directory = self.job_directory(job.id());
        if directory.exists() || !self.directories_with_id(job.id())?.is_empty() {
            return Err(JobStoreError::AlreadyExists {
                id: job.id().clone(),
            });
        }

        let gate = self.gate(job.id());
        let _guard = lock_gate(&gate);
        if let Err(error) = write_new_job(job, &directory) {
            let _ = fs::remove_dir_all(&directory);
            return Err(error);
        }
        Ok(())
    }

    /// 같은 ID의 정의를 갈아끼운다. 디렉터리 이름과 Job ID는 유지한다.
    pub fn update(&self, job: &Job) -> Result<(), JobStoreError> {
        let _catalog = self.lock_catalog();
        self.ensure_single_directory(job.id())?;

        let gate = self.gate(job.id());
        let _guard = lock_gate(&gate);
        let directory = self.job_directory(job.id());
        let _current = read_matching_job(&directory, job.id())?;
        check_image_references(&directory, job)?;
        persist_job(&directory, job)
    }

    pub fn set_enabled(&self, id: &JobId, enabled: bool) -> Result<Job, JobStoreError> {
        let _catalog = self.lock_catalog();
        self.ensure_single_directory(id)?;

        let gate = self.gate(id);
        let _guard = lock_gate(&gate);
        let directory = self.job_directory(id);
        let mut job = read_matching_job(&directory, id)?;
        job.set_enabled(enabled);
        persist_job(&directory, &job)?;
        Ok(job)
    }

    /// Job 디렉터리만 지운다. 큐에 있는 Run은 호출자가 넘겨주지도 않고, 여기서 지우지도 않는다.
    pub fn delete(&self, id: &JobId) -> Result<(), JobStoreError> {
        let _catalog = self.lock_catalog();
        let directory = self.job_directory(id);
        if !directory.is_dir() {
            return Err(JobStoreError::NotFound { id: id.clone() });
        }

        let owners = self.directories_with_id(id)?;
        if owners.iter().any(|name| name != id.as_str()) {
            return Err(JobStoreError::DuplicateId { id: id.to_string() });
        }
        if let Some(job) = parsed_job(&directory)? {
            if job.id() != id {
                return Err(JobStoreError::IdMismatch {
                    directory: id.to_string(),
                    id: job.id().to_string(),
                });
            }
        }

        let gate = self.gate(id);
        let _guard = lock_gate(&gate);
        fs::remove_dir_all(&directory).map_err(|source| JobStoreError::Delete {
            id: id.clone(),
            source,
        })
    }

    /// Snapshot을 만드는 동안 같은 Job의 수정과 삭제를 막는다.
    ///
    /// `body`가 끝나면 잠금을 반환한다. 실행 중인 Run은 이 잠금과 무관하다.
    /// `body` 안에서 이 store의 다른 메서드를 호출하면 같은 잠금을 다시 기다리며 멈춘다.
    pub fn with_snapshot_lock<T>(
        &self,
        id: &JobId,
        body: impl FnOnce(&Job, &Path) -> T,
    ) -> Result<T, JobStoreError> {
        let gate = self.gate(id);
        let _guard = lock_gate(&gate);
        let directory = self.job_directory(id);
        let job = read_matching_job(&directory, id)?;
        Ok(body(&job, &directory))
    }

    /// 이미지 등록·삭제처럼 Job 디렉터리를 바꾸는 작업이 Snapshot과 겹치지 않게 한다.
    ///
    /// `body` 안에서는 store 메서드를 다시 호출하지 않는다.
    pub fn with_job_lock<T>(&self, id: &JobId, body: impl FnOnce(&Path) -> T) -> T {
        let gate = self.gate(id);
        let _guard = lock_gate(&gate);
        let directory = self.job_directory(id);
        body(&directory)
    }

    pub(in crate::job) fn job_directory(&self, id: &JobId) -> PathBuf {
        self.inner.jobs_dir.join(id.as_str())
    }

    pub(in crate::job) fn lock_catalog(&self) -> MutexGuard<'_, ()> {
        self.inner
            .catalog
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub(in crate::job) fn gate(&self, id: &JobId) -> Arc<Mutex<()>> {
        let mut gates = self
            .inner
            .gates
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        gates
            .entry(id.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    fn read_catalog(&self) -> Result<Catalog, JobStoreError> {
        let mut entries = Vec::new();
        let mut problems = Vec::new();
        let reader = fs::read_dir(&self.inner.jobs_dir).map_err(|source| JobStoreError::Read {
            path: self.inner.jobs_dir.clone(),
            source,
        })?;

        for entry in reader {
            let entry = entry.map_err(|source| JobStoreError::Read {
                path: self.inner.jobs_dir.clone(),
                source,
            })?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let Some(directory_name) = entry.file_name().into_string().ok() else {
                problems.push(JobProblem {
                    directory: path.display().to_string(),
                    message: "job directory name is not valid Unicode".to_string(),
                });
                continue;
            };

            match parse_job_file(&path.join(JOB_FILE)) {
                Ok(job) => entries.push(CatalogEntry {
                    directory_name,
                    job,
                }),
                Err(error) => problems.push(JobProblem {
                    directory: directory_name,
                    message: error.to_string(),
                }),
            }
        }

        Ok(Catalog { entries, problems })
    }

    fn directories_with_id(&self, id: &JobId) -> Result<Vec<String>, JobStoreError> {
        let catalog = self.read_catalog()?;
        Ok(catalog
            .entries
            .into_iter()
            .filter(|entry| entry.job.id() == id)
            .map(|entry| entry.directory_name)
            .collect())
    }

    /// 이 ID를 가진 정의가 같은 이름의 디렉터리 하나에만 있는지 확인한다.
    pub(in crate::job) fn ensure_single_directory(&self, id: &JobId) -> Result<(), JobStoreError> {
        let directories = self.directories_with_id(id)?;
        if directories.len() > 1 || directories.iter().any(|name| name != id.as_str()) {
            if directories.len() > 1 {
                return Err(JobStoreError::DuplicateId { id: id.to_string() });
            }
            return Err(JobStoreError::IdMismatch {
                directory: directories[0].clone(),
                id: id.to_string(),
            });
        }

        if !self.job_directory(id).is_dir() {
            return Err(JobStoreError::NotFound { id: id.clone() });
        }
        Ok(())
    }
}

pub(in crate::job) fn lock_gate(gate: &Mutex<()>) -> MutexGuard<'_, ()> {
    gate.lock().unwrap_or_else(|error| error.into_inner())
}

fn assemble_list(catalog: Catalog) -> JobList {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for entry in &catalog.entries {
        let count = counts.entry(entry.job.id().to_string()).or_insert(0);
        *count += 1;
    }

    let mut jobs = Vec::new();
    let mut problems = catalog.problems;
    for entry in catalog.entries {
        let id = entry.job.id().to_string();
        let count = counts.get(&id).copied().unwrap_or(0);
        if count > 1 {
            problems.push(JobProblem {
                directory: entry.directory_name,
                message: format!("job id `{id}` is duplicated"),
            });
            continue;
        }
        if entry.directory_name != id {
            problems.push(JobProblem {
                directory: entry.directory_name.clone(),
                message: format!(
                    "job directory `{}` does not match job id `{id}`",
                    entry.directory_name
                ),
            });
            continue;
        }
        jobs.push(entry.job);
    }

    jobs.sort_by(|left, right| left.id().as_str().cmp(right.id().as_str()));
    problems.sort_by(|left, right| left.directory.cmp(&right.directory));
    JobList { jobs, problems }
}

fn write_new_job(job: &Job, directory: &Path) -> Result<(), JobStoreError> {
    let images = directory.join("images");
    fs::create_dir_all(&images).map_err(|source| JobStoreError::CreateDirectory {
        path: images,
        source,
    })?;
    check_image_references(directory, job)?;
    persist_job(directory, job)
}

pub(in crate::job) fn read_matching_job(
    directory: &Path,
    expected_id: &JobId,
) -> Result<Job, JobStoreError> {
    let path = directory.join(JOB_FILE);
    let job = match parse_job_file(&path) {
        Ok(job) => job,
        Err(JobStoreError::MissingDefinition { .. }) => {
            return Err(JobStoreError::NotFound {
                id: expected_id.clone(),
            });
        }
        Err(error) => return Err(error),
    };

    if job.id() != expected_id {
        return Err(JobStoreError::IdMismatch {
            directory: expected_id.to_string(),
            id: job.id().to_string(),
        });
    }
    Ok(job)
}

fn parsed_job(directory: &Path) -> Result<Option<Job>, JobStoreError> {
    match parse_job_file(&directory.join(JOB_FILE)) {
        Ok(job) => Ok(Some(job)),
        Err(JobStoreError::MissingDefinition { .. }) | Err(JobStoreError::InvalidJob { .. }) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn parse_job_file(path: &Path) -> Result<Job, JobStoreError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(source) if source.kind() == ErrorKind::NotFound => {
            return Err(JobStoreError::MissingDefinition {
                path: path.to_path_buf(),
            });
        }
        Err(source) => {
            return Err(JobStoreError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    Job::from_json(&text).map_err(|error| JobStoreError::InvalidJob {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

fn check_image_references(directory: &Path, job: &Job) -> Result<(), JobStoreError> {
    let images_dir = directory.join("images");
    for reference in job.image_references() {
        let file = image_file(directory, reference).map_err(|_| JobStoreError::ImageEscape {
            id: job.id().clone(),
            reference: reference.to_string(),
        })?;
        if !file.is_file() {
            return Err(JobStoreError::MissingImage {
                id: job.id().clone(),
                reference: reference.to_string(),
            });
        }

        let canonical_images =
            images_dir
                .canonicalize()
                .map_err(|_| JobStoreError::MissingImage {
                    id: job.id().clone(),
                    reference: reference.to_string(),
                })?;
        let canonical_file = file.canonicalize().map_err(|source| JobStoreError::Read {
            path: file.clone(),
            source,
        })?;
        if !canonical_file.starts_with(&canonical_images) {
            return Err(JobStoreError::ImageEscape {
                id: job.id().clone(),
                reference: reference.to_string(),
            });
        }
    }
    Ok(())
}

fn image_file(job_directory: &Path, reference: &str) -> Result<PathBuf, ()> {
    if reference.is_empty() {
        return Err(());
    }

    let mut path = job_directory.to_path_buf();
    for part in reference.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(());
        }
        path.push(part);
    }
    Ok(path)
}

fn persist_job(directory: &Path, job: &Job) -> Result<(), JobStoreError> {
    let path = directory.join(JOB_FILE);
    let json = job.to_json().map_err(|error| JobStoreError::InvalidJob {
        path: path.clone(),
        message: error.to_string(),
    })?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, format!("{json}\n")).map_err(|source| JobStoreError::Write {
        path: temporary.clone(),
        source,
    })?;
    replace_file(&temporary, &path)
}

pub(in crate::job) fn replace_file(temporary: &Path, target: &Path) -> Result<(), JobStoreError> {
    if fs::rename(temporary, target).is_ok() {
        return Ok(());
    }

    if target.exists() {
        fs::remove_file(target).map_err(|source| JobStoreError::Write {
            path: target.to_path_buf(),
            source,
        })?;
    }

    fs::rename(temporary, target).map_err(|source| JobStoreError::Write {
        path: target.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::Duration;

    use crate::job::{Job, JobId, JobStore, Step, StepAction};
    use crate::paths::test_support::TempDir;

    #[test]
    fn loads_existing_jobs_and_keeps_broken_directories_out_of_the_list() {
        let temp = TempDir::new("job-store-load");
        let jobs_dir = temp.path().join("jobs");
        fs::create_dir_all(jobs_dir.join("zeta").join("images")).expect("zeta");
        fs::create_dir_all(jobs_dir.join("alpha").join("images")).expect("alpha");
        fs::write(
            jobs_dir.join("zeta").join("job.json"),
            job_json("zeta", "Zeta", true),
        )
        .expect("zeta json");
        fs::write(
            jobs_dir.join("alpha").join("job.json"),
            job_json("alpha", "Alpha", false),
        )
        .expect("alpha json");
        fs::create_dir_all(jobs_dir.join("Bad_Name").join("images")).expect("bad name");
        fs::write(
            jobs_dir.join("Bad_Name").join("job.json"),
            job_json("Bad_Name", "Bad", true),
        )
        .expect("bad json");
        fs::create_dir_all(jobs_dir.join("empty-dir")).expect("empty");
        fs::create_dir_all(jobs_dir.join("broken")).expect("broken dir");
        fs::write(jobs_dir.join("broken").join("job.json"), "{").expect("broken json");

        let store = JobStore::new(&jobs_dir);
        let listed = store.list().expect("list");
        let ids: Vec<_> = listed.jobs().iter().map(|job| job.id().as_str()).collect();
        assert_eq!(ids, vec!["alpha", "zeta"]);
        assert!(!listed.jobs()[0].enabled());
        assert_eq!(listed.jobs()[1].name(), "Zeta");

        let alpha = JobId::parse("alpha").expect("id");
        let loaded = store.get(&alpha).expect("alpha");
        assert_eq!(loaded, listed.jobs()[0]);

        let directories: Vec<_> = listed
            .problems()
            .iter()
            .map(|problem| problem.directory())
            .collect();
        assert!(directories.contains(&"Bad_Name"), "{directories:?}");
        assert!(directories.contains(&"empty-dir"), "{directories:?}");
        assert!(directories.contains(&"broken"), "{directories:?}");
        assert!(
            listed.problems().iter().any(|problem| {
                problem.directory() == "Bad_Name" && problem.message().contains("job id")
            }),
            "{:?}",
            listed.problems()
        );

        let broken = JobId::parse("broken").expect("broken id");
        store.delete(&broken).expect("delete invalid job");
        assert!(!jobs_dir.join("broken").exists());
        assert_eq!(store.list().expect("list after delete").jobs().len(), 2);
    }

    #[test]
    fn create_update_enable_and_delete_keep_the_job_id() {
        let (temp, store) = open_store("job-store-crud");
        let history = temp.path().join("history");
        fs::create_dir_all(&history).expect("history");
        let queued_run = history.join("queued-run.txt");
        fs::write(&queued_run, "run-1").expect("queued run");

        let id = JobId::parse("sensor-connect").expect("id");
        let mut job = Job::create(id.clone(), "Sensor Connect", true).expect("job");
        store.create(&job).expect("create");
        assert!(store.job_directory_for_test(&id).join("images").is_dir());

        job.rename("Sensor Connect 2").expect("rename");
        store.update(&job).expect("rename update");

        let loaded = store.get(&id).expect("get");
        assert_eq!(loaded.id().as_str(), "sensor-connect");
        assert_eq!(loaded.name(), "Sensor Connect 2");
        assert!(store.job_directory_for_test(&id).is_dir());
        assert!(!store.jobs_dir().join("sensor-connect-2").exists());

        let disabled = store.set_enabled(&id, false).expect("disable");
        assert!(!disabled.enabled());
        assert_eq!(disabled.id(), &id);
        assert_eq!(store.get(&id).expect("disabled").name(), "Sensor Connect 2");

        let enabled = store.set_enabled(&id, true).expect("enable");
        assert!(enabled.enabled());

        let copy_id = JobId::parse("sensor-connect-copy").expect("copy id");
        let copy = loaded.duplicate(copy_id.clone()).expect("duplicate");
        store.create(&copy).expect("create copy");

        store.delete(&id).expect("delete");
        let missing = store.get(&id).expect_err("deleted");
        assert!(missing.to_string().contains("not found"), "{missing}");
        assert!(store.get(&copy_id).is_ok());
        assert_eq!(fs::read_to_string(&queued_run).expect("run"), "run-1");
        assert!(!store.job_directory_for_test(&id).exists());
    }

    #[test]
    fn rejects_duplicate_ids_mismatched_directories_and_id_changes() {
        let (_temp, store) = open_store("job-store-id");
        let jobs_dir = store.jobs_dir().to_path_buf();
        let id = JobId::parse("sensor-connect").expect("id");
        let job = Job::create(id.clone(), "Sensor", true).expect("job");
        store.create(&job).expect("create");

        let again = store.create(&job).expect_err("duplicate directory");
        assert!(again.to_string().contains("already exists"), "{again}");
        assert_eq!(store.get(&id).expect("original").name(), "Sensor");

        fs::create_dir_all(jobs_dir.join("other-job").join("images")).expect("other");
        fs::write(
            jobs_dir.join("other-job").join("job.json"),
            job_json("sensor-connect", "Other", true),
        )
        .expect("duplicate id file");

        let listed = store.list().expect("list");
        assert!(listed.jobs().is_empty(), "{listed:?}");
        assert!(
            listed
                .problems()
                .iter()
                .any(|problem| problem.message().contains("duplicated")),
            "{:?}",
            listed.problems()
        );

        let duplicate = store.get(&id).expect_err("duplicate get");
        assert!(duplicate.to_string().contains("duplicated"), "{duplicate}");

        let deleted = store.delete(&id).expect_err("delete while duplicated");
        assert!(deleted.to_string().contains("duplicated"), "{deleted}");
        assert!(jobs_dir.join("sensor-connect").join("job.json").is_file());
        assert!(jobs_dir.join("other-job").join("job.json").is_file());

        fs::remove_dir_all(jobs_dir.join("other-job")).expect("remove other");
        fs::write(
            jobs_dir.join("sensor-connect").join("job.json"),
            job_json("other-job", "Renamed Id", true),
        )
        .expect("mismatch file");

        let mismatch = store.get(&id).expect_err("mismatch");
        assert!(
            mismatch.to_string().contains("does not match"),
            "{mismatch}"
        );

        let listed = store.list().expect("list mismatch");
        assert!(listed.jobs().is_empty(), "{listed:?}");
        assert!(
            listed.problems().iter().any(|problem| {
                problem.directory() == "sensor-connect"
                    && problem.message().contains("does not match")
                    && problem.message().contains("other-job")
            }),
            "{:?}",
            listed.problems()
        );

        let mut renamed = job.clone();
        renamed.rename("Should Not Save").expect("name");
        let update = store.update(&renamed).expect_err("update mismatch");
        assert!(update.to_string().contains("does not match"), "{update}");
        let saved = fs::read_to_string(jobs_dir.join("sensor-connect").join("job.json"))
            .expect("still mismatched");
        assert!(saved.contains("other-job"), "{saved}");
        assert!(!saved.contains("Should Not Save"), "{saved}");
    }

    #[test]
    fn saves_only_image_references_that_exist_inside_the_job() {
        let (_temp, store) = open_store("job-store-images");
        let id = JobId::parse("sensor-connect").expect("id");
        let mut job = Job::create(id.clone(), "Sensor", true).expect("job");
        store.create(&job).expect("create");
        let original = fs::read_to_string(store.job_directory_for_test(&id).join("job.json"))
            .expect("original");

        job.push_step(find_image("images/connect.png"))
            .expect("step");
        let missing = store.update(&job).expect_err("missing image");
        assert!(
            missing.to_string().contains("images/connect.png"),
            "{missing}"
        );
        let unchanged = fs::read_to_string(store.job_directory_for_test(&id).join("job.json"))
            .expect("unchanged");
        assert_eq!(unchanged, original);

        let image = store
            .job_directory_for_test(&id)
            .join("images")
            .join("connect.png");
        fs::write(&image, b"png").expect("image");
        let step_id = job.steps()[0].id();
        store.update(&job).expect("update");

        let loaded = store.get(&id).expect("loaded");
        assert_eq!(loaded.steps()[0].id(), step_id);
        assert_eq!(loaded.image_references(), vec!["images/connect.png"]);
        assert_eq!(loaded.id().as_str(), "sensor-connect");

        fs::remove_file(&image).expect("remove image");
        let disabled = store
            .set_enabled(&id, false)
            .expect("disable without image");
        assert!(!disabled.enabled());
        assert_eq!(disabled.steps()[0].id(), step_id);

        job.set_enabled(false);
        job.rename("Still Missing").expect("rename");
        let still_missing = store.update(&job).expect_err("update without image");
        assert!(
            still_missing.to_string().contains("was not found"),
            "{still_missing}"
        );
        assert_eq!(store.get(&id).expect("kept").name(), "Sensor");
    }

    #[test]
    fn snapshot_lock_blocks_the_same_job_and_leaves_queued_runs() {
        let (temp, store) = open_store("job-store-lock");
        let queued_run = temp.path().join("queued-run.txt");
        fs::write(&queued_run, "still-queued").expect("run");

        let first_id = JobId::parse("sensor-connect").expect("first");
        let second_id = JobId::parse("data-collection").expect("second");
        store
            .create(&Job::create(first_id.clone(), "Sensor", true).expect("first job"))
            .expect("create first");
        store
            .create(&Job::create(second_id.clone(), "Data", true).expect("second job"))
            .expect("create second");

        store
            .with_snapshot_lock(&first_id, |_job, _directory| {
                store.set_enabled(&second_id, false).expect("other job");
            })
            .expect("snapshot");
        assert!(!store.get(&second_id).expect("second").enabled());
        assert!(store.get(&first_id).expect("first").enabled());

        let started = Arc::new(Barrier::new(2));
        let thread_started = Arc::clone(&started);
        let thread_store = store.clone();
        let thread_id = first_id.clone();
        let handle = thread::spawn(move || {
            thread_started.wait();
            thread_store.set_enabled(&thread_id, false)
        });

        store
            .with_snapshot_lock(&first_id, |job, directory| {
                assert!(job.enabled());
                assert!(directory.join("job.json").is_file());
                started.wait();
                thread::sleep(Duration::from_millis(200));
                assert!(
                    !handle.is_finished(),
                    "job change ran while the snapshot lock was held"
                );
            })
            .expect("locked snapshot");

        let updated = handle.join().expect("thread").expect("disable");
        assert!(!updated.enabled());
        assert_eq!(
            fs::read_to_string(&queued_run).expect("run"),
            "still-queued"
        );

        store.delete(&first_id).expect("delete after snapshot");
        assert_eq!(
            fs::read_to_string(&queued_run).expect("run stays"),
            "still-queued"
        );
        assert!(store.get(&second_id).is_ok());
    }

    #[test]
    fn deleting_a_job_does_not_remove_another_jobs_images() {
        let (_temp, store) = open_store("job-store-isolate");
        let first_id = JobId::parse("sensor-connect").expect("first");
        let second_id = JobId::parse("data-collection").expect("second");
        store
            .create(&Job::create(first_id.clone(), "Sensor", true).expect("first"))
            .expect("first");
        store
            .create(&Job::create(second_id.clone(), "Data", true).expect("second"))
            .expect("second");

        let kept = store
            .job_directory_for_test(&second_id)
            .join("images")
            .join("start.png");
        fs::write(&kept, b"png").expect("image");
        store.delete(&first_id).expect("delete first");

        assert!(kept.is_file());
        assert!(store.get(&second_id).is_ok());
    }

    fn open_store(label: &str) -> (TempDir, JobStore) {
        let temp = TempDir::new(label);
        let jobs_dir = temp.path().join("jobs");
        fs::create_dir_all(&jobs_dir).expect("jobs");
        let store = JobStore::new(&jobs_dir);
        (temp, store)
    }

    fn job_json(id: &str, name: &str, enabled: bool) -> String {
        format!(
            r#"{{
  "schema_version": 1,
  "id": "{id}",
  "name": "{name}",
  "enabled": {enabled},
  "triggers": [],
  "steps": []
}}"#
        )
    }

    fn find_image(path: &str) -> Step {
        Step::create(StepAction::FindImage {
            image: path.to_string(),
            confidence: 0.95,
            timeout_ms: 1000,
        })
        .expect("step")
    }

    impl JobStore {
        fn job_directory_for_test(&self, id: &JobId) -> std::path::PathBuf {
            self.job_directory(id)
        }
    }
}
