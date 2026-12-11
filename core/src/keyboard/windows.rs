use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, SendInput,
};

use super::{KeyboardAction, KeyboardError, PlannedEvent, Request, failed, plan};

pub(super) fn execute(request: Request<'_>) -> Result<(), KeyboardError> {
    let action = request.action();
    let events = plan(request)?;
    if events.is_empty() {
        return Err(failed(action, "keyboard action produced no input events"));
    }

    send(action, &events)
}

fn send(action: KeyboardAction, events: &[PlannedEvent]) -> Result<(), KeyboardError> {
    let mut inputs = Vec::with_capacity(events.len());
    for event in events {
        inputs.push(input_event(event));
    }

    // SAFETY: inputs는 SendInput가 반환될 때까지 유효하고, cbSize는 INPUT 크기다.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent == inputs.len() as u32 {
        return Ok(());
    }

    let code = unsafe { GetLastError() };
    let total = inputs.len();
    let message = if sent == 0 {
        format!("SendInput inserted no events: Win32 error {code}")
    } else {
        format!(
            "SendInput inserted {sent} of {total} events and the rest were not sent: Win32 error {code}"
        )
    };
    Err(failed(action, message))
}

fn input_event(event: &PlannedEvent) -> INPUT {
    // 가상 키는 wVk만 넣는다. 스캔 코드는 시스템이 채우고, 오른쪽 수정 키와
    // 방향 키처럼 넘패드와 겹치는 키만 확장 플래그를 붙인다.
    // 문자열은 wVk를 0으로 두고 UTF-16 코드 단위를 그대로 넣는다.
    let (virtual_key, scan, mut flags, down) = match *event {
        PlannedEvent::Unicode { unit, down } => (0, unit, KEYEVENTF_UNICODE, down),
        PlannedEvent::VirtualKey { key, down } => {
            let flags = if key.is_extended() {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            };
            (key.virtual_key(), 0, flags, down)
        }
    };
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }

    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: virtual_key,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
