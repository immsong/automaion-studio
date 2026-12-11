//! Windows 가상 화면 좌표로 마우스를 움직이고 버튼을 누른다.
//!
//! 좌표는 [`screen`] 캡처와 같은 물리 픽셀이다. Per-Monitor V2를 켠 뒤
//! `MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`로 넣는다. 주 모니터의
//! 왼쪽이나 위쪽은 음수다. DIP로 다시 나누지 않는다.
//!
//! 클릭, 더블클릭, 드래그, 스크롤은 좌표 이동과 버튼 동작을 한 번의 입력으로
//! 넣는다. 버튼 Up은 커서를 움직이지 않는다. 누른 상태에서 움직이면 드래그가 된다.

#![allow(dead_code)]

#[cfg(windows)]
mod windows;

use std::fmt;

use thiserror::Error;

/// `SendInput` 절대 좌표가 한 축에서 구분할 수 있는 픽셀 수.
///
/// 0은 가상 화면의 첫 픽셀, 65535는 마지막 픽셀이다. 이보다 긴 축은
/// 픽셀마다 다른 좌표를 만들 수 없다.
const ABSOLUTE_PIXELS: i32 = 65536;
const WHEEL_DELTA: i32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

impl fmt::Display for MouseButton {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Left => formatter.write_str("left"),
            Self::Right => formatter.write_str("right"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    Move,
    Click,
    DoubleClick,
    ButtonDown,
    ButtonUp,
    Drag,
    Scroll,
}

impl fmt::Display for MouseAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Move => "mouse move",
            Self::Click => "mouse click",
            Self::DoubleClick => "mouse double-click",
            Self::ButtonDown => "mouse button down",
            Self::ButtonUp => "mouse button up",
            Self::Drag => "mouse drag",
            Self::Scroll => "mouse scroll",
        };
        formatter.write_str(name)
    }
}

#[derive(Debug, Error)]
pub enum MouseError {
    #[error("mouse input is supported only on Windows")]
    UnsupportedPlatform,

    #[error("{action} failed: {message}")]
    Failed {
        action: MouseAction,
        message: String,
    },
}

/// 가상 화면의 `(x, y)` 픽셀로 커서를 옮긴다.
///
/// 버튼이 이미 눌려 있으면 이 이동은 드래그가 된다. 누른 채 옮기려면 [`drag`]를 쓴다.
pub fn move_to(x: i32, y: i32) -> Result<(), MouseError> {
    dispatch(Request::Move { x, y })
}

/// 가상 화면의 `(x, y)`에서 `button`을 한 번 클릭한다.
pub fn click(button: MouseButton, x: i32, y: i32) -> Result<(), MouseError> {
    dispatch(Request::Click { button, x, y })
}

/// 가상 화면의 `(x, y)`에서 `button`을 두 번 클릭한다.
pub fn double_click(button: MouseButton, x: i32, y: i32) -> Result<(), MouseError> {
    dispatch(Request::DoubleClick { button, x, y })
}

/// 가상 화면의 `(x, y)`로 옮긴 뒤 `button`을 누른 채로 둔다.
pub fn button_down(button: MouseButton, x: i32, y: i32) -> Result<(), MouseError> {
    dispatch(Request::ButtonDown { button, x, y })
}

/// 현재 커서 위치에서 `button`을 뗀다. 커서는 움직이지 않는다.
pub fn button_up(button: MouseButton) -> Result<(), MouseError> {
    dispatch(Request::ButtonUp { button })
}

/// `button`을 `(from_x, from_y)`에서 누른 채 `(to_x, to_y)`로 옮기고 뗀다.
pub fn drag(
    button: MouseButton,
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
) -> Result<(), MouseError> {
    dispatch(Request::Drag {
        button,
        from_x,
        from_y,
        to_x,
        to_y,
    })
}

