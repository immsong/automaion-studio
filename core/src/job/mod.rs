//! Job, Step, Trigger 정의.
//!
//! `job.json`의 형식은 `schema_version`으로 구분한다. Step 배열의 앞에서 뒤로가
//! 실행 순서다. Job slug는 생성 이후 유지하고, Step과 Trigger의 UUID는 수정과
//! 재정렬 때 유지한다. 복제하면 새 ID를 발급한다.

#![allow(dead_code)]

#[allow(dead_code)]
mod id;
#[allow(dead_code)]
mod images;
#[allow(dead_code)]
mod step;
#[allow(dead_code)]
mod store;
#[allow(dead_code)]
mod trigger;

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub use id::JobId;
#[allow(unused_imports)]
pub use step::{MouseTarget, Step, StepAction};
#[allow(unused_imports)]
pub use store::{JobList, JobProblem, JobStore, JobStoreError};
#[allow(unused_imports)]
pub use trigger::{FileEventKind, Trigger, TriggerConfig};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum JobError {
    #[error("{message}")]
    Invalid { message: String },
}

impl JobError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid {
            message: message.into(),
        }
    }
}

/// 한 자동화 작업의 정의.
///
/// `id`는 표시 이름과 별개이며 생성 이후 바뀌지 않는다. `steps`의 순서가 실행 순서다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "JobFile")]
pub struct Job {
    schema_version: u32,
    id: JobId,
    name: String,
    enabled: bool,
    triggers: Vec<Trigger>,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct JobFile {
    schema_version: u32,
    id: String,
    name: String,
    enabled: bool,
    triggers: Vec<Trigger>,
    steps: Vec<Step>,
}

impl TryFrom<JobFile> for Job {
    type Error = JobError;

