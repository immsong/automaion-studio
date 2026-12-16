use serde::de::Error as DeserializeError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::keyboard::Key;
use crate::mouse::MouseButton;

use super::JobError;
use super::id::{new_uuid, parse_uuid};

/// 한 Job 안의 Step. 배열에 놓인 순서가 실행 순서다.
///
/// 설정 수정과 순서 변경은 `id`를 유지한다. 복제할 때만 새 UUID를 발급한다.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    id: Uuid,
    #[serde(flatten)]
    action: StepAction,
}

impl Step {
    pub fn create(action: StepAction) -> Result<Self, JobError> {
        validate_action(&action)?;
        Ok(Self {
            id: new_uuid(),
            action,
        })
    }

    pub fn duplicate(&self) -> Self {
        Self {
            id: new_uuid(),
            action: self.action.clone(),
        }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn action(&self) -> &StepAction {
        &self.action
    }

    /// `find_image`가 가리키는 Job 상대 경로. 다른 Step은 이미지가 없다.
    pub fn image_reference(&self) -> Option<&str> {
        match &self.action {
            StepAction::FindImage { image, .. } => Some(image.as_str()),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Step {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = StepWire::deserialize(deserializer)?;
        let id = parse_uuid(&wire.id).map_err(DeserializeError::custom)?;
        validate_action(&wire.action).map_err(DeserializeError::custom)?;
        Ok(Step {
            id,
            action: wire.action,
        })
    }
}

#[derive(Debug, Deserialize)]
struct StepWire {
    id: String,
    #[serde(flatten)]
    action: StepAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum StepAction {
    FindImage {
        image: String,
        confidence: f64,
        timeout_ms: u64,
    },
    MouseMove {
        target: MouseTarget,
    },
    MouseClick {
        target: MouseTarget,
        #[serde(with = "mouse_button_serde")]
        button: MouseButton,
    },
    MouseDoubleClick {
        target: MouseTarget,
        #[serde(with = "mouse_button_serde")]
        button: MouseButton,
    },
    MouseButtonDown {
        target: MouseTarget,
        #[serde(with = "mouse_button_serde")]
        button: MouseButton,
    },
    MouseButtonUp {
        #[serde(with = "mouse_button_serde")]
        button: MouseButton,
    },
    MouseDrag {
        #[serde(with = "mouse_button_serde")]
        button: MouseButton,
        from: MouseTarget,
        to: MouseTarget,
    },
    MouseScroll {
        target: MouseTarget,
        notches: i32,
    },
    TypeText {
        text: String,
    },
    KeyPress {
        #[serde(with = "key_serde")]
        key: Key,
    },
    KeyDown {
        #[serde(with = "key_serde")]
        key: Key,
    },
    KeyUp {
        #[serde(with = "key_serde")]
        key: Key,
    },
    Shortcut {
        #[serde(with = "keys_serde")]
        modifiers: Vec<Key>,
        #[serde(with = "key_serde")]
        key: Key,
    },
    Wait {
        duration_ms: u64,
    },
}

/// 마우스 Step이 누르는 화면 위치.
///
/// `last_match`는 이번 Run에서 마지막으로 찾은 이미지의 중심이다.
/// Offset은 그 중심에서 픽셀 단위로 이동한 지점이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseTarget {
    LastMatch,
    LastMatchOffset { offset_x: i32, offset_y: i32 },
    Screen { x: i32, y: i32 },
}

impl MouseTarget {
    pub fn last_match() -> Self {
        Self::LastMatch
    }

    pub fn last_match_offset(offset_x: i32, offset_y: i32) -> Self {
        Self::LastMatchOffset { offset_x, offset_y }
    }

    pub fn screen(x: i32, y: i32) -> Self {
        Self::Screen { x, y }
    }
}

impl Serialize for MouseTarget {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match *self {
            Self::LastMatch => MouseTargetWire::LastMatch(LastMatchName::LastMatch),
            Self::LastMatchOffset { offset_x, offset_y } => MouseTargetWire::Offset(MatchOffset {
                origin: LastMatchName::LastMatch,
                offset_x,
                offset_y,
            }),
            Self::Screen { x, y } => MouseTargetWire::Screen(ScreenPoint { x, y }),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for MouseTarget {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match MouseTargetWire::deserialize(deserializer)? {
            MouseTargetWire::LastMatch(LastMatchName::LastMatch) => Ok(Self::LastMatch),
            MouseTargetWire::Offset(offset) => Ok(Self::LastMatchOffset {
                offset_x: offset.offset_x,
                offset_y: offset.offset_y,
            }),
            MouseTargetWire::Screen(point) => Ok(Self::Screen {
                x: point.x,
                y: point.y,
            }),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum MouseTargetWire {
    LastMatch(LastMatchName),
    Offset(MatchOffset),
    Screen(ScreenPoint),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LastMatchName {
    LastMatch,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MatchOffset {
    origin: LastMatchName,
    offset_x: i32,
    offset_y: i32,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScreenPoint {
    x: i32,
    y: i32,
}

fn validate_action(action: &StepAction) -> Result<(), JobError> {
    match action {
        StepAction::FindImage {
            image,
            confidence,
            timeout_ms,
        } => {
            validate_image_path(image)?;
            if !confidence.is_finite() || !(0.0..=1.0).contains(confidence) {
                return Err(JobError::invalid(format!(
                    "find_image confidence {confidence} must be between 0 and 1"
                )));
            }
            if *timeout_ms == 0 {
                return Err(JobError::invalid(
                    "find_image timeout_ms must be at least 1".to_string(),
                ));
            }
        }
        StepAction::MouseScroll { notches, .. } => validate_scroll_notches(*notches)?,
        StepAction::TypeText { text } => validate_text(text)?,
        StepAction::Shortcut { modifiers, key } => validate_shortcut(modifiers, *key)?,
        StepAction::Wait { duration_ms } => {
            if *duration_ms == 0 {
                return Err(JobError::invalid(
                    "wait duration_ms must be at least 1".to_string(),
                ));
            }
        }
        StepAction::MouseMove { .. }
        | StepAction::MouseClick { .. }
        | StepAction::MouseDoubleClick { .. }
        | StepAction::MouseButtonDown { .. }
        | StepAction::MouseButtonUp { .. }
        | StepAction::MouseDrag { .. }
        | StepAction::KeyPress { .. }
        | StepAction::KeyDown { .. }
        | StepAction::KeyUp { .. } => {}
    }

    Ok(())
}

pub(crate) fn validate_image_reference(image: &str) -> Result<(), JobError> {
    validate_image_path(image)
}

fn validate_image_path(image: &str) -> Result<(), JobError> {
    if image.contains('\\') {
        return Err(JobError::invalid(format!(
            "image path `{image}` must use '/' and stay inside images/"
        )));
    }

    let mut parts = image.split('/');
    if parts.next() != Some("images") {
        return Err(JobError::invalid(format!(
            "image path `{image}` must stay inside images/"
        )));
    }

    let mut file_name = None;
    for part in parts {
        if !is_image_segment(part) {
            return Err(JobError::invalid(format!(
                "image path `{image}` must stay inside images/"
            )));
        }
        file_name = Some(part);
    }

    let Some(file_name) = file_name else {
        return Err(JobError::invalid(format!(
            "image path `{image}` must stay inside images/"
        )));
    };
    if !file_name.ends_with(".png") || file_name == ".png" {
        return Err(JobError::invalid(format!(
            "image path `{image}` must be a .png file inside images/"
        )));
    }
    Ok(())
}

fn is_image_segment(part: &str) -> bool {
    if part.is_empty() || part == "." || part == ".." {
        return false;
    }
    part.chars()
        .all(|ch| !ch.is_control() && !matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}

/// 마우스 휠 1칸은 120이다. 0칸과 `i32`를 넘는 양은 입력으로 보낼 수 없다.
fn validate_scroll_notches(notches: i32) -> Result<(), JobError> {
    if notches == 0 {
        return Err(JobError::invalid(
            "mouse_scroll notches must not be 0".to_string(),
        ));
    }
    if notches.checked_mul(120).is_none() {
        return Err(JobError::invalid(format!(
            "mouse_scroll notches {notches} do not fit a wheel delta"
        )));
    }
    Ok(())
}

fn validate_text(text: &str) -> Result<(), JobError> {
    if text.is_empty() {
        return Err(JobError::invalid(
            "type_text text must not be empty".to_string(),
        ));
    }
    if text.chars().any(|ch| ch == '\0') {
        return Err(JobError::invalid(
            "type_text text must not contain a null character".to_string(),
        ));
    }
    Ok(())
}

fn validate_shortcut(modifiers: &[Key], key: Key) -> Result<(), JobError> {
    if modifiers.is_empty() {
        return Err(JobError::invalid(
            "shortcut needs at least one modifier".to_string(),
        ));
    }

    for (index, modifier) in modifiers.iter().copied().enumerate() {
        if !modifier.is_modifier() {
            return Err(JobError::invalid(format!(
                "shortcut modifier {modifier} is not a modifier"
            )));
        }
        if modifiers[..index].contains(&modifier) {
            return Err(JobError::invalid(format!(
                "shortcut modifier {modifier} is repeated"
            )));
        }
        if modifier == key {
            return Err(JobError::invalid(format!(
                "shortcut key {key} is also listed as a modifier"
            )));
        }
    }
    Ok(())
}

mod mouse_button_serde {
    use serde::de::Error as DeserializeError;
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::mouse::MouseButton;

    pub fn serialize<S>(button: &MouseButton, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&button.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<MouseButton, D::Error>
    where
        D: Deserializer<'de>,
    {
        let name = String::deserialize(deserializer)?;
        match name.as_str() {
            "left" => Ok(MouseButton::Left),
            "right" => Ok(MouseButton::Right),
            _ => Err(DeserializeError::custom(format!(
                "unsupported mouse button `{name}`"
            ))),
        }
    }
}

mod key_serde {
    use serde::de::Error as DeserializeError;
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::keyboard::Key;

    pub fn serialize<S>(key: &Key, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&key.to_string())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Key, D::Error>
    where
        D: Deserializer<'de>,
    {
        let name = String::deserialize(deserializer)?;
        Key::parse(&name)
            .ok_or_else(|| DeserializeError::custom(format!("unsupported key `{name}`")))
    }
}

mod keys_serde {
    use serde::de::Error as DeserializeError;
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::keyboard::Key;

    pub fn serialize<S>(keys: &Vec<Key>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        use serde::ser::SerializeSeq;
        let mut sequence = serializer.serialize_seq(Some(keys.len()))?;
        for key in keys {
            sequence.serialize_element(&key.to_string())?;
        }
        sequence.end()
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<Key>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let names = Vec::<String>::deserialize(deserializer)?;
        let mut keys = Vec::with_capacity(names.len());
        for name in names {
            let key = Key::parse(&name)
                .ok_or_else(|| DeserializeError::custom(format!("unsupported key `{name}`")))?;
            keys.push(key);
        }
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::{MouseTarget, Step, StepAction};
    use crate::keyboard::Key;
    use crate::mouse::MouseButton;

    #[test]
    fn duplicate_step_keeps_the_action_and_replaces_the_id() {
        let step = Step::create(StepAction::Wait { duration_ms: 20 }).expect("step");
        let copy = step.duplicate();

        assert_ne!(copy.id(), step.id());
        assert_eq!(copy.action(), step.action());
        assert_eq!(step.action(), &StepAction::Wait { duration_ms: 20 });
    }

    #[test]
    fn mouse_targets_round_trip() {
        let targets = [
            MouseTarget::last_match(),
            MouseTarget::screen(-8, 12),
            MouseTarget::last_match_offset(3, -4),
        ];
        for target in targets {
            let json = serde_json::to_string(&target).expect("serialize");
            let parsed: MouseTarget = serde_json::from_str(&json).expect("parse");
            assert_eq!(parsed, target, "{json}");
        }
    }

    #[test]
    fn shortcut_and_text_parameters_are_checked() {
        let empty = Step::create(StepAction::TypeText {
            text: String::new(),
        })
        .expect_err("empty");
        assert!(empty.to_string().contains("must not be empty"), "{empty}");

        let shortcut = Step::create(StepAction::Shortcut {
            modifiers: vec![Key::Ctrl, Key::Ctrl],
            key: Key::A,
        })
        .expect_err("repeat");
        assert!(shortcut.to_string().contains("repeated"), "{shortcut}");

        let click = Step::create(StepAction::MouseClick {
            target: MouseTarget::last_match(),
            button: MouseButton::Left,
        })
        .expect("click");
        assert!(matches!(
            click.action(),
            StepAction::MouseClick {
                button: MouseButton::Left,
                ..
            }
        ));
    }
}
