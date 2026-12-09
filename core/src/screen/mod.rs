//! Windows 가상 화면 전체를 물리 픽셀로 캡처한다.
//!
//! 좌표는 Per-Monitor V2 가상 화면 픽셀이다. 버퍼의 `(0, 0)`은
//! `(origin_x, origin_y)`이고, 주 모니터의 왼쪽이나 위쪽은 음수다.
//! 이 픽셀을 DIP로 다시 바꾸지 않는다. 마우스 입력도 같은 좌표를 쓴다.
//!
//! `capture` 명령이 이 API로 PNG를 저장한다. 이미지 검색과 입력도 같은 좌표를 쓴다.
#![allow(dead_code)]

#[cfg(windows)]
mod windows;

use std::collections::BTreeSet;
use std::io::Write;

use thiserror::Error;

const BYTES_PER_PIXEL: usize = 4;

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("screen capture is supported only on Windows")]
    UnsupportedPlatform,

    #[error("failed to enable per-monitor DPI awareness: {message}")]
    DpiAwareness { message: String },

    #[error("display information is invalid: {message}")]
    InvalidDisplay { message: String },

    #[error("failed to capture the screen: {message}")]
    CaptureFailed { message: String },

    #[error("failed to encode the capture as PNG: {source}")]
    Png {
        #[from]
        source: png::EncodingError,
    },
}

/// 가상 화면 안의 모니터 하나.
///
/// `x`와 `y`는 가상 화면 픽셀이다. `dpi_x`와 `dpi_y`는 기록용이며
/// 캡처 좌표를 변환하는 데 쓰지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub dpi_x: u32,
    pub dpi_y: u32,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DisplayLayout {
    pub(crate) origin_x: i32,
    pub(crate) origin_y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) monitors: Vec<MonitorInfo>,
}

/// 가상 화면 전체 캡처.
///
/// `pixels`는 위쪽 행부터 RGBA8이며 행 사이 패딩이 없다.
/// `(0, 0)` 픽셀의 화면 좌표는 `(origin_x, origin_y)`다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCapture {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub monitors: Vec<MonitorInfo>,
}

impl ScreenCapture {
    pub(crate) fn from_layout(
        layout: DisplayLayout,
        pixels: Vec<u8>,
    ) -> Result<Self, CaptureError> {
        let capture = Self {
            origin_x: layout.origin_x,
            origin_y: layout.origin_y,
            width: layout.width,
            height: layout.height,
            pixels,
            monitors: layout.monitors,
        };
        capture.ensure_pixel_len()?;
        Ok(capture)
    }

    /// 화면 좌표를 캡처 버퍼의 픽셀 위치로 바꾼다. 가상 화면 밖이면 `None`이다.
    pub fn screen_to_pixel(&self, x: i32, y: i32) -> Option<(u32, u32)> {
        let pixel_x = x.checked_sub(self.origin_x)?;
        let pixel_y = y.checked_sub(self.origin_y)?;
        if pixel_x < 0 || pixel_y < 0 {
            return None;
        }

        let pixel_x = pixel_x as u32;
        let pixel_y = pixel_y as u32;
        if pixel_x >= self.width || pixel_y >= self.height {
            return None;
        }

        Some((pixel_x, pixel_y))
    }

    /// 캡처 버퍼의 픽셀 위치를 가상 화면 좌표로 바꾼다.
    pub fn pixel_to_screen(&self, pixel_x: u32, pixel_y: u32) -> Option<(i32, i32)> {
        if pixel_x >= self.width || pixel_y >= self.height {
            return None;
        }

        let x = self.origin_x.checked_add(i32::try_from(pixel_x).ok()?)?;
        let y = self.origin_y.checked_add(i32::try_from(pixel_y).ok()?)?;
        Some((x, y))
    }

    pub fn to_png(&self) -> Result<Vec<u8>, CaptureError> {
        let mut encoded = Vec::new();
        self.write_png(&mut encoded)?;
        Ok(encoded)
    }

