use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;

use serde::Deserialize;

use crate::error::CoreError;

pub const DEFAULT_BIND_ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
pub const DEFAULT_PORT: u16 = 8740;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bind_address: IpAddr,
    pub port: u16,
}

impl Config {
    pub fn bind_endpoint(&self) -> String {
        match self.bind_address {
            IpAddr::V4(address) => format!("{address}:{}", self.port),
            IpAddr::V6(address) => format!("[{address}]:{}", self.port),
        }
    }
}

#[derive(Debug)]
pub struct LoadedConfig {
    pub config: Config,
    pub created_default: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default = "default_bind_address")]
    bind_address: String,
    port: u16,
}

fn default_bind_address() -> String {
    DEFAULT_BIND_ADDRESS.to_string()
}

fn default_config_toml() -> String {
    format!(
        "# Automation Studio Core\n\
         # bind_address defaults to {bind} when the key is omitted.\n\
         # Keep this process on a trusted network. The API has no authentication.\n\
         \n\
         bind_address = \"{bind}\"\n\
         port = {port}\n",
        bind = DEFAULT_BIND_ADDRESS,
        port = DEFAULT_PORT,
    )
}

/// 설정 파일이 없으면 기본 파일을 만든다. 있는 파일은 덮어쓰지 않는다.
pub fn load_or_create(path: &Path) -> Result<LoadedConfig, CoreError> {
    let created_default = create_default_if_missing(path)?;
    let text = std::fs::read_to_string(path).map_err(|source| CoreError::ReadConfig {
        path: path.to_path_buf(),
        source,
    })?;
    let config = parse_config(path, &text)?;

    Ok(LoadedConfig {
        config,
        created_default,
    })
}

fn create_default_if_missing(path: &Path) -> Result<bool, CoreError> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(source) => {
            return Err(CoreError::CreateConfig {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    if let Err(source) = std::io::Write::write_all(&mut file, default_config_toml().as_bytes()) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(CoreError::CreateConfig {
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(true)
}

fn parse_config(path: &Path, text: &str) -> Result<Config, CoreError> {
    let file: ConfigFile = toml::from_str(text).map_err(|error| CoreError::InvalidConfig {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;

    if file.port == 0 {
        return Err(CoreError::InvalidConfig {
            path: path.to_path_buf(),
            message: "port must be between 1 and 65535".to_string(),
        });
    }

    let bind_address: IpAddr = file
        .bind_address
        .parse()
        .map_err(|_| CoreError::InvalidConfig {
            path: path.to_path_buf(),
            message: format!("bind_address '{}' is not an IP address", file.bind_address),
        })?;

    Ok(Config {
        bind_address,
        port: file.port,
    })
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::{Config, DEFAULT_BIND_ADDRESS, DEFAULT_PORT, load_or_create};
    use crate::paths::test_support::TempDir;

    #[test]
    fn missing_file_is_created_with_the_default_bind_and_port() {
        let temp = TempDir::new("config-create");
        let path = temp.path().join("config.toml");

        let loaded = load_or_create(&path).expect("create default config");

        assert!(loaded.created_default);
        assert_eq!(loaded.config.bind_address, DEFAULT_BIND_ADDRESS);
        assert_eq!(loaded.config.port, DEFAULT_PORT);
        assert_eq!(loaded.config.bind_endpoint(), "0.0.0.0:8740");

        let text = std::fs::read_to_string(&path).expect("read config");
        assert!(text.contains("port = 8740"), "{text}");
    }

    #[test]
    fn existing_file_is_not_replaced() {
        let temp = TempDir::new("config-keep");
        let path = temp.path().join("config.toml");
        std::fs::write(&path, "bind_address = \"127.0.0.1\"\nport = 9\n").expect("write config");

        let loaded = load_or_create(&path).expect("load config");

        assert!(!loaded.created_default);
        assert_eq!(
            loaded.config,
            Config {
                bind_address: Ipv4Addr::LOCALHOST.into(),
                port: 9,
            }
        );
        let text = std::fs::read_to_string(&path).expect("read config");
        assert!(text.contains("127.0.0.1"), "{text}");
    }

    #[test]
    fn omitted_bind_address_uses_the_default() {
        let temp = TempDir::new("config-bind");
        let path = temp.path().join("config.toml");
        std::fs::write(&path, "port = 1234\n").expect("write config");

        let loaded = load_or_create(&path).expect("load config");

        assert_eq!(loaded.config.bind_address, DEFAULT_BIND_ADDRESS);
        assert_eq!(loaded.config.port, 1234);
    }

    #[test]
    fn ipv6_bind_address_is_bracketed() {
        let config = Config {
            bind_address: Ipv6Addr::LOCALHOST.into(),
            port: 8740,
        };
        assert_eq!(config.bind_endpoint(), "[::1]:8740");
    }

    #[test]
    fn invalid_files_are_rejected_and_left_in_place() {
        let cases = [
            ("port = \"nope\"\n", "invalid type"),
            ("bind_address = \"127.0.0.1\"\n", "missing field"),
            ("port = 0\n", "port must be between 1 and 65535"),
            ("port = 1\nextra = true\n", "unknown field"),
            (
                "bind_address = \"localhost\"\nport = 1\n",
                "not an IP address",
            ),
        ];

        for (index, (contents, expected)) in cases.iter().enumerate() {
            let temp = TempDir::new(&format!("config-invalid-{index}"));
            let path = temp.path().join("config.toml");
            std::fs::write(&path, contents).expect("write config");

            let error = load_or_create(&path).expect_err("invalid config");
            let message = error.to_string();
            assert!(
                message.contains(expected),
                "contents {contents:?} produced {message}"
            );
            assert_eq!(
                std::fs::read_to_string(&path).expect("config remains"),
                *contents
            );
        }
    }
}
