use std::path::{Path, PathBuf};

use crate::error::CoreError;

/// 실행 파일 위치 기준의 런타임 경로.
///
/// 현재 작업 디렉터리는 사용하지 않는다. `jobs`, `history`, `logs`는 `data/` 아래에 둔다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePaths {
    executable_directory: PathBuf,
}

impl RuntimePaths {
    pub fn from_executable(executable: &Path) -> Result<Self, CoreError> {
        let executable_directory = executable
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| CoreError::ExecutableDirectory {
                executable: executable.to_path_buf(),
            })?;

        Ok(Self {
            executable_directory: executable_directory.to_path_buf(),
        })
    }

    pub fn data_dir(&self) -> PathBuf {
        self.executable_directory.join("data")
    }

    pub fn jobs_dir(&self) -> PathBuf {
        self.data_dir().join("jobs")
    }

    pub fn history_dir(&self) -> PathBuf {
        self.data_dir().join("history")
    }

    pub fn history_db(&self) -> PathBuf {
        self.history_dir().join("history.db")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir().join("logs")
    }

    pub fn config_file(&self) -> PathBuf {
        self.data_dir().join("config.toml")
    }

    pub fn create_directories(&self) -> Result<(), CoreError> {
        let directories = [
            self.data_dir(),
            self.jobs_dir(),
            self.history_dir(),
            self.logs_dir(),
        ];

        for directory in directories {
            std::fs::create_dir_all(&directory).map_err(|source| CoreError::CreateDirectory {
                path: directory,
                source,
            })?;
        }

        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    pub struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        pub fn new(label: &str) -> Self {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "automation-studio-core-{label}-{}-{sequence}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("create temp directory");
            Self { path }
        }

        pub fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::RuntimePaths;
    use super::test_support::TempDir;

    #[test]
    fn directories_follow_the_executable_and_not_a_relative_name() {
        let executable = Path::new("/Applications/Automation Studio/automation-studio-core");
        let paths = RuntimePaths::from_executable(executable).expect("executable directory");

        assert_eq!(
            paths.data_dir(),
            Path::new("/Applications/Automation Studio/data")
        );
        assert_eq!(
            paths.jobs_dir(),
            Path::new("/Applications/Automation Studio/data/jobs")
        );
        assert_eq!(
            paths.history_dir(),
            Path::new("/Applications/Automation Studio/data/history")
        );
        assert_eq!(
            paths.history_db(),
            Path::new("/Applications/Automation Studio/data/history/history.db")
        );
        assert_eq!(
            paths.logs_dir(),
            Path::new("/Applications/Automation Studio/data/logs")
        );
        assert_eq!(
            paths.config_file(),
            Path::new("/Applications/Automation Studio/data/config.toml")
        );
    }

    #[test]
    fn executable_without_a_directory_is_rejected() {
        let error = RuntimePaths::from_executable(Path::new("automation-studio-core"))
            .expect_err("bare file name");
        let message = error.to_string();
        assert!(message.contains("automation-studio-core"), "{message}");
    }

    #[test]
    fn create_directories_creates_the_runtime_layout() {
        let temp = TempDir::new("paths");
        let executable = temp.path().join("automation-studio-core");
        let paths = RuntimePaths::from_executable(&executable).expect("executable directory");

        paths.create_directories().expect("create directories");

        assert!(paths.data_dir().is_dir());
        assert!(paths.jobs_dir().is_dir());
        assert!(paths.history_dir().is_dir());
        assert!(paths.logs_dir().is_dir());
    }

    #[test]
    fn create_directories_reports_the_path_when_the_parent_is_a_file() {
        let temp = TempDir::new("paths-error");
        let blocker = temp.path().join("not-a-directory");
        std::fs::write(&blocker, b"file").expect("write blocker");

        let paths = RuntimePaths::from_executable(&blocker.join("automation-studio-core"))
            .expect("executable directory");
        let error = paths.create_directories().expect_err("parent is a file");
        let message = error.to_string();

        assert!(message.contains("not-a-directory"), "{message}");
    }
}
