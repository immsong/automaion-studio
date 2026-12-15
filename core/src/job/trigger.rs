use serde::de::Error as DeserializeError;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use super::JobError;
use super::id::{new_uuid, parse_uuid};

/// Job 실행 요청을 만드는 Trigger.
///
/// Step과 같이 수정·순서 변경 때는 기존 UUID를 유지하고, 복제 때만 새로 발급한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Trigger {
    id: Uuid,
    #[serde(flatten)]
    config: TriggerConfig,
}

impl Trigger {
    pub fn create(config: TriggerConfig) -> Result<Self, JobError> {
        validate_config(&config)?;
        Ok(Self {
            id: new_uuid(),
            config,
        })
    }

    pub fn duplicate(&self) -> Self {
        Self {
            id: new_uuid(),
            config: self.config.clone(),
        }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn config(&self) -> &TriggerConfig {
        &self.config
    }
}

impl<'de> Deserialize<'de> for Trigger {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = TriggerWire::deserialize(deserializer)?;
        let id = parse_uuid(&wire.id).map_err(DeserializeError::custom)?;
        validate_config(&wire.config).map_err(DeserializeError::custom)?;
        Ok(Trigger {
            id,
            config: wire.config,
        })
    }
}

#[derive(Debug, Deserialize)]
struct TriggerWire {
    id: String,
    #[serde(flatten)]
    config: TriggerConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerConfig {
    Manual,
    Interval {
        seconds: u64,
    },
    FileEvent {
        path: String,
        events: Vec<FileEventKind>,
    },
    Http,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileEventKind {
    Created,
    Modified,
    Deleted,
}

fn validate_config(config: &TriggerConfig) -> Result<(), JobError> {
    match config {
        TriggerConfig::Manual | TriggerConfig::Http => Ok(()),
        TriggerConfig::Interval { seconds } => {
            if *seconds == 0 {
                return Err(JobError::invalid(
                    "interval seconds must be at least 1".to_string(),
                ));
            }
            Ok(())
        }
        TriggerConfig::FileEvent { path, events } => {
            validate_watched_file(path)?;
            if events.is_empty() {
                return Err(JobError::invalid(
                    "file event needs at least one event".to_string(),
                ));
            }
            for (index, event) in events.iter().enumerate() {
                if events[..index].contains(event) {
                    return Err(JobError::invalid(format!(
                        "file event `{event}` is repeated"
                    )));
                }
            }
            Ok(())
        }
    }
}

fn validate_watched_file(path: &str) -> Result<(), JobError> {
    if path.is_empty() || path.chars().any(|ch| ch.is_control()) {
        return Err(JobError::invalid(
            "file event path must be a file path".to_string(),
        ));
    }
    if path.ends_with('/') || path.ends_with('\\') {
        return Err(JobError::invalid(
            "file event path must be a file, not a directory".to_string(),
        ));
    }
    if path.contains('*') || path.contains('?') {
        return Err(JobError::invalid(
            "file event path cannot contain a wildcard".to_string(),
        ));
    }
    Ok(())
}

impl std::fmt::Display for FileEventKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Created => "created",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
        };
        formatter.write_str(name)
    }
}
