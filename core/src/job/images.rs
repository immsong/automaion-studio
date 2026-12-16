//! Job별 `images/` PNG를 등록하고 조회하고 삭제한다.
//!
//! 정의에 적는 경로는 `images/connect.png` 같은 Job 상대 경로다.
//! 등록·수정·삭제는 같은 Job의 Snapshot 로드와 겹치지 않게 잠그고, 끝나면 잠금을 놓는다.
//! 다른 Job 디렉터리의 파일은 바꾸지 않는다. 대기 중인 Run도 지우지 않는다.

use std::fs;
use std::path::{Path, PathBuf};

use crate::matching::TemplateImage;

use super::JobId;
use super::step::validate_image_reference;
use super::store::{JobStore, JobStoreError, lock_gate, read_matching_job, replace_file};

impl JobStore {
    /// `reference` 자리에 PNG를 저장한다. 같은 경로가 있으면 내용을 바꾼다.
    ///
    /// `reference`는 `images/connect.png`처럼 Job 정의에 넣는 상대 경로다.
    pub fn put_image(
        &self,
        id: &JobId,
        reference: &str,
        bytes: &[u8],
    ) -> Result<(), JobStoreError> {
        self.with_image_job(id, |directory| {
            let file = image_path(directory, id, reference)?;
            ensure_loadable_png(id, reference, bytes)?;
            prepare_image_parent(directory, id, reference, &file)?;
            write_png(&file, bytes)
        })
    }

    /// 이 Job의 `images/` 안에 있는 PNG 상대 경로를 정렬해서 돌려준다.
    pub fn list_images(&self, id: &JobId) -> Result<Vec<String>, JobStoreError> {
        self.with_image_job(id, |directory| {
            let images_dir = directory.join("images");
            if !images_dir.exists() {
                return Ok(Vec::new());
            }
            let images_root = real_images_root(directory, id, "images")?;
            let mut references = Vec::new();
            collect_images(id, &images_root, &images_dir, "images", &mut references)?;
            references.sort();
            Ok(references)
        })
    }

    /// 등록된 PNG 바이트를 읽는다. 디코딩되지 않으면 오류를 돌려준다.
    pub fn read_image(&self, id: &JobId, reference: &str) -> Result<Vec<u8>, JobStoreError> {
        self.with_image_job(id, |directory| {
            let file = located_image(directory, id, reference)?;
            let bytes =
                fs::read(&file).map_err(|source| JobStoreError::Read { path: file, source })?;
            ensure_loadable_png(id, reference, &bytes)?;
            Ok(bytes)
        })
    }

    /// PNG 파일만 지운다. Job 정의와 다른 Job의 이미지는 그대로 둔다.
    pub fn delete_image(&self, id: &JobId, reference: &str) -> Result<(), JobStoreError> {
        self.with_image_job(id, |directory| {
            let file = located_image(directory, id, reference)?;
            fs::remove_file(&file).map_err(|source| JobStoreError::DeleteImage {
                id: id.clone(),
                reference: reference.to_string(),
                source,
            })
        })
    }

    fn with_image_job<T>(
        &self,
        id: &JobId,
        body: impl FnOnce(&Path) -> Result<T, JobStoreError>,
    ) -> Result<T, JobStoreError> {
        let _catalog = self.lock_catalog();
        self.ensure_single_directory(id)?;
        let gate = self.gate(id);
        let _guard = lock_gate(&gate);
        let directory = self.job_directory(id);
        let _job = read_matching_job(&directory, id)?;
        body(&directory)
    }
}

fn image_path(job_directory: &Path, id: &JobId, reference: &str) -> Result<PathBuf, JobStoreError> {
    validate_image_reference(reference).map_err(|error| JobStoreError::InvalidImageReference {
        id: id.clone(),
        reference: reference.to_string(),
        message: error.to_string(),
    })?;

    let mut path = job_directory.to_path_buf();
    for part in reference.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(escape(id, reference));
        }
        path.push(part);
    }
    Ok(path)
}

