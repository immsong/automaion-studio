use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("failed to resolve the Core executable path: {source}")]
    ExecutablePath { source: std::io::Error },

    #[error("Core executable path has no directory: {executable}")]
    ExecutableDirectory { executable: PathBuf },

    #[error("failed to create directory {path}: {source}")]
    CreateDirectory {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to create configuration {path}: {source}")]
    CreateConfig {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to read configuration {path}: {source}")]
    ReadConfig {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("invalid configuration {path}: {message}")]
    InvalidConfig { path: PathBuf, message: String },

    #[error("failed to lock {path}: {source}")]
    Lock {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("another Automation Studio Core is already running for {data_dir}")]
    AlreadyRunning { data_dir: PathBuf },

    #[cfg(windows)]
    #[error("another Automation Studio Core is already running in this Windows session")]
    SessionAlreadyRunning,

    #[cfg(windows)]
    #[error("failed to create the Windows single-instance mutex: {message}")]
    SessionLock { message: String },

    #[error("failed to wait for shutdown: {message}")]
    Shutdown { message: String },

    #[error("failed to prepare Windows screen coordinates: {message}")]
    ScreenCoordinates { message: String },

    #[error("screen capture failed: {message}")]
    ScreenCapture { message: String },

    #[error("failed to write capture {path}: {source}")]
    WriteCapture {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to initialize the history database: {message}")]
    History { message: String },

    #[error("usage: automation-studio-core [capture [png-path]]")]
    Usage,
}