/// `(x, y)` 위에서 휠을 `notches`칸 돌린다.
///
/// 양수는 휠을 사용자 반대 방향으로 돌린다. 1칸은 `WHEEL_DELTA`(120)다.
pub fn scroll(x: i32, y: i32, notches: i32) -> Result<(), MouseError> {
    dispatch(Request::Scroll { x, y, notches })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Move {
        x: i32,
        y: i32,
    },
    Click {
        button: MouseButton,
        x: i32,
        y: i32,
    },
    DoubleClick {
        button: MouseButton,
        x: i32,
        y: i32,
    },
    ButtonDown {
        button: MouseButton,
        x: i32,
        y: i32,
    },
    ButtonUp {
        button: MouseButton,
    },
    Drag {
        button: MouseButton,
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
    },
    Scroll {
        x: i32,
        y: i32,
        notches: i32,
    },
}

impl Request {
    fn action(self) -> MouseAction {
        match self {
            Self::Move { .. } => MouseAction::Move,
            Self::Click { .. } => MouseAction::Click,
            Self::DoubleClick { .. } => MouseAction::DoubleClick,
            Self::ButtonDown { .. } => MouseAction::ButtonDown,
            Self::ButtonUp { .. } => MouseAction::ButtonUp,
            Self::Drag { .. } => MouseAction::Drag,
            Self::Scroll { .. } => MouseAction::Scroll,
        }
    }

    fn check_arguments(self) -> Result<(), MouseError> {
        if let Self::Scroll { notches, .. } = self {
            wheel_delta(self.action(), notches)?;
        }
        Ok(())
    }
}

fn dispatch(request: Request) -> Result<(), MouseError> {
    request.check_arguments()?;

    #[cfg(windows)]
    {
        windows::execute(request)
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        Err(MouseError::UnsupportedPlatform)
    }
}

fn failed(action: MouseAction, message: impl Into<String>) -> MouseError {
    MouseError::Failed {
        action,
        message: message.into(),
    }
}

fn wheel_delta(action: MouseAction, notches: i32) -> Result<i32, MouseError> {
    if notches == 0 {
        return Err(failed(action, "scroll amount 0 does not move the wheel"));
    }

    notches.checked_mul(WHEEL_DELTA).ok_or_else(|| {
        failed(
            action,
            format!("scroll amount {notches} does not fit a wheel delta"),
        )
    })
}

/// 캡처와 같은 가상 화면 사각형. 픽셀 원점은 `(origin_x, origin_y)`다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VirtualScreen {
    origin_x: i32,
    origin_y: i32,
    width: u32,
    height: u32,
}

impl VirtualScreen {
    fn new(origin_x: i32, origin_y: i32, width: i32, height: i32) -> Result<Self, String> {
        if width <= 0 || height <= 0 {
            return Err(format!("virtual screen size {width}x{height} is empty"));
        }
        if width > ABSOLUTE_PIXELS || height > ABSOLUTE_PIXELS {
            return Err(format!(
                "virtual screen size {width}x{height} is larger than {ABSOLUTE_PIXELS} pixels on one axis, so absolute mouse input cannot address every pixel"
            ));
        }

        let width = width as u32;
        let height = height as u32;
        bounds_fit(origin_x, width)?;
        bounds_fit(origin_y, height)?;

        Ok(Self {
            origin_x,
            origin_y,
            width,
            height,
        })
    }

    fn absolute_point(&self, x: i32, y: i32) -> Result<(i32, i32), String> {
        let offset_x = axis_offset(x, self.origin_x, self.width);
        let offset_y = axis_offset(y, self.origin_y, self.height);
        let (Some(offset_x), Some(offset_y)) = (offset_x, offset_y) else {
            return Err(format!(
                "screen coordinate ({x}, {y}) is outside the virtual screen ({}, {}, {}x{})",
                self.origin_x, self.origin_y, self.width, self.height
            ));
        };

        Ok((
            pixel_to_absolute(offset_x, self.width),
            pixel_to_absolute(offset_y, self.height),
        ))
    }
}