    fn try_from(file: JobFile) -> Result<Self, Self::Error> {
        if file.schema_version != SCHEMA_VERSION {
            return Err(JobError::invalid(format!(
                "schema_version {} is not supported",
                file.schema_version
            )));
        }

        let job = Self {
            schema_version: SCHEMA_VERSION,
            id: JobId::parse(&file.id)?,
            name: validated_name(&file.name)?,
            enabled: file.enabled,
            triggers: file.triggers,
            steps: file.steps,
        };
        job.ensure_unique_ids()?;
        Ok(job)
    }
}

impl Job {
    pub fn create(id: JobId, name: &str, enabled: bool) -> Result<Self, JobError> {
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            id,
            name: validated_name(name)?,
            enabled,
            triggers: Vec::new(),
            steps: Vec::new(),
        })
    }

    pub fn from_json(text: &str) -> Result<Self, JobError> {
        serde_json::from_str(text).map_err(|error| JobError::invalid(error.to_string()))
    }

    pub fn to_json(&self) -> Result<String, JobError> {
        serde_json::to_string_pretty(self).map_err(|error| JobError::invalid(error.to_string()))
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn id(&self) -> &JobId {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// 표시 이름만 바꾼다. Job ID는 그대로다.
    pub fn rename(&mut self, name: &str) -> Result<(), JobError> {
        self.name = validated_name(name)?;
        Ok(())
    }

    pub fn triggers(&self) -> &[Trigger] {
        &self.triggers
    }

    /// 실행 순서. 앞쪽 Step이 먼저 실행된다.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Step이 참조하는 `images/...png` 경로. 저장 시 이 파일이 있어야 한다.
    pub fn image_references(&self) -> Vec<&str> {
        self.steps
            .iter()
            .filter_map(Step::image_reference)
            .collect()
    }

    pub fn push_trigger(&mut self, trigger: Trigger) -> Result<(), JobError> {
        if self
            .triggers
            .iter()
            .any(|existing| existing.id() == trigger.id())
        {
            return Err(JobError::invalid(format!(
                "trigger id {} is duplicated",
                trigger.id()
            )));
        }
        self.triggers.push(trigger);
        Ok(())
    }

    pub fn push_step(&mut self, step: Step) -> Result<(), JobError> {
        if self.steps.iter().any(|existing| existing.id() == step.id()) {
            return Err(JobError::invalid(format!(
                "step id {} is duplicated",
                step.id()
            )));
        }
        self.steps.push(step);
        Ok(())
    }

    /// 같은 자리에 설정을 갈아끼운다. Step ID와 실행 순서는 유지한다.
    pub fn update_step(&mut self, step: Step) -> Result<(), JobError> {
        let index = self
            .steps
            .iter()
            .position(|existing| existing.id() == step.id())
            .ok_or_else(|| {
                JobError::invalid(format!("step {} does not belong to this job", step.id()))
            })?;
        self.steps[index] = step;
        Ok(())
    }

    /// 같은 자리에 Trigger 설정을 갈아끼운다. Trigger ID는 유지한다.
    pub fn update_trigger(&mut self, trigger: Trigger) -> Result<(), JobError> {
        let index = self
            .triggers
            .iter()
            .position(|existing| existing.id() == trigger.id())
            .ok_or_else(|| {
                JobError::invalid(format!(
                    "trigger {} does not belong to this job",
                    trigger.id()
                ))
            })?;
        self.triggers[index] = trigger;
        Ok(())
    }

    /// `ids` 순서로 Step을 다시 배치한다. 없는 ID를 만들거나 기존 ID를 버리지 않는다.
    pub fn reorder_steps(&mut self, ids: &[Uuid]) -> Result<(), JobError> {
        reorder_by_id(&mut self.steps, ids, Step::id, "step")
    }

    /// `ids` 순서로 Trigger를 다시 배치한다. 기존 Trigger ID는 유지한다.
    pub fn reorder_triggers(&mut self, ids: &[Uuid]) -> Result<(), JobError> {
        reorder_by_id(&mut self.triggers, ids, Trigger::id, "trigger")
    }

    pub fn duplicate_step(&self, id: Uuid) -> Result<Step, JobError> {
        self.steps
            .iter()
            .find(|step| step.id() == id)
            .map(Step::duplicate)
            .ok_or_else(|| JobError::invalid(format!("step {id} does not belong to this job")))
    }

    pub fn duplicate_trigger(&self, id: Uuid) -> Result<Trigger, JobError> {
        self.triggers
            .iter()
            .find(|trigger| trigger.id() == id)
            .map(Trigger::duplicate)
            .ok_or_else(|| JobError::invalid(format!("trigger {id} does not belong to this job")))
    }

    /// 같은 Core에 둘 별개의 Job. 새 slug와 새 Step/Trigger UUID를 발급한다.
    pub fn duplicate(&self, id: JobId) -> Result<Self, JobError> {
        if id == self.id {
            return Err(JobError::invalid(format!(
                "duplicated job needs a new id, not {}",
                self.id
            )));
        }

        Ok(Self {
            schema_version: SCHEMA_VERSION,
            id,
            name: self.name.clone(),
            enabled: self.enabled,
            triggers: self.triggers.iter().map(Trigger::duplicate).collect(),
            steps: self.steps.iter().map(Step::duplicate).collect(),
        })
    }

    fn ensure_unique_ids(&self) -> Result<(), JobError> {
        ensure_unique(self.steps.iter().map(Step::id), "step")?;
        ensure_unique(self.triggers.iter().map(Trigger::id), "trigger")
    }
}

fn validated_name(name: &str) -> Result<String, JobError> {
    if name.trim().is_empty() {
        return Err(JobError::invalid("job name must not be empty".to_string()));
    }
    Ok(name.to_string())
}

fn ensure_unique(ids: impl Iterator<Item = Uuid>, label: &str) -> Result<(), JobError> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(JobError::invalid(format!("{label} id {id} is duplicated")));
        }
    }
    Ok(())
}

