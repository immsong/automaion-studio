use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use crate::error::CoreError;

/// 같은 데이터 디렉터리를 쓰는 두 번째 프로세스를 막는다.
///
/// Windows에서는 사용자 세션당 Core 하나만 허용한다. 잠금은 프로세스 종료 시 풀린다.
#[derive(Debug)]
#[must_use = "dropping the lock allows another Core to start"]
pub struct InstanceLock {
    file: File,
    // Held until drop so the session mutex is released with the data-directory lock.
    #[cfg(windows)]
    #[allow(dead_code)]
    session_mutex: SessionMutex,
}

impl InstanceLock {
    pub fn acquire(data_dir: &Path) -> Result<Self, CoreError> {
        #[cfg(windows)]
        let session_mutex = SessionMutex::acquire()?;

        let file = lock_data_directory(data_dir)?;

        Ok(Self {
            file,
            #[cfg(windows)]
            session_mutex,
        })
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn lock_data_directory(data_dir: &Path) -> Result<File, CoreError> {
    let path = data_dir.join("core.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| CoreError::Lock {
            path: path.clone(),
            source,
        })?;

    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(CoreError::AlreadyRunning {
            data_dir: data_dir.to_path_buf(),
        }),
        Err(TryLockError::Error(source)) => Err(CoreError::Lock { path, source }),
    }
}

#[cfg(windows)]
#[derive(Debug)]
struct SessionMutex {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl SessionMutex {
    fn acquire() -> Result<Self, CoreError> {
        use windows_sys::Win32::Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, TRUE,
        };
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let name: Vec<u16> = "Local\\AutomationStudioCore\0".encode_utf16().collect();

        // SAFETY: `name` is NUL-terminated UTF-16. A null security descriptor uses the
        // default DACL. The returned handle is closed in `Drop`.
        let handle = unsafe { CreateMutexW(std::ptr::null(), TRUE, name.as_ptr()) };
        if handle.is_null() {
            let code = unsafe { GetLastError() };
            return Err(CoreError::SessionLock {
                message: format!("Win32 error {code}"),
            });
        }

        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            unsafe {
                CloseHandle(handle);
            }
            return Err(CoreError::SessionAlreadyRunning);
        }

        Ok(Self { handle })
    }
}

#[cfg(windows)]
impl Drop for SessionMutex {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::ReleaseMutex;

        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::InstanceLock;
    use crate::paths::test_support::TempDir;

    #[test]
    fn a_second_lock_on_the_same_data_directory_fails_until_the_first_is_released() {
        let temp = TempDir::new("lock");
        let data_dir = temp.path().join("data");
        std::fs::create_dir_all(&data_dir).expect("create data dir");
        let data_dir_text = data_dir.to_str().expect("utf-8 temp path");

        let directory = super::lock_data_directory(&data_dir).expect("directory lock");
        let blocked = super::lock_data_directory(&data_dir).expect_err("second directory lock");
        let blocked_message = blocked.to_string();
        assert!(
            blocked_message.contains(data_dir_text),
            "{blocked_message}"
        );
        drop(directory);

        let first = InstanceLock::acquire(&data_dir).expect("first lock");
        let second = InstanceLock::acquire(&data_dir).expect_err("second lock");
        let message = second.to_string();
        // Windows는 같은 세션의 두 번째 Core를 디렉터리 잠금보다 먼저 거절한다.
        #[cfg(windows)]
        assert!(message.contains("Windows session"), "{message}");
        #[cfg(not(windows))]
        assert!(message.contains(data_dir_text), "{message}");

        drop(first);

        let third = InstanceLock::acquire(&data_dir).expect("lock after release");
        drop(third);
    }
}