fn bounds_fit(origin: i32, extent: u32) -> Result<(), String> {
    let extent = i32::try_from(extent)
        .map_err(|_| format!("virtual screen extent {extent} does not fit a Windows coordinate"))?;
    if origin.checked_add(extent).is_none() {
        return Err(format!(
            "virtual screen bounds overflow at {origin} with size {extent}"
        ));
    }
    Ok(())
}

fn axis_offset(position: i32, origin: i32, extent: u32) -> Option<u32> {
    let delta = position.checked_sub(origin)?;
    if delta < 0 {
        return None;
    }

    let extent = i32::try_from(extent).ok()?;
    if delta >= extent {
        return None;
    }
    Some(delta as u32)
}

/// Windows는 절대 좌표를 `absolute * (extent - 1) / 65535` 픽셀로 되돌린다.
/// 같은 픽셀로 돌아가도록, 그 나눗셈의 결과가 `offset`이 되는 가장 작은 값을 고른다.
/// `extent`로 나누면 마지막 픽셀과 모니터 경계가 한 픽셀 어긋난다.
fn pixel_to_absolute(offset: u32, extent: u32) -> i32 {
    if offset == 0 || extent <= 1 {
        return 0;
    }

    let offset = i64::from(offset);
    let span = i64::from(extent) - 1;
    let absolute = (offset * 65535 + span - 1) / span;
    absolute as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlannedEvent {
    MoveTo {
        dx: i32,
        dy: i32,
    },
    Button {
        button: MouseButton,
        down: bool,
    },
    MoveButton {
        dx: i32,
        dy: i32,
        button: MouseButton,
        down: bool,
    },
    Wheel {
        delta: i32,
    },
}

fn plan(screen: &VirtualScreen, request: Request) -> Result<Vec<PlannedEvent>, MouseError> {
    request.check_arguments()?;
    let action = request.action();

    match request {
        Request::Move { x, y } => {
            let (dx, dy) = locate(screen, action, x, y)?;
            Ok(vec![PlannedEvent::MoveTo { dx, dy }])
        }
        Request::Click { button, x, y } => {
            let (dx, dy) = locate(screen, action, x, y)?;
            Ok(click_events(dx, dy, button, 1))
        }
        Request::DoubleClick { button, x, y } => {
            let (dx, dy) = locate(screen, action, x, y)?;
            Ok(click_events(dx, dy, button, 2))
        }
        Request::ButtonDown { button, x, y } => {
            let (dx, dy) = locate(screen, action, x, y)?;
            Ok(vec![PlannedEvent::MoveButton {
                dx,
                dy,
                button,
                down: true,
            }])
        }
        Request::ButtonUp { button } => Ok(vec![PlannedEvent::Button {
            button,
            down: false,
        }]),
        Request::Drag {
            button,
            from_x,
            from_y,
            to_x,
            to_y,
        } => {
            let (start_x, start_y) = locate(screen, action, from_x, from_y)
                .map_err(|error| prefix_failure(error, "drag start: "))?;
            let (end_x, end_y) = locate(screen, action, to_x, to_y)
                .map_err(|error| prefix_failure(error, "drag end: "))?;
            Ok(vec![
                PlannedEvent::MoveButton {
                    dx: start_x,
                    dy: start_y,
                    button,
                    down: true,
                },
                PlannedEvent::MoveTo {
                    dx: end_x,
                    dy: end_y,
                },
                PlannedEvent::MoveButton {
                    dx: end_x,
                    dy: end_y,
                    button,
                    down: false,
                },
            ])
        }
        Request::Scroll { x, y, notches } => {
            let (dx, dy) = locate(screen, action, x, y)?;
            let delta = wheel_delta(action, notches)?;
            Ok(vec![
                PlannedEvent::MoveTo { dx, dy },
                PlannedEvent::Wheel { delta },
            ])
        }
    }
}

fn locate(
    screen: &VirtualScreen,
    action: MouseAction,
    x: i32,
    y: i32,
) -> Result<(i32, i32), MouseError> {
    screen
        .absolute_point(x, y)
        .map_err(|message| failed(action, message))
}

fn prefix_failure(error: MouseError, prefix: &str) -> MouseError {
    match error {
        MouseError::Failed { action, message } => failed(action, format!("{prefix}{message}")),
        other => other,
    }
}

fn click_events(dx: i32, dy: i32, button: MouseButton, times: usize) -> Vec<PlannedEvent> {
    let mut events = Vec::with_capacity(times * 2);
    for _ in 0..times {
        events.push(PlannedEvent::MoveButton {
            dx,
            dy,
            button,
            down: true,
        });
        events.push(PlannedEvent::MoveButton {
            dx,
            dy,
            button,
            down: false,
        });
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop(origin: (i32, i32), size: (i32, i32)) -> VirtualScreen {
        VirtualScreen::new(origin.0, origin.1, size.0, size.1).expect("virtual screen")
    }

    /// Windows가 절대 좌표를 되돌리는 식: `absolute * (extent - 1) / 65535`.
    fn windows_pixel(absolute: i32, extent: u32) -> i32 {
        let span = i64::from(extent) - 1;
        i32::try_from(i64::from(absolute) * span / 65535).expect("pixel")
    }

    fn assert_round_trip(screen: &VirtualScreen, x: i32, y: i32) {
        let (dx, dy) = screen.absolute_point(x, y).expect("inside");
        assert!((0..=65535).contains(&dx), "dx {dx}");
        assert!((0..=65535).contains(&dy), "dy {dy}");
        assert_eq!(
            windows_pixel(dx, screen.width),
            x - screen.origin_x,
            "x {x} -> {dx}"
        );
        assert_eq!(
            windows_pixel(dy, screen.height),
            y - screen.origin_y,
            "y {y} -> {dy}"
        );
    }

    #[test]
    fn absolute_coordinates_round_trip_through_negative_origins() {
        let screen = desktop((-1920, -1080), (3840, 2160));

        let (left, top) = screen.absolute_point(-1920, -1080).expect("origin");
        assert_eq!((left, top), (0, 0));

        let (right, bottom) = screen.absolute_point(1919, 1079).expect("far corner");
        assert_eq!((right, bottom), (65535, 65535));

        assert_round_trip(&screen, 0, 0);
        assert_round_trip(&screen, -1, -1);
        assert_round_trip(&screen, -1795, 383);

        for x in screen.origin_x..screen.origin_x + screen.width as i32 {
            assert_round_trip(&screen, x, screen.origin_y);
        }
        for y in screen.origin_y..screen.origin_y + screen.height as i32 {
            assert_round_trip(&screen, screen.origin_x, y);
        }
    }

    #[test]
    fn monitor_seam_stays_on_the_correct_side() {
        let screen = desktop((-1920, 0), (3840, 1080));

        assert_round_trip(&screen, -1920, 0);
        assert_round_trip(&screen, -1, 0);
        assert_round_trip(&screen, 0, 0);
        assert_round_trip(&screen, 1919, 1079);

        let (before_seam, _) = screen.absolute_point(-1, 0).expect("left");
        let (after_seam, _) = screen.absolute_point(0, 0).expect("right");
        assert!(before_seam < after_seam);
        assert_eq!(windows_pixel(before_seam, screen.width), 1919);
        assert_eq!(windows_pixel(after_seam, screen.width), 1920);
    }

    #[test]
    fn primary_monitor_corners_keep_the_same_pixels() {
        let screen = desktop((0, 0), (1920, 1080));
        assert_round_trip(&screen, 0, 0);
        assert_round_trip(&screen, 1919, 1079);

        let (dx, dy) = screen.absolute_point(0, 0).expect("origin");
        assert_eq!((dx, dy), (0, 0));
        let (dx, dy) = screen.absolute_point(1919, 1079).expect("corner");
        assert_eq!((dx, dy), (65535, 65535));
    }

    #[test]
    fn points_outside_the_virtual_screen_are_rejected() {
        let screen = desktop((-1920, -1080), (3840, 2160));
        let outside = [
            (-1921, 0),
            (0, -1081),
            (1920, 0),
            (0, 1080),
            (i32::MIN, i32::MIN),
        ];

        for (x, y) in outside {
            let error = move_request(&screen, x, y).expect_err("outside");
            assert!(
                matches!(
                    error,
                    MouseError::Failed {
                        action: MouseAction::Move,
                        ..
                    }
                ),
                "{error}"
            );
            let message = error.to_string();
            assert!(message.contains("outside"), "{message}");
            assert!(message.contains(&format!("({x}, {y})")), "{message}");
        }
    }

    #[test]
    fn click_double_click_and_drag_use_the_same_absolute_point() {
        let screen = desktop((-1920, -1080), (3840, 2160));
        let (dx, dy) = screen.absolute_point(-10, 20).expect("point");
        let (end_x, end_y) = screen.absolute_point(30, 40).expect("end");

        let click = plan(
            &screen,
            Request::Click {
                button: MouseButton::Left,
                x: -10,
                y: 20,
            },
        )
        .expect("click");
        assert_eq!(
            click,
            vec![
                PlannedEvent::MoveButton {
                    dx,
                    dy,
                    button: MouseButton::Left,
                    down: true,
                },
                PlannedEvent::MoveButton {
                    dx,
                    dy,
                    button: MouseButton::Left,
                    down: false,
                },
            ]
        );

        let right = plan(
            &screen,
            Request::DoubleClick {
                button: MouseButton::Right,
                x: -10,
                y: 20,
            },
        )
        .expect("double");
        assert_eq!(right.len(), 4);
        assert!(right.iter().all(|event| matches!(
            event,
            PlannedEvent::MoveButton {
                dx: point_x,
                dy: point_y,
                button: MouseButton::Right,
                ..
            } if *point_x == dx && *point_y == dy
        )));
        assert!(matches!(
            right[0],
            PlannedEvent::MoveButton { down: true, .. }
        ));
        assert!(matches!(
            right[3],
            PlannedEvent::MoveButton { down: false, .. }
        ));

        let drag = plan(
            &screen,
            Request::Drag {
                button: MouseButton::Left,
                from_x: -10,
                from_y: 20,
                to_x: 30,
                to_y: 40,
            },
        )
        .expect("drag");
        assert_eq!(
            drag,
            vec![
                PlannedEvent::MoveButton {
                    dx,
                    dy,
                    button: MouseButton::Left,
                    down: true,
                },
                PlannedEvent::MoveTo {
                    dx: end_x,
                    dy: end_y,
                },
                PlannedEvent::MoveButton {
                    dx: end_x,
                    dy: end_y,
                    button: MouseButton::Left,
                    down: false,
                },
            ]
        );
    }

    #[test]
    fn button_down_moves_and_button_up_does_not() {
        let screen = desktop((0, 0), (100, 100));
        let down = plan(
            &screen,
            Request::ButtonDown {
                button: MouseButton::Right,
                x: 4,
                y: 5,
            },
        )
        .expect("down");
        let (dx, dy) = screen.absolute_point(4, 5).expect("point");
        assert_eq!(
            down,
            vec![PlannedEvent::MoveButton {
                dx,
                dy,
                button: MouseButton::Right,
                down: true,
            }]
        );

        let up = plan(
            &screen,
            Request::ButtonUp {
                button: MouseButton::Right,
            },
        )
        .expect("up");
        assert_eq!(
            up,
            vec![PlannedEvent::Button {
                button: MouseButton::Right,
                down: false,
            }]
        );
    }

    #[test]
    fn drag_reports_which_endpoint_is_outside() {
        let screen = desktop((0, 0), (100, 100));

        let start = plan(
            &screen,
            Request::Drag {
                button: MouseButton::Left,
                from_x: -1,
                from_y: 0,
                to_x: 1,
                to_y: 1,
            },
        )
        .expect_err("start");
        assert!(start.to_string().contains("drag start"), "{start}");

        let end = plan(
            &screen,
            Request::Drag {
                button: MouseButton::Left,
                from_x: 1,
                from_y: 1,
                to_x: 100,
                to_y: 1,
            },
        )
        .expect_err("end");
        assert!(end.to_string().contains("drag end"), "{end}");
        assert!(
            matches!(
                end,
                MouseError::Failed {
                    action: MouseAction::Drag,
                    ..
                }
            ),
            "{end}"
        );
    }

    #[test]
    fn scroll_wheel_delta_is_notches_times_wheel_delta() {
        let screen = desktop((-1920, 0), (1920, 1080));
        let (dx, dy) = screen.absolute_point(-20, 15).expect("point");
        let events = plan(
            &screen,
            Request::Scroll {
                x: -20,
                y: 15,
                notches: -2,
            },
        )
        .expect("scroll");
        assert_eq!(
            events,
            vec![
                PlannedEvent::MoveTo { dx, dy },
                PlannedEvent::Wheel { delta: -240 },
            ]
        );
    }

    #[test]
    fn invalid_scroll_amounts_are_rejected() {
        let zero = scroll(0, 0, 0).expect_err("zero");
        assert!(
            matches!(
                zero,
                MouseError::Failed {
                    action: MouseAction::Scroll,
                    ..
                }
            ),
            "{zero}"
        );
        assert!(zero.to_string().contains("0"), "{zero}");

        let overflow = scroll(0, 0, i32::MAX).expect_err("overflow");
        assert!(overflow.to_string().contains("does not fit"), "{overflow}");

        let negative = scroll(0, 0, i32::MIN).expect_err("min");
        assert!(negative.to_string().contains("does not fit"), "{negative}");
    }

    #[test]
    fn empty_or_unaddressable_virtual_screens_are_rejected() {
        let empty = VirtualScreen::new(0, 0, 0, 10).expect_err("empty");
        assert!(empty.contains("empty"), "{empty}");

        let negative = VirtualScreen::new(0, 0, 10, -1).expect_err("negative");
        assert!(negative.contains("empty"), "{negative}");

        let huge = VirtualScreen::new(0, 0, ABSOLUTE_PIXELS + 1, 10).expect_err("huge");
        assert!(huge.contains("cannot address"), "{huge}");

        let overflow = VirtualScreen::new(i32::MAX, 0, 1, 10).expect_err("overflow");
        assert!(overflow.contains("overflow"), "{overflow}");

        let widest = desktop((0, 0), (ABSOLUTE_PIXELS, 1));
        assert_round_trip(&widest, ABSOLUTE_PIXELS - 1, 0);
    }

    #[cfg(not(windows))]
    #[test]
    fn mouse_input_requires_windows() {
        let moved = move_to(0, 0).expect_err("move");
        let clicked = click(MouseButton::Left, 1, 1).expect_err("click");
        let doubled = double_click(MouseButton::Right, 1, 1).expect_err("double");
        let down = button_down(MouseButton::Left, 1, 1).expect_err("down");
        let up = button_up(MouseButton::Left).expect_err("up");
        let dragged = drag(MouseButton::Left, 0, 0, 1, 1).expect_err("drag");
        let scrolled = scroll(1, 1, 1).expect_err("scroll");

        for error in [moved, clicked, doubled, down, up, dragged, scrolled] {
            assert!(matches!(error, MouseError::UnsupportedPlatform), "{error}");
        }
    }

    fn move_request(
        screen: &VirtualScreen,
        x: i32,
        y: i32,
    ) -> Result<Vec<PlannedEvent>, MouseError> {
        plan(screen, Request::Move { x, y })
    }
}
