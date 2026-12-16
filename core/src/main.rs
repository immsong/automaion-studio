mod config;
mod error;
mod history;
mod instance;
mod job;
mod keyboard;
mod matching;
mod mouse;
mod paths;
mod screen;
mod shutdown;

use std::env;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use error::CoreError;
use paths::RuntimePaths;
use screen::ScreenCapture;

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
    let command = command_from_args(env::args().skip(1))?;

    // 화면 좌표를 읽는 Win32 호출보다 먼저 DPI 인식을 고정한다.
    screen::ensure_capture_coordinates().map_err(|error| CoreError::ScreenCoordinates {
        message: error.to_string(),
    })?;

    match command {
        Command::Serve => serve(),
        Command::Capture { png_path } => write_capture(&png_path),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Serve,
    Capture { png_path: PathBuf },
}

fn command_from_args<I, S>(args: I) -> Result<Command, CoreError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(Command::Serve);
    };
    if command.as_ref() != "capture" {
        return Err(CoreError::Usage);
    }

    let png_path = match args.next() {
        Some(path) => {
            let path = path.as_ref();
            if path.is_empty() {
                return Err(CoreError::Usage);
            }
            PathBuf::from(path)
        }
        None => PathBuf::from("capture.png"),
    };
    if args.next().is_some() {
        return Err(CoreError::Usage);
    }

    Ok(Command::Capture { png_path })
}

fn write_capture(png_path: &Path) -> Result<(), CoreError> {
    let captured = screen::capture_screen().map_err(|error| CoreError::ScreenCapture {
        message: error.to_string(),
    })?;
    check_capture_coordinates(&captured)?;

    let file = File::create(png_path).map_err(|source| CoreError::WriteCapture {
        path: png_path.to_path_buf(),
        source,
    })?;
    captured
        .write_png(file)
        .map_err(|error| CoreError::ScreenCapture {
            message: error.to_string(),
        })?;

    println!(
        "Virtual screen: origin ({}, {}), {}x{}",
        captured.origin_x, captured.origin_y, captured.width, captured.height
    );
    if let Some((screen_x, screen_y)) = captured.pixel_to_screen(0, 0) {
        println!("Pixel (0, 0) is screen ({screen_x}, {screen_y})");
    }
    for monitor in &captured.monitors {
        let role = if monitor.primary { " primary" } else { "" };
        println!(
            "Monitor {}{}: ({}, {}) {}x{} dpi {}x{}",
            monitor.name,
            role,
            monitor.x,
            monitor.y,
            monitor.width,
            monitor.height,
            monitor.dpi_x,
            monitor.dpi_y
        );
    }
    println!("Wrote {}", png_path.display());
    Ok(())
}

fn check_capture_coordinates(captured: &ScreenCapture) -> Result<(), CoreError> {
    let Some((origin_x, origin_y)) = captured.pixel_to_screen(0, 0) else {
        return Err(CoreError::ScreenCapture {
            message: "captured image has no pixel at (0, 0)".to_string(),
        });
    };
    if (origin_x, origin_y) != (captured.origin_x, captured.origin_y) {
        return Err(CoreError::ScreenCapture {
            message: format!(
                "pixel (0, 0) is screen ({origin_x}, {origin_y}), expected ({}, {})",
                captured.origin_x, captured.origin_y
            ),
        });
    }

    for monitor in &captured.monitors {
        let last_x = monitor
            .x
            .checked_add(i32::try_from(monitor.width - 1).map_err(|_| {
                CoreError::ScreenCapture {
                    message: format!(
                        "monitor {} width does not fit a screen coordinate",
                        monitor.name
                    ),
                }
            })?);
        let last_y = monitor
            .y
            .checked_add(i32::try_from(monitor.height - 1).map_err(|_| {
                CoreError::ScreenCapture {
                    message: format!(
                        "monitor {} height does not fit a screen coordinate",
                        monitor.name
                    ),
                }
            })?);
        let (Some(last_x), Some(last_y)) = (last_x, last_y) else {
            return Err(CoreError::ScreenCapture {
                message: format!("monitor {} bounds overflow", monitor.name),
            });
        };

        for (screen_x, screen_y) in [(monitor.x, monitor.y), (last_x, last_y)] {
            let Some((pixel_x, pixel_y)) = captured.screen_to_pixel(screen_x, screen_y) else {
                return Err(CoreError::ScreenCapture {
                    message: format!(
                        "monitor {} point ({screen_x}, {screen_y}) is outside the captured image",
                        monitor.name
                    ),
                });
            };
            if captured.pixel_to_screen(pixel_x, pixel_y) != Some((screen_x, screen_y)) {
                return Err(CoreError::ScreenCapture {
                    message: format!(
                        "monitor {} point ({screen_x}, {screen_y}) does not round-trip",
                        monitor.name
                    ),
                });
            }
        }
    }

    Ok(())
}

fn serve() -> Result<(), CoreError> {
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
    let history =
        history::HistoryStore::open(&paths.history_db()).map_err(|error| CoreError::History {
            message: error.to_string(),
        })?;
    let restarted = history
        .fail_unfinished_runs(
            history::current_time_ms().map_err(|error| CoreError::History {
                message: error.to_string(),
            })?,
        )
        .map_err(|error| CoreError::History {
            message: error.to_string(),
        })?;
    if !restarted.is_empty() {
        println!(
            "Marked {} unfinished run(s) as failed after restart.",
            restarted.len()
        );
    }

    println!("Automation Studio Core {}", env!("CARGO_PKG_VERSION"));
    println!("Data directory: {}", paths.data_dir().display());
    println!("History database: {}", history.path().display());
    println!("Configured bind: {}", loaded.config.bind_endpoint());
    println!("Press Ctrl+C to stop.");

    shutdown::wait_for_shutdown()?;

    println!("Core stopped.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Command, command_from_args};

    #[test]
    fn no_arguments_start_the_server() {
        let command = command_from_args(std::iter::empty::<&str>()).expect("command");
        assert_eq!(command, Command::Serve);
    }

    #[test]
    fn capture_without_a_path_writes_capture_png() {
        let command = command_from_args(["capture"]).expect("command");
        assert_eq!(
            command,
            Command::Capture {
                png_path: "capture.png".into(),
            }
        );
    }

    #[test]
    fn capture_uses_the_given_png_path() {
        let command = command_from_args(["capture", "desktop.png"]).expect("command");
        assert_eq!(
            command,
            Command::Capture {
                png_path: "desktop.png".into(),
            }
        );
    }

    #[test]
    fn unknown_commands_and_extra_capture_arguments_are_rejected() {
        let unknown = command_from_args(["serve"]).expect_err("unknown");
        assert!(unknown.to_string().contains("usage"), "{unknown}");

        let extra = command_from_args(["capture", "a.png", "b.png"]).expect_err("extra");
        assert!(extra.to_string().contains("usage"), "{extra}");

        let empty = command_from_args(["capture", ""]).expect_err("empty");
        assert!(empty.to_string().contains("usage"), "{empty}");
    }
}
