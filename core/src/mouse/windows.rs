use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use super::{
    MouseAction, MouseButton, MouseError, PlannedEvent, Request, VirtualScreen, failed, plan,
};

const POSITION: u32 = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;

pub(super) fn execute(request: Request) -> Result<(), MouseError> {
    let action = request.action();
    crate::screen::ensure_capture_coordinates().map_err(|error| {
        failed(
            action,
            format!("could not prepare Windows screen coordinates: {error}"),
        )
    })?;

    let screen = virtual_screen().map_err(|message| failed(action, message))?;
    let events = plan(&screen, request)?;
    if events.is_empty() {
        return Err(failed(action, "mouse action produced no input events"));
    }

    send(action, &events)
}

fn virtual_screen() -> Result<VirtualScreen, String> {
    // 화면 좌표를 읽는 다른 Win32 호출과 같이, DPI 인식을 맞춘 뒤의 물리 픽셀이다.
    let origin_x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let origin_y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    VirtualScreen::new(origin_x, origin_y, width, height)
}

fn send(action: MouseAction, events: &[PlannedEvent]) -> Result<(), MouseError> {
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
    let (dx, dy, mouse_data, flags) = match *event {
        PlannedEvent::MoveTo { dx, dy } => (dx, dy, 0, POSITION),
        PlannedEvent::Button { button, down } => (0, 0, 0, button_flag(button, down)),
        PlannedEvent::MoveButton {
            dx,
            dy,
            button,
            down,
        } => (dx, dy, 0, POSITION | button_flag(button, down)),
        PlannedEvent::Wheel { delta } => (0, 0, delta.cast_unsigned(), MOUSEEVENTF_WHEEL),
    };

    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn button_flag(button: MouseButton, down: bool) -> u32 {
    match (button, down) {
        (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
        (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
    }
}