    pub fn write_png(&self, writer: impl Write) -> Result<(), CaptureError> {
        self.ensure_pixel_len()?;

        let mut encoder = png::Encoder::new(writer, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder.write_header()?;
        png_writer.write_image_data(&self.pixels)?;
        png_writer.finish()?;
        Ok(())
    }

    fn ensure_pixel_len(&self) -> Result<(), CaptureError> {
        let expected = rgba_byte_len(self.width, self.height)?;
        if self.pixels.len() != expected {
            return Err(invalid_display(format!(
                "pixel buffer length is {}, expected {expected} for {}x{}",
                self.pixels.len(),
                self.width,
                self.height
            )));
        }
        Ok(())
    }
}

/// 프로세스 DPI 인식을 Per-Monitor V2로 맞춘다.
///
/// 다른 모드로 이미 고정되어 있으면 오류를 반환한다. 캡처 픽셀과
/// 마우스 입력이 서로 다른 좌표를 쓰지 않게 하기 위해서다.
/// Windows가 아니면 맞출 좌표가 없으므로 성공한다.
pub fn ensure_capture_coordinates() -> Result<(), CaptureError> {
    #[cfg(windows)]
    {
        windows::ensure_per_monitor_v2()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// 연결된 모니터를 모두 포함한 가상 화면을 캡처한다.
pub fn capture_screen() -> Result<ScreenCapture, CaptureError> {
    ensure_capture_coordinates()?;
    capture_virtual_screen()
}

#[cfg(windows)]
fn capture_virtual_screen() -> Result<ScreenCapture, CaptureError> {
    windows::capture_virtual_screen()
}

#[cfg(not(windows))]
fn capture_virtual_screen() -> Result<ScreenCapture, CaptureError> {
    Err(CaptureError::UnsupportedPlatform)
}

pub(crate) fn layout_from_monitors(
    monitors: Vec<MonitorInfo>,
) -> Result<DisplayLayout, CaptureError> {
    if monitors.is_empty() {
        return Err(invalid_display("no monitors were reported"));
    }

    let primary_count = monitors.iter().filter(|monitor| monitor.primary).count();
    if primary_count != 1 {
        return Err(invalid_display(format!(
            "expected one primary monitor, found {primary_count}"
        )));
    }

    let mut names = BTreeSet::new();
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;

    for monitor in &monitors {
        if monitor.name.is_empty() {
            return Err(invalid_display("monitor device name is empty"));
        }
        if !names.insert(monitor.name.clone()) {
            return Err(invalid_display(format!(
                "duplicate monitor device name {}",
                monitor.name
            )));
        }
        if monitor.width == 0 || monitor.height == 0 {
            return Err(invalid_display(format!(
                "monitor {} has invalid size {}x{}",
                monitor.name, monitor.width, monitor.height
            )));
        }
        if monitor.dpi_x == 0 || monitor.dpi_y == 0 {
            return Err(invalid_display(format!(
                "monitor {} has invalid DPI {}x{}",
                monitor.name, monitor.dpi_x, monitor.dpi_y
            )));
        }
        if monitor.primary && (monitor.x != 0 || monitor.y != 0) {
            return Err(invalid_display(format!(
                "primary monitor {} is at ({}, {}), expected (0, 0)",
                monitor.name, monitor.x, monitor.y
            )));
        }

        let right = exclusive_end(monitor.x, monitor.width, &monitor.name)?;
        let bottom = exclusive_end(monitor.y, monitor.height, &monitor.name)?;
        min_x = min_x.min(monitor.x);
        min_y = min_y.min(monitor.y);
        max_x = max_x.max(right);
        max_y = max_y.max(bottom);
    }

    let width = span(min_x, max_x)?;
    let height = span(min_y, max_y)?;
    rgba_byte_len(width, height)?;

    Ok(DisplayLayout {
        origin_x: min_x,
        origin_y: min_y,
        width,
        height,
        monitors,
    })
}

fn exclusive_end(start: i32, size: u32, name: &str) -> Result<i32, CaptureError> {
    let size = i32::try_from(size).map_err(|_| {
        invalid_display(format!(
            "monitor {name} size {size} does not fit a Windows coordinate"
        ))
    })?;
    start.checked_add(size).ok_or_else(|| {
        invalid_display(format!(
            "monitor {name} bounds overflow at {start} with size {size}"
        ))
    })
}

fn span(start: i32, end: i32) -> Result<u32, CaptureError> {
    let delta = end
        .checked_sub(start)
        .ok_or_else(|| invalid_display(format!("virtual screen bounds {start}..{end} overflow")))?;
    if delta <= 0 {
        return Err(invalid_display(format!(
            "virtual screen bounds {start}..{end} are empty"
        )));
    }
    u32::try_from(delta).map_err(|_| invalid_display("virtual screen size does not fit a u32"))
}

pub(crate) fn rgba_byte_len(width: u32, height: u32) -> Result<usize, CaptureError> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
        .ok_or_else(|| invalid_display(format!("capture size {width}x{height} is too large")))
}

pub(crate) fn pixel_offset(origin: i32, screen: i32) -> Result<u32, CaptureError> {
    let Some(delta) = screen.checked_sub(origin) else {
        return Err(outside_virtual_screen(screen));
    };
    if delta < 0 {
        return Err(outside_virtual_screen(screen));
    }
    u32::try_from(delta).map_err(|_| outside_virtual_screen(screen))
}

/// GDI bottom-up BGRA를 가상 화면 버퍼의 top-down RGBA 위치에 복사한다.
pub(crate) fn copy_bottom_up_bgra(
    canvas: &mut [u8],
    canvas_size: (u32, u32),
    dest: (u32, u32),
    bottom_up_bgra: &[u8],
    src_size: (u32, u32),
) -> Result<(), CaptureError> {
    let (canvas_width, canvas_height) = canvas_size;
    let (dest_x, dest_y) = dest;
    let (src_width, src_height) = src_size;
    let canvas_stride = byte_stride(canvas_width)?;
    let src_stride = byte_stride(src_width)?;
    let canvas_bytes = canvas_stride
        .checked_mul(canvas_height as usize)
        .ok_or_else(|| invalid_display("capture size is too large"))?;
    let src_bytes = src_stride
        .checked_mul(src_height as usize)
        .ok_or_else(|| invalid_display("monitor capture size is too large"))?;

    if canvas.len() != canvas_bytes {
        return Err(invalid_display(format!(
            "canvas length is {}, expected {canvas_bytes}",
            canvas.len()
        )));
    }
    if bottom_up_bgra.len() != src_bytes {
        return Err(invalid_display(format!(
            "monitor pixel length is {}, expected {src_bytes}",
            bottom_up_bgra.len()
        )));
    }

    let dest_right = dest_x.checked_add(src_width).ok_or_else(|| {
        monitor_does_not_fit(
            dest_x,
            dest_y,
            src_width,
            src_height,
            canvas_width,
            canvas_height,
        )
    })?;
    let dest_bottom = dest_y.checked_add(src_height).ok_or_else(|| {
        monitor_does_not_fit(
            dest_x,
            dest_y,
            src_width,
            src_height,
            canvas_width,
            canvas_height,
        )
    })?;
    if dest_right > canvas_width || dest_bottom > canvas_height {
        return Err(monitor_does_not_fit(
            dest_x,
            dest_y,
            src_width,
            src_height,
            canvas_width,
            canvas_height,
        ));
    }

    for row in 0..src_height as usize {
        let src_row = src_height as usize - 1 - row;
        let src = &bottom_up_bgra[src_row * src_stride..(src_row + 1) * src_stride];
        let dest_index =
            (dest_y as usize + row) * canvas_stride + dest_x as usize * BYTES_PER_PIXEL;
        let dest_row = &mut canvas[dest_index..dest_index + src_stride];

        for (dest_pixel, src_pixel) in dest_row
            .as_chunks_mut::<BYTES_PER_PIXEL>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<BYTES_PER_PIXEL>().0)
        {
            dest_pixel[0] = src_pixel[2];
            dest_pixel[1] = src_pixel[1];
            dest_pixel[2] = src_pixel[0];
            dest_pixel[3] = 255;
        }
    }

    Ok(())
}

fn byte_stride(width: u32) -> Result<usize, CaptureError> {
    (width as usize)
        .checked_mul(BYTES_PER_PIXEL)
        .ok_or_else(|| invalid_display(format!("image width {width} is too large")))
}

fn invalid_display(message: impl Into<String>) -> CaptureError {
    CaptureError::InvalidDisplay {
        message: message.into(),
    }
}

fn outside_virtual_screen(screen: i32) -> CaptureError {
    invalid_display(format!(
        "screen coordinate {screen} is outside the virtual screen"
    ))
}

fn monitor_does_not_fit(
    dest_x: u32,
    dest_y: u32,
    src_width: u32,
    src_height: u32,
    canvas_width: u32,
    canvas_height: u32,
) -> CaptureError {
    invalid_display(format!(
        "monitor image {src_width}x{src_height} at pixel ({dest_x}, {dest_y}) does not fit {canvas_width}x{canvas_height}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(
        name: &str,
        at: (i32, i32),
        size: (u32, u32),
        dpi: (u32, u32),
        primary: bool,
    ) -> MonitorInfo {
        MonitorInfo {
            name: name.to_string(),
            x: at.0,
            y: at.1,
            width: size.0,
            height: size.1,
            dpi_x: dpi.0,
            dpi_y: dpi.1,
            primary,
        }
    }

    fn sample_layout() -> DisplayLayout {
        layout_from_monitors(vec![
            monitor(r"\\.\DISPLAY1", (0, 0), (1920, 1080), (96, 96), true),
            monitor(r"\\.\DISPLAY2", (-1920, 0), (1920, 1080), (120, 120), false),
            monitor(r"\\.\DISPLAY3", (0, -1080), (1920, 1080), (144, 144), false),
        ])
        .expect("layout")
    }

    #[test]
    fn virtual_screen_includes_monitors_left_of_and_above_the_primary() {
        let layout = sample_layout();

        assert_eq!(layout.origin_x, -1920);
        assert_eq!(layout.origin_y, -1080);
        assert_eq!(layout.width, 3840);
        assert_eq!(layout.height, 2160);
        assert_eq!(layout.monitors.len(), 3);
    }

    #[test]
    fn pixel_and_screen_coordinates_round_trip_through_negative_origins() {
        let layout = sample_layout();
        let byte_len = rgba_byte_len(layout.width, layout.height).expect("size");
        let capture = ScreenCapture::from_layout(layout, vec![0; byte_len]).expect("capture");

        assert_eq!(capture.pixel_to_screen(0, 0), Some((-1920, -1080)));
        assert_eq!(capture.screen_to_pixel(-1920, -1080), Some((0, 0)));
        assert_eq!(capture.screen_to_pixel(0, 0), Some((1920, 1080)));
        assert_eq!(capture.pixel_to_screen(1920, 1080), Some((0, 0)));
        assert_eq!(
            capture.pixel_to_screen(capture.width - 1, capture.height - 1),
            Some((1919, 1079))
        );
        assert_eq!(capture.screen_to_pixel(1920, 1080), None);
        assert_eq!(capture.screen_to_pixel(-1921, 0), None);
        assert_eq!(capture.pixel_to_screen(capture.width, 0), None);

        let (pixel_x, pixel_y) = capture.screen_to_pixel(-1, -1).expect("inside");
        assert_eq!(capture.pixel_to_screen(pixel_x, pixel_y), Some((-1, -1)));
    }

    #[test]
    fn invalid_display_information_is_rejected() {
        let primary = monitor(r"\\.\DISPLAY1", (0, 0), (100, 100), (96, 96), true);

        let error = layout_from_monitors(Vec::new()).expect_err("empty");
        assert!(error.to_string().contains("no monitors"), "{error}");

        let error = layout_from_monitors(vec![
            monitor(r"\\.\DISPLAY1", (0, 0), (100, 100), (96, 96), true),
            monitor(r"\\.\DISPLAY2", (100, 0), (100, 100), (96, 96), true),
        ])
        .expect_err("two primaries");
        assert!(error.to_string().contains("primary"), "{error}");

        let error = layout_from_monitors(vec![monitor(
            r"\\.\DISPLAY2",
            (-100, 0),
            (100, 100),
            (96, 96),
            false,
        )])
        .expect_err("no primary");
        assert!(error.to_string().contains("primary"), "{error}");

        let error = layout_from_monitors(vec![monitor(
            r"\\.\DISPLAY1",
            (10, 0),
            (100, 100),
            (96, 96),
            true,
        )])
        .expect_err("primary origin");
        assert!(error.to_string().contains("(0, 0)"), "{error}");

        let error = layout_from_monitors(vec![
            primary.clone(),
            monitor(r"\\.\DISPLAY1", (100, 0), (50, 50), (96, 96), false),
        ])
        .expect_err("duplicate");
        assert!(error.to_string().contains("duplicate"), "{error}");

        let error = layout_from_monitors(vec![monitor(
            r"\\.\DISPLAY1",
            (0, 0),
            (0, 100),
            (96, 96),
            true,
        )])
        .expect_err("size");
        assert!(error.to_string().contains("invalid size"), "{error}");

        let error = layout_from_monitors(vec![monitor(
            r"\\.\DISPLAY1",
            (0, 0),
            (100, 100),
            (0, 96),
            true,
        )])
        .expect_err("dpi");
        assert!(error.to_string().contains("invalid DPI"), "{error}");

        let error = layout_from_monitors(vec![
            primary,
            monitor(r"\\.\DISPLAY2", (i32::MAX, 0), (1, 10), (96, 96), false),
        ])
        .expect_err("overflow");
        assert!(error.to_string().contains("overflow"), "{error}");
    }

    #[test]
    fn bottom_up_bgra_is_placed_as_top_down_rgba() {
        let mut canvas = vec![0; 4 * 4 * BYTES_PER_PIXEL];
        let bottom_up_bgra = [
            0, 255, 0, 0, // bottom-left: green
            255, 0, 0, 0, // bottom-right: blue
            0, 0, 255, 0, // top-left: red
            255, 255, 255, 0, // top-right: white
        ];

        copy_bottom_up_bgra(&mut canvas, (4, 4), (1, 2), &bottom_up_bgra, (2, 2)).expect("copy");

        assert_eq!(pixel(&canvas, 4, 1, 2), [255, 0, 0, 255]);
        assert_eq!(pixel(&canvas, 4, 2, 2), [255, 255, 255, 255]);
        assert_eq!(pixel(&canvas, 4, 1, 3), [0, 255, 0, 255]);
        assert_eq!(pixel(&canvas, 4, 2, 3), [0, 0, 255, 255]);
        assert_eq!(pixel(&canvas, 4, 0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn monitor_pixels_outside_the_canvas_are_rejected() {
        let mut canvas = vec![0; 2 * 2 * BYTES_PER_PIXEL];
        let source = [0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0];
        let error =
            copy_bottom_up_bgra(&mut canvas, (2, 2), (1, 0), &source, (2, 2)).expect_err("fit");
        assert!(error.to_string().contains("does not fit"), "{error}");
    }

    #[test]
    fn png_preserves_top_down_rgba_pixels() {
        let layout = layout_from_monitors(vec![monitor(
            r"\\.\DISPLAY1",
            (0, 0),
            (2, 2),
            (96, 96),
            true,
        )])
        .expect("layout");
        let pixels = vec![
            255, 0, 0, 255, // (0, 0) red
            0, 255, 0, 255, // (1, 0) green
            0, 0, 255, 255, // (0, 1) blue
            255, 255, 255, 255, // (1, 1) white
        ];
        let mut capture = ScreenCapture::from_layout(layout, pixels.clone()).expect("capture");

        let encoded = capture.to_png().expect("png");
        assert_eq!(&encoded[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        let decoder = png::Decoder::new(std::io::Cursor::new(encoded));
        let mut reader = decoder.read_info().expect("png header");
        assert_eq!(reader.info().width, 2);
        assert_eq!(reader.info().height, 2);
        let byte_len = reader.output_buffer_size().expect("png buffer size");
        let mut decoded = vec![0; byte_len];
        let frame = reader.next_frame(&mut decoded).expect("png frame");
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(decoded, pixels);

        capture.pixels.pop();
        let error = capture.to_png().expect_err("short buffer");
        assert!(error.to_string().contains("pixel buffer length"), "{error}");
    }

    #[test]
    fn capture_on_this_platform_reports_whether_windows_is_available() {
        let prepared = ensure_capture_coordinates();
        let captured = capture_screen();

        #[cfg(windows)]
        {
            prepared.expect("dpi awareness");
            let capture = captured.expect("capture");
            assert!(capture.width > 0 && capture.height > 0);
            assert_eq!(
                capture.pixels.len(),
                rgba_byte_len(capture.width, capture.height).expect("size")
            );
            assert!(capture.monitors.iter().any(|monitor| monitor.primary));
            assert!(capture.screen_to_pixel(0, 0).is_some());
        }

        #[cfg(not(windows))]
        {
            prepared.expect("nothing to prepare");
            let error = captured.expect_err("capture requires windows");
            assert!(
                matches!(error, CaptureError::UnsupportedPlatform),
                "{error}"
            );
        }
    }

    fn pixel(buffer: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let index = (y as usize * width as usize + x as usize) * BYTES_PER_PIXEL;
        buffer[index..index + 4].try_into().expect("pixel")
    }
}