fn located_image(
    job_directory: &Path,
    id: &JobId,
    reference: &str,
) -> Result<PathBuf, JobStoreError> {
    let file = image_path(job_directory, id, reference)?;
    let images_root = real_images_root(job_directory, id, reference)?;
    if !file.is_file() {
        return Err(JobStoreError::MissingImage {
            id: id.clone(),
            reference: reference.to_string(),
        });
    }
    ensure_inside(&images_root, &file, id, reference)?;
    Ok(file)
}

fn prepare_image_parent(
    job_directory: &Path,
    id: &JobId,
    reference: &str,
    file: &Path,
) -> Result<(), JobStoreError> {
    let images_dir = job_directory.join("images");
    fs::create_dir_all(&images_dir).map_err(|source| JobStoreError::CreateDirectory {
        path: images_dir,
        source,
    })?;
    let images_root = real_images_root(job_directory, id, reference)?;

    let Some(parent) = file.parent() else {
        return Err(escape(id, reference));
    };
    fs::create_dir_all(parent).map_err(|source| JobStoreError::CreateDirectory {
        path: parent.to_path_buf(),
        source,
    })?;
    ensure_inside(&images_root, parent, id, reference)?;
    if file.exists() {
        ensure_inside(&images_root, file, id, reference)?;
    }
    Ok(())
}

/// `images`가 이 Job 디렉터리의 실제 하위 폴더인지 확인한다.
fn real_images_root(
    job_directory: &Path,
    id: &JobId,
    reference: &str,
) -> Result<PathBuf, JobStoreError> {
    let images_dir = job_directory.join("images");
    if !images_dir.is_dir() {
        return Err(JobStoreError::MissingImage {
            id: id.clone(),
            reference: reference.to_string(),
        });
    }

    let job_root = images_dir
        .parent()
        .unwrap_or(job_directory)
        .canonicalize()
        .map_err(|source| JobStoreError::Read {
            path: job_directory.to_path_buf(),
            source,
        })?;
    let images_root = images_dir
        .canonicalize()
        .map_err(|source| JobStoreError::Read {
            path: images_dir,
            source,
        })?;
    if images_root.parent() != Some(job_root.as_path())
        || images_root.file_name() != Some("images".as_ref())
    {
        return Err(escape(id, reference));
    }
    Ok(images_root)
}

