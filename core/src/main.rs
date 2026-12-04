mod config;
mod error;
mod instance;
mod paths;
mod shutdown;

use std::env;
use std::process::ExitCode;

use error::CoreError;
use paths::RuntimePaths;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("automation-studio-core: {error}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), CoreError> {
    let executable = env::current_exe().map_err(|source| CoreError::ExecutablePath { source })?;
    let paths = RuntimePaths::from_executable(&executable)?;
    paths.create_directories()?;

    let loaded = config::load_or_create(&paths.config_file())?;
    if loaded.created_default {
        println!(
            "Created default configuration: {}",
            paths.config_file().display()
        );
    }

    let _instance = instance::InstanceLock::acquire(&paths.data_dir())?;

    println!("Automation Studio Core {}", env!("CARGO_PKG_VERSION"));
    println!("Data directory: {}", paths.data_dir().display());
    println!("Configured bind: {}", loaded.config.bind_endpoint());
    println!("Press Ctrl+C to stop.");

    shutdown::wait_for_shutdown()?;

    println!("Core stopped.");
    Ok(())
}
