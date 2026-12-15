use std::fmt;

use serde::Serializer;
use uuid::Uuid;

use super::JobError;

const MAX_JOB_ID_LEN: usize = 64;

/// Job 디렉터리 이름과 `job.json`의 `id`에 쓰는 slug.
///
/// 생성 이후에는 바꾸지 않는다. 다른 PC로 같은 Job을 옮길 때는 이 값을 유지한다.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JobId(String);

impl JobId {
    pub fn parse(value: &str) -> Result<Self, JobError> {
        if !is_slug(value) {
            return Err(JobError::invalid(format!(
                "job id `{value}` must be a lowercase slug such as sensor-connect"
            )));
        }
        Ok(Self(value.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl serde::Serialize for JobId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl AsRef<str> for JobId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

fn is_slug(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_JOB_ID_LEN {
        return false;
    }

    let mut parts = value.split('-');
    let Some(first) = parts.next() else {
        return false;
    };
    if !is_slug_part(first) {
        return false;
    }
    for part in parts {
        if !is_slug_part(part) {
            return false;
        }
    }
    true
}

fn is_slug_part(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// `job.json`에 저장하는 hyphenated UUID. nil은 발급하지 않는다.
pub(crate) fn parse_uuid(value: &str) -> Result<Uuid, JobError> {
    let bytes = value.as_bytes();
    let hyphenated = bytes.len() == 36
        && bytes.get(8) == Some(&b'-')
        && bytes.get(13) == Some(&b'-')
        && bytes.get(18) == Some(&b'-')
        && bytes.get(23) == Some(&b'-');
    if !hyphenated {
        return Err(JobError::invalid(format!("id `{value}` is not a UUID")));
    }

    let id = Uuid::parse_str(value)
        .map_err(|_| JobError::invalid(format!("id `{value}` is not a UUID")))?;
    if id.is_nil() {
        return Err(JobError::invalid("id must not be nil".to_string()));
    }
    Ok(id)
}

pub(crate) fn new_uuid() -> Uuid {
    Uuid::new_v4()
}