fn reorder_by_id<T, F>(
    items: &mut Vec<T>,
    ids: &[Uuid],
    id_of: F,
    label: &str,
) -> Result<(), JobError>
where
    T: Clone,
    F: Fn(&T) -> Uuid,
{
    if ids.len() != items.len() {
        return Err(JobError::invalid(format!(
            "{label} order must list every {label} once"
        )));
    }

    let mut next = Vec::with_capacity(items.len());
    for id in ids {
        if next.iter().any(|item| id_of(item) == *id) {
            return Err(JobError::invalid(format!("{label} id {id} is repeated")));
        }
        let position = items
            .iter()
            .position(|item| id_of(item) == *id)
            .ok_or_else(|| {
                JobError::invalid(format!("{label} {id} does not belong to this job"))
            })?;
        next.push(items[position].clone());
    }

    *items = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{
        FileEventKind, Job, JobId, MouseTarget, SCHEMA_VERSION, Step, StepAction, Trigger,
        TriggerConfig,
    };
    use crate::keyboard::Key;
    use crate::mouse::MouseButton;

    const SENSOR_CONNECT: &str = r#"{
  "schema_version": 1,
  "id": "sensor-connect",
  "name": "Sensor Connect",
  "enabled": true,
  "triggers": [
    {
      "id": "c8de48fd-a5c2-4c29-95f1-99a32d4f17cb",
      "type": "manual"
    },
    {
      "id": "502b88cb-23b2-421c-b4e7-bceae83e2ce0",
      "type": "interval",
      "seconds": 300
    }
  ],
  "steps": [
    {
      "id": "1cfa4883-deed-4eac-b9be-31049f31243a",
      "type": "find_image",
      "image": "images/connect.png",
      "confidence": 0.95,
      "timeout_ms": 5000
    },
    {
      "id": "f5ab4d70-cc6a-4e9b-9e8d-a29fd8df329e",
      "type": "mouse_click",
      "target": "last_match",
      "button": "left"
    },
    {
      "id": "e02e9216-9ec6-4f1d-a156-039d663b9f18",
      "type": "wait",
      "duration_ms": 1000
    },
    {
      "id": "bd827e53-f47b-4cea-95a0-a80b6592f82d",
      "type": "find_image",
      "image": "images/connected.png",
      "confidence": 0.95,
      "timeout_ms": 10000
    }
  ]
}"#;

    #[test]
    fn design_example_keeps_execution_order_and_ids() {
        let job = Job::from_json(SENSOR_CONNECT).expect("example");

        assert_eq!(job.schema_version(), SCHEMA_VERSION);
        assert_eq!(job.id().as_str(), "sensor-connect");
        assert_eq!(job.name(), "Sensor Connect");
        assert!(job.enabled());
        assert_eq!(
            job.triggers().iter().map(Trigger::id).collect::<Vec<_>>(),
            vec![
                uuid("c8de48fd-a5c2-4c29-95f1-99a32d4f17cb"),
                uuid("502b88cb-23b2-421c-b4e7-bceae83e2ce0"),
            ]
        );
        assert_eq!(
            job.triggers()[1].config(),
            &TriggerConfig::Interval { seconds: 300 }
        );

        let step_ids: Vec<_> = job.steps().iter().map(Step::id).collect();
        assert_eq!(
            step_ids,
            vec![
                uuid("1cfa4883-deed-4eac-b9be-31049f31243a"),
                uuid("f5ab4d70-cc6a-4e9b-9e8d-a29fd8df329e"),
                uuid("e02e9216-9ec6-4f1d-a156-039d663b9f18"),
                uuid("bd827e53-f47b-4cea-95a0-a80b6592f82d"),
            ]
        );
        assert!(matches!(
            job.steps()[1].action(),
            StepAction::MouseClick {
                target: MouseTarget::LastMatch,
                button: MouseButton::Left,
            }
        ));

        let restored = Job::from_json(&job.to_json().expect("json")).expect("round trip");
        assert_eq!(restored, job);
    }

    #[test]
    fn reorder_and_edit_keep_existing_ids() {
        let mut job = Job::from_json(SENSOR_CONNECT).expect("example");
        let original_ids: Vec<_> = job.steps().iter().map(Step::id).collect();
        let mut reversed = original_ids.clone();
        reversed.reverse();

        job.reorder_steps(&reversed).expect("reorder");
        assert_eq!(
            job.steps().iter().map(Step::id).collect::<Vec<_>>(),
            reversed
        );

        let edited = Step::create(StepAction::Wait { duration_ms: 250 }).expect("replacement");
        let error = job.update_step(edited).expect_err("new id");
        assert!(error.to_string().contains("does not belong"), "{error}");
        assert_eq!(
            job.steps().iter().map(Step::id).collect::<Vec<_>>(),
            reversed
        );

        let kept_id = reversed[0];
        let current = job
            .steps()
            .iter()
            .find(|step| step.id() == kept_id)
            .expect("step")
            .clone();
        let StepAction::FindImage {
            image,
            confidence,
            timeout_ms,
        } = current.action().clone()
        else {
            panic!("first step after reverse is the last find_image");
        };
        let updated = replace_find_image(kept_id, image, confidence, timeout_ms + 5);
        job.update_step(updated).expect("edit");

        let edited_step = job
            .steps()
            .iter()
            .find(|step| step.id() == kept_id)
            .expect("kept");
        assert_eq!(edited_step.id(), kept_id);
        assert!(matches!(
            edited_step.action(),
            StepAction::FindImage {
                timeout_ms: 10005,
                ..
            }
        ));
        assert_eq!(job.steps()[0].id(), kept_id);
        assert_eq!(job.id().as_str(), "sensor-connect");
    }

    #[test]
    fn failed_reorder_leaves_the_existing_order() {
        let mut job = Job::from_json(SENSOR_CONNECT).expect("example");
        let ids: Vec<_> = job.steps().iter().map(Step::id).collect();

        let error = job.reorder_steps(&ids[..2]).expect_err("short");
        assert!(error.to_string().contains("once"), "{error}");
        assert_eq!(job.steps().iter().map(Step::id).collect::<Vec<_>>(), ids);
    }

    #[test]
    fn duplication_issues_new_ids_and_keeps_order() {
        let mut job = sample_job();
        let copy = job
            .duplicate(JobId::parse("sensor-connect-copy").expect("id"))
            .expect("copy");

        assert_eq!(copy.id().as_str(), "sensor-connect-copy");
        assert_eq!(copy.name(), job.name());
        assert_eq!(copy.enabled(), job.enabled());
        assert_ids_are_disjoint(copy_ids(&copy), original_ids(&job));
        assert_eq!(copy.steps().len(), job.steps().len());
        assert_eq!(copy.triggers().len(), job.triggers().len());
        assert!(matches!(
            copy.steps()[0].action(),
            StepAction::FindImage { .. }
        ));
        assert!(matches!(
            copy.steps()[1].action(),
            StepAction::MouseClick { .. }
        ));
        assert!(matches!(copy.triggers()[0].config(), TriggerConfig::Manual));

        let same_id = job.duplicate(JobId::parse("sensor-connect").expect("id"));
        assert!(same_id.is_err());

        let copied_step = job.duplicate_step(job.steps()[0].id()).expect("step copy");
        assert_ne!(copied_step.id(), job.steps()[0].id());
        assert_eq!(copied_step.action(), job.steps()[0].action());
        assert_eq!(
            job.steps()[0].id(),
            uuid("1cfa4883-deed-4eac-b9be-31049f31243a")
        );

        let trigger_id = job.triggers()[1].id();
        let copied_trigger = job.duplicate_trigger(trigger_id).expect("trigger copy");
        assert_ne!(copied_trigger.id(), trigger_id);
        assert_eq!(copied_trigger.config(), job.triggers()[1].config());

        let mut edited = serde_json::to_value(&job.triggers()[1]).expect("trigger json");
        edited["seconds"] = serde_json::json!(120);
        let edited: Trigger = serde_json::from_value(edited).expect("edited trigger");
        job.update_trigger(edited).expect("edit trigger");
        assert_eq!(job.triggers()[1].id(), trigger_id);
        assert_eq!(
            job.triggers()[1].config(),
            &TriggerConfig::Interval { seconds: 120 }
        );
    }

    #[test]
    fn rename_keeps_the_job_id() {
        let mut job = sample_job();
        job.rename("Sensor Connect 2").expect("rename");
        job.set_enabled(false);

        assert_eq!(job.id().as_str(), "sensor-connect");
        assert_eq!(job.name(), "Sensor Connect 2");
        assert!(!job.enabled());

        let error = job.rename("   ").expect_err("blank");
        assert!(error.to_string().contains("name"), "{error}");
        assert_eq!(job.name(), "Sensor Connect 2");
    }

    #[test]
    fn input_steps_and_file_http_triggers_round_trip() {
        let mut job =
            Job::create(JobId::parse("collect-data").expect("id"), "Collect", true).expect("job");
        job.push_trigger(
            Trigger::create(TriggerConfig::FileEvent {
                path: r"C:\data\in.csv".to_string(),
                events: vec![
                    FileEventKind::Created,
                    FileEventKind::Modified,
                    FileEventKind::Deleted,
                ],
            })
            .expect("file"),
        )
        .expect("push file");
        job.push_trigger(Trigger::create(TriggerConfig::Http).expect("http"))
            .expect("push http");
        job.push_step(
            Step::create(StepAction::MouseMove {
                target: MouseTarget::screen(10, -20),
            })
            .expect("move"),
        )
        .expect("push move");
        job.push_step(
            Step::create(StepAction::MouseDrag {
                button: MouseButton::Left,
                from: MouseTarget::screen(1, 2),
                to: MouseTarget::last_match_offset(4, 5),
            })
            .expect("drag"),
        )
        .expect("push drag");
        job.push_step(
            Step::create(StepAction::MouseScroll {
                target: MouseTarget::last_match(),
                notches: -2,
            })
            .expect("scroll"),
        )
        .expect("push scroll");
        job.push_step(
            Step::create(StepAction::MouseButtonUp {
                button: MouseButton::Right,
            })
            .expect("up"),
        )
        .expect("push up");
        job.push_step(
            Step::create(StepAction::TypeText {
                text: "sensor".to_string(),
            })
            .expect("text"),
        )
        .expect("push text");
        job.push_step(Step::create(StepAction::KeyPress { key: Key::Enter }).expect("key"))
            .expect("push key");
        job.push_step(
            Step::create(StepAction::Shortcut {
                modifiers: vec![Key::Ctrl, Key::Shift],
                key: Key::A,
            })
            .expect("shortcut"),
        )
        .expect("push shortcut");

        let trigger_ids: Vec<_> = job.triggers().iter().map(Trigger::id).collect();
        let mut trigger_order = trigger_ids.clone();
        trigger_order.reverse();
        job.reorder_triggers(&trigger_order)
            .expect("reorder triggers");
        assert_eq!(
            job.triggers().iter().map(Trigger::id).collect::<Vec<_>>(),
            trigger_order
        );
        assert!(matches!(job.triggers()[0].config(), TriggerConfig::Http));

        let restored = Job::from_json(&job.to_json().expect("json")).expect("parse");
        assert_eq!(restored, job);
    }

    #[test]
    fn invalid_definitions_are_rejected() {
        let cases = [
            (
                SENSOR_CONNECT.replace("\"schema_version\": 1", "\"schema_version\": 2"),
                "schema_version",
            ),
            (
                SENSOR_CONNECT.replace("\"sensor-connect\"", "\"Sensor_Connect\""),
                "job id",
            ),
            (
                SENSOR_CONNECT.replace("\"name\": \"Sensor Connect\"", "\"name\": \" \""),
                "job name",
            ),
            (
                SENSOR_CONNECT.replace(
                    "1cfa4883-deed-4eac-b9be-31049f31243a",
                    "00000000-0000-0000-0000-000000000000",
                ),
                "nil",
            ),
            (
                SENSOR_CONNECT.replace("1cfa4883-deed-4eac-b9be-31049f31243a", "not-a-uuid"),
                "not a UUID",
            ),
            (
                SENSOR_CONNECT.replace("\"confidence\": 0.95", "\"confidence\": 1.2"),
                "confidence",
            ),
            (
                SENSOR_CONNECT.replace("\"timeout_ms\": 5000", "\"timeout_ms\": 0"),
                "timeout_ms",
            ),
            (
                SENSOR_CONNECT.replace("\"images/connect.png\"", "\"../connect.png\""),
                "images/",
            ),
            (
                SENSOR_CONNECT.replace("\"images/connect.png\"", "\"images/connect.jpg\""),
                ".png",
            ),
            (
                SENSOR_CONNECT.replace("\"seconds\": 300", "\"seconds\": 0"),
                "seconds",
            ),
            (
                SENSOR_CONNECT.replace("\"type\": \"wait\"", "\"type\": \"sleep\""),
                "unknown variant",
            ),
            (
                SENSOR_CONNECT.replace(
                    "\"duration_ms\": 1000",
                    "\"duration_ms\": 1000, \"extra\": true",
                ),
                "unknown field",
            ),
        ];

        for (json, fragment) in cases {
            let error = Job::from_json(&json).expect_err(fragment);
            assert!(
                error.to_string().contains(fragment),
                "expected `{fragment}` in `{error}`"
            );
        }

        let duplicated = SENSOR_CONNECT.replace(
            "bd827e53-f47b-4cea-95a0-a80b6592f82d",
            "1cfa4883-deed-4eac-b9be-31049f31243a",
        );
        let error = Job::from_json(&duplicated).expect_err("duplicate step");
        assert!(error.to_string().contains("duplicated"), "{error}");
    }

    #[test]
    fn file_event_and_keyboard_parameters_are_checked() {
        let missing_events = r#"{
          "schema_version": 1,
          "id": "watch-file",
          "name": "Watch",
          "enabled": true,
          "triggers": [{
            "id": "c8de48fd-a5c2-4c29-95f1-99a32d4f17cb",
            "type": "file_event",
            "path": "C:\\data\\*.csv",
            "events": ["created"]
          }],
          "steps": []
        }"#;
        let wildcard = Job::from_json(missing_events).expect_err("wildcard");
        assert!(wildcard.to_string().contains("wildcard"), "{wildcard}");

        let shortcut = r#"{
          "schema_version": 1,
          "id": "keys",
          "name": "Keys",
          "enabled": false,
          "triggers": [{
            "id": "c8de48fd-a5c2-4c29-95f1-99a32d4f17cb",
            "type": "http"
          }],
          "steps": [{
            "id": "1cfa4883-deed-4eac-b9be-31049f31243a",
            "type": "shortcut",
            "modifiers": ["enter"],
            "key": "a"
          }]
        }"#;
        let error = Job::from_json(shortcut).expect_err("modifier");
        assert!(error.to_string().contains("not a modifier"), "{error}");

        let scroll = Step::create(StepAction::MouseScroll {
            target: MouseTarget::screen(0, 0),
            notches: 0,
        })
        .expect_err("scroll");
        assert!(scroll.to_string().contains("notches"), "{scroll}");
    }

    fn sample_job() -> Job {
        Job::from_json(SENSOR_CONNECT).expect("example")
    }

    fn uuid(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("uuid")
    }

    fn replace_find_image(id: Uuid, image: String, confidence: f64, timeout_ms: u64) -> Step {
        let json = serde_json::json!({
            "id": id.to_string(),
            "type": "find_image",
            "image": image,
            "confidence": confidence,
            "timeout_ms": timeout_ms,
        });
        serde_json::from_value(json).expect("step")
    }

    fn original_ids(job: &Job) -> Vec<Uuid> {
        job.steps()
            .iter()
            .map(Step::id)
            .chain(job.triggers().iter().map(Trigger::id))
            .collect()
    }

    fn copy_ids(job: &Job) -> Vec<Uuid> {
        original_ids(job)
    }

    fn assert_ids_are_disjoint(left: Vec<Uuid>, right: Vec<Uuid>) {
        assert_eq!(left.len(), right.len());
        assert!(left.iter().all(|id| !right.contains(id)));
        assert!(right.iter().all(|id| !left.contains(id)));
    }
}