fn ensure_inside(
    images_root: &Path,
    path: &Path,
    id: &JobId,
    reference: &str,
) -> Result<(), JobStoreError> {
    let canonical = path.canonicalize().map_err(|source| JobStoreError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    if canonical == images_root || canonical.starts_with(images_root) {
        return Ok(());
    }
    Err(escape(id, reference))
}

fn ensure_loadable_png(id: &JobId, reference: &str, bytes: &[u8]) -> Result<(), JobStoreError> {
    TemplateImage::from_png(bytes).map_err(|error| JobStoreError::InvalidPng {
        id: id.clone(),
        reference: reference.to_string(),
        message: error.to_string(),
    })?;
    Ok(())
}

fn write_png(file: &Path, bytes: &[u8]) -> Result<(), JobStoreError> {
    let temporary = file.with_extension("png.tmp");
    fs::write(&temporary, bytes).map_err(|source| JobStoreError::Write {
        path: temporary.clone(),
        source,
    })?;
    if let Err(error) = replace_file(&temporary, file) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

fn collect_images(
    id: &JobId,
    images_root: &Path,
    directory: &Path,
    prefix: &str,
    found: &mut Vec<String>,
) -> Result<(), JobStoreError> {
    let reader = fs::read_dir(directory).map_err(|source| JobStoreError::Read {
        path: directory.to_path_buf(),
        source,
    })?;

    for entry in reader {
        let entry = entry.map_err(|source| JobStoreError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
        let Some(name) = entry.file_name().into_string().ok() else {
            return Err(JobStoreError::InvalidImageName { id: id.clone() });
        };
        if name.is_empty() || name == "." || name == ".." {
            return Err(escape(id, &format!("{prefix}/{name}")));
        }

        let path = entry.path();
        let file_type = entry.file_type().map_err(|source| JobStoreError::Read {
            path: path.clone(),
            source,
        })?;
        let reference = format!("{prefix}/{name}");
        if file_type.is_dir() {
            collect_images(id, images_root, &path, &reference, found)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if validate_image_reference(&reference).is_err() {
            continue;
        }
        ensure_inside(images_root, &path, id, &reference)?;
        found.push(reference);
    }
    Ok(())
}

fn escape(id: &JobId, reference: &str) -> JobStoreError {
    JobStoreError::ImageEscape {
        id: id.clone(),
        reference: reference.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::Duration;

    use super::super::{Job, JobId, JobStore, Step, StepAction};
    use crate::paths::test_support::TempDir;

    #[test]
    fn registers_lists_reads_and_deletes_png_files_for_one_job() {
        let (_temp, store) = open_store("job-images");
        let id = JobId::parse("sensor-connect").expect("id");
        store
            .create(&Job::create(id.clone(), "Sensor", true).expect("job"))
            .expect("create");
        let definition =
            fs::read_to_string(store.job_directory(&id).join("job.json")).expect("json");

        let png = rgb_png();
        store
            .put_image(&id, "images/connect.png", &png)
            .expect("put");
        store
            .put_image(&id, "images/panel/start.png", &png)
            .expect("nested");

        assert_eq!(
            store.list_images(&id).expect("list"),
            vec![
                "images/connect.png".to_string(),
                "images/panel/start.png".to_string(),
            ]
        );
        assert_eq!(
            store.read_image(&id, "images/connect.png").expect("read"),
            png
        );
        assert_eq!(
            fs::read_to_string(store.job_directory(&id).join("job.json")).expect("json"),
            definition
        );

        let replacement = rgb_png_color([0, 255, 0]);
        store
            .put_image(&id, "images/connect.png", &replacement)
            .expect("replace");
        assert_eq!(
            store
                .read_image(&id, "images/connect.png")
                .expect("replaced"),
            replacement
        );

        let mut job = store.get(&id).expect("job");
        job.push_step(find_image("images/connect.png"))
            .expect("step");
        store
            .update(&job)
            .expect("definition uses the relative path");
        let saved = fs::read_to_string(store.job_directory(&id).join("job.json")).expect("saved");
        assert!(saved.contains("images/connect.png"), "{saved}");

        store
            .delete_image(&id, "images/connect.png")
            .expect("delete");
        let missing = store
            .read_image(&id, "images/connect.png")
            .expect_err("deleted");
        assert!(missing.to_string().contains("was not found"), "{missing}");
        assert_eq!(
            store.list_images(&id).expect("list after delete"),
            vec!["images/panel/start.png".to_string()]
        );
        let definition_after_delete =
            fs::read_to_string(store.job_directory(&id).join("job.json")).expect("definition");
        assert!(
            definition_after_delete.contains("images/connect.png"),
            "{definition_after_delete}"
        );
    }

    #[test]
    fn rejects_paths_outside_the_job_and_files_that_are_not_png() {
        let (_temp, store) = open_store("job-images-reject");
        let id = JobId::parse("sensor-connect").expect("id");
        store
            .create(&Job::create(id.clone(), "Sensor", true).expect("job"))
            .expect("create");
        let png = rgb_png();

        let cases = [
            "connect.png",
            "images/../connect.png",
            "images/../../connect.png",
            r"images\connect.png",
            "images/connect.jpg",
            "images/../job.json",
        ];
        for reference in cases {
            let error = store.put_image(&id, reference, &png).expect_err(reference);
            assert!(
                error.to_string().contains("invalid")
                    || error.to_string().contains("images/")
                    || error.to_string().contains("escapes"),
                "{reference}: {error}"
            );
        }

        let bytes = store
            .put_image(&id, "images/connect.png", b"not a png")
            .expect_err("bytes");
        assert!(bytes.to_string().contains("not a loadable PNG"), "{bytes}");
        assert!(store.list_images(&id).expect("empty").is_empty());

        let absent = JobId::parse("missing-job").expect("missing");
        let missing = store
            .put_image(&absent, "images/connect.png", &png)
            .expect_err("missing job");
        assert!(missing.to_string().contains("not found"), "{missing}");
    }

    #[test]
    fn image_changes_stay_inside_the_job_and_wait_for_its_snapshot_lock() {
        let (temp, store) = open_store("job-images-lock");
        let queued_run = temp.path().join("queued-run.txt");
        fs::write(&queued_run, "still-queued").expect("run");

        let first = JobId::parse("sensor-connect").expect("first");
        let second = JobId::parse("data-collection").expect("second");
        store
            .create(&Job::create(first.clone(), "Sensor", true).expect("first job"))
            .expect("create first");
        store
            .create(&Job::create(second.clone(), "Data", true).expect("second job"))
            .expect("create second");

        let png = rgb_png();
        let other = rgb_png_color([0, 0, 255]);
        store
            .put_image(&first, "images/connect.png", &png)
            .expect("first image");
        store
            .put_image(&second, "images/connect.png", &other)
            .expect("second image");

        store
            .with_snapshot_lock(&first, |_job, _directory| {
                store
                    .put_image(&second, "images/other.png", &other)
                    .expect("other job");
            })
            .expect("snapshot");
        assert_eq!(
            store
                .read_image(&second, "images/other.png")
                .expect("other"),
            other
        );
        assert_eq!(
            store
                .read_image(&first, "images/connect.png")
                .expect("first"),
            png
        );

        let started = Arc::new(Barrier::new(2));
        let thread_started = Arc::clone(&started);
        let thread_store = store.clone();
        let thread_id = first.clone();
        let replacement = rgb_png_color([0, 255, 0]);
        let thread_bytes = replacement.clone();
        let handle = thread::spawn(move || {
            thread_started.wait();
            thread_store.put_image(&thread_id, "images/connect.png", &thread_bytes)
        });

        store
            .with_snapshot_lock(&first, |_job, directory| {
                assert_eq!(
                    fs::read(directory.join("images").join("connect.png")).expect("png"),
                    png
                );
                started.wait();
                thread::sleep(Duration::from_millis(200));
                assert!(
                    !handle.is_finished(),
                    "image change ran while the snapshot lock was held"
                );
            })
            .expect("locked snapshot");

        handle.join().expect("thread").expect("replace");
        assert_eq!(
            store
                .read_image(&first, "images/connect.png")
                .expect("replaced"),
            replacement
        );
        assert_eq!(
            store
                .read_image(&second, "images/connect.png")
                .expect("kept"),
            other
        );

        store
            .delete_image(&first, "images/connect.png")
            .expect("delete first");
        assert_eq!(
            store
                .read_image(&second, "images/connect.png")
                .expect("survives"),
            other
        );
        assert_eq!(
            fs::read_to_string(&queued_run).expect("run"),
            "still-queued"
        );
    }

    fn open_store(label: &str) -> (TempDir, JobStore) {
        let temp = TempDir::new(label);
        let jobs_dir = temp.path().join("jobs");
        fs::create_dir_all(&jobs_dir).expect("jobs");
        (temp, JobStore::new(jobs_dir))
    }

    fn find_image(path: &str) -> Step {
        Step::create(StepAction::FindImage {
            image: path.to_string(),
            confidence: 0.95,
            timeout_ms: 1000,
        })
        .expect("step")
    }

    fn rgb_png() -> Vec<u8> {
        rgb_png_color([255, 0, 0])
    }

    fn rgb_png_color(pixel: [u8; 3]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&pixel).expect("png pixels");
        drop(writer);
        bytes
    }
}
