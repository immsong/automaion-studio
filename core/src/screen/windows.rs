use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{FALSE, GetLastError, RECT, S_OK, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateDCW, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDIBits, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITORINFOEXW,
    SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
    GetThreadDpiAwarenessContext, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MONITORINFOF_PRIMARY, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use super::{
    CaptureError, DisplayLayout, MonitorInfo, ScreenCapture, copy_bottom_up_bgra,
    layout_from_monitors, pixel_offset, rgba_byte_len,
};

const BYTES_PER_PIXEL: usize = 4;

pub(super) fn ensure_per_monitor_v2() -> Result<(), CaptureError> {
    static STATE: OnceLock<Result<(), String>> = OnceLock::new();
    STATE
        .get_or_init(try_set_per_monitor_v2)
        .clone()
        .map_err(|message| CaptureError::DpiAwareness { message })
}

pub(super) fn capture_virtual_screen() -> Result<ScreenCapture, CaptureError> {
    let monitors = enumerate_monitors()?;
    let layout = layout_from_monitors(monitors)?;
    confirm_system_metrics(&layout)?;

    let byte_len = rgba_byte_len(layout.width, layout.height)?;
    let mut pixels = vec![0; byte_len];
    for pixel in pixels.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
        pixel[3] = 255;
    }

    for monitor in &layout.monitors {
        let bgra = capture_monitor_bgra(monitor)?;
        let dest_x = pixel_offset(layout.origin_x, monitor.x)?;
        let dest_y = pixel_offset(layout.origin_y, monitor.y)?;
        copy_bottom_up_bgra(
            &mut pixels,
            (layout.width, layout.height),
            (dest_x, dest_y),
            &bgra,
            (monitor.width, monitor.height),
        )?;
    }

    ScreenCapture::from_layout(layout, pixels)
}

fn try_set_per_monitor_v2() -> Result<(), String> {
    // SAFETY: Per-Monitor V2는 실포인터가 아니다. 이 호출은 프로세스당 한 번만 한다.
    let applied =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if applied == FALSE {
        let code = unsafe { GetLastError() };
        if !is_per_monitor_v2() {
            return Err(format!(
                "SetProcessDpiAwarenessContext failed: Win32 error {code}"
            ));
        }
        return Ok(());
    }

    if !is_per_monitor_v2() {
        return Err(
            "process DPI awareness is not Per-Monitor V2, so capture pixels would not match input coordinates"
                .to_string(),
        );
    }

    Ok(())
}

fn is_per_monitor_v2() -> bool {
    // SAFETY: 반환된 컨텍스트는 비교만 하고 역참조하지 않는다.
    unsafe {
        let current = GetThreadDpiAwarenessContext();
        AreDpiAwarenessContextsEqual(current, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != FALSE
    }
}

fn confirm_system_metrics(layout: &DisplayLayout) -> Result<(), CaptureError> {
    let metric_x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let metric_y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let metric_w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let metric_h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };

    let same_origin = metric_x == layout.origin_x && metric_y == layout.origin_y;
    let same_size = metric_w > 0
        && metric_h > 0
        && metric_w as u32 == layout.width
        && metric_h as u32 == layout.height;
    if same_origin && same_size {
        return Ok(());
    }

    Err(CaptureError::InvalidDisplay {
        message: format!(
            "virtual screen from monitors is ({}, {}, {}x{}) but GetSystemMetrics reported ({metric_x}, {metric_y}, {metric_w}x{metric_h})",
            layout.origin_x, layout.origin_y, layout.width, layout.height
        ),
    })
}

struct EnumState {
    monitors: Vec<MonitorInfo>,
    error: Option<CaptureError>,
}

fn enumerate_monitors() -> Result<Vec<MonitorInfo>, CaptureError> {
    let mut state = EnumState {
        monitors: Vec::new(),
        error: None,
    };

    // SAFETY: 콜백은 EnumDisplayMonitors가 반환되기 전에만 호출되고, state는 그 동안 이동하지 않는다.
    let enumerated = unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(enum_monitor),
            &mut state as *mut EnumState as isize,
        )
    };

    if let Some(error) = state.error {
        return Err(error);
    }
    if enumerated == FALSE {
        return Err(capture_failed("EnumDisplayMonitors"));
    }
    if state.monitors.is_empty() {
        return Err(CaptureError::InvalidDisplay {
            message: "no monitors were reported".to_string(),
        });
    }

    Ok(state.monitors)
}

unsafe extern "system" fn enum_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: isize,
) -> i32 {
    if data == 0 {
        return FALSE;
    }

    // SAFETY: data는 enumerate_monitors의 state 포인터다.
    let state = unsafe { &mut *(data as *mut EnumState) };
    if state.error.is_some() {
        return FALSE;
    }

    match read_monitor(monitor) {
        Ok(info) => state.monitors.push(info),
        Err(error) => {
            state.error = Some(error);
            return FALSE;
        }
    }

    TRUE
}

fn read_monitor(monitor: HMONITOR) -> Result<MonitorInfo, CaptureError> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

    // SAFETY: cbSize가 MONITORINFOEXW 크기이므로 장치 이름까지 채워진다.
    let ok = unsafe {
        GetMonitorInfoW(
            monitor,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        )
    };
    if ok == FALSE {
        return Err(capture_failed("GetMonitorInfoW"));
    }

    let bounds = info.monitorInfo.rcMonitor;
    let width =
        bounds
            .right
            .checked_sub(bounds.left)
            .ok_or_else(|| CaptureError::InvalidDisplay {
                message: format!(
                    "monitor rect right {} is left of {}",
                    bounds.right, bounds.left
                ),
            })?;
    let height =
        bounds
            .bottom
            .checked_sub(bounds.top)
            .ok_or_else(|| CaptureError::InvalidDisplay {
                message: format!(
                    "monitor rect bottom {} is above {}",
                    bounds.bottom, bounds.top
                ),
            })?;
    if width <= 0 || height <= 0 {
        return Err(CaptureError::InvalidDisplay {
            message: format!(
                "monitor rect ({}, {}, {}, {}) is empty",
                bounds.left, bounds.top, bounds.right, bounds.bottom
            ),
        });
    }

    let name = wide_to_string(&info.szDevice);
    if name.is_empty() {
        return Err(CaptureError::InvalidDisplay {
            message: "monitor device name is empty".to_string(),
        });
    }

    let mut dpi_x = 0;
    let mut dpi_y = 0;
    // SAFETY: dpi_x, dpi_y는 유효한 u32 출력 포인터다.
    let result = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    if result != S_OK {
        return Err(CaptureError::CaptureFailed {
            message: format!(
                "GetDpiForMonitor failed for {name}: HRESULT {:#010x}",
                result as u32
            ),
        });
    }

    Ok(MonitorInfo {
        name,
        x: bounds.left,
        y: bounds.top,
        width: width as u32,
        height: height as u32,
        dpi_x,
        dpi_y,
        primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
    })
}

fn capture_monitor_bgra(monitor: &MonitorInfo) -> Result<Vec<u8>, CaptureError> {
    let device_name = wide_cstring(&monitor.name);
    let driver = windows_sys::w!("DISPLAY");

    // SAFETY: 두 문자열은 NUL로 끝나고, DC는 OwnedDc가 DeleteDC로 닫는다.
    let screen = unsafe {
        CreateDCW(
            driver,
            device_name.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if screen.is_null() {
        return Err(capture_failed(&format!("CreateDCW {}", monitor.name)));
    }
    let _screen = OwnedDc(screen);

    let memory = unsafe { CreateCompatibleDC(screen) };
    if memory.is_null() {
        return Err(capture_failed(&format!(
            "CreateCompatibleDC {}",
            monitor.name
        )));
    }
    let _memory = OwnedDc(memory);

    let width = i32::try_from(monitor.width).map_err(|_| CaptureError::InvalidDisplay {
        message: format!(
            "monitor {} width {} does not fit a GDI bitmap",
            monitor.name, monitor.width
        ),
    })?;
    let height = i32::try_from(monitor.height).map_err(|_| CaptureError::InvalidDisplay {
        message: format!(
            "monitor {} height {} does not fit a GDI bitmap",
            monitor.name, monitor.height
        ),
    })?;

    let bitmap = unsafe { CreateCompatibleBitmap(screen, width, height) };
    if bitmap.is_null() {
        return Err(capture_failed(&format!(
            "CreateCompatibleBitmap {}",
            monitor.name
        )));
    }
    let _bitmap = OwnedBitmap(bitmap);

    let previous = unsafe { SelectObject(memory, bitmap) };
    if is_invalid_gdi_object(previous) {
        return Err(capture_failed(&format!("SelectObject {}", monitor.name)));
    }
    let selected = SelectedObject {
        dc: memory,
        previous,
    };

    let copied = unsafe {
        BitBlt(
            memory,
            0,
            0,
            width,
            height,
            screen,
            0,
            0,
            SRCCOPY | CAPTUREBLT,
        )
    };
    if copied == FALSE {
        return Err(capture_failed(&format!("BitBlt {}", monitor.name)));
    }
    drop(selected);

    let byte_len = rgba_byte_len(monitor.width, monitor.height)?;
    let size_image = u32::try_from(byte_len).map_err(|_| CaptureError::InvalidDisplay {
        message: format!(
            "monitor {} capture is too large ({} bytes)",
            monitor.name, byte_len
        ),
    })?;
    let mut bgra = vec![0; byte_len];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: size_image,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };

    // SAFETY: 비트맵은 선택 해제된 상태다. bgra는 biSizeImage 바이트다.
    let lines = unsafe {
        GetDIBits(
            screen,
            bitmap,
            0,
            monitor.height,
            bgra.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    if lines != height {
        return Err(capture_failed(&format!(
            "GetDIBits {} copied {lines} of {height} rows",
            monitor.name
        )));
    }

    Ok(bgra)
}

fn capture_failed(context: &str) -> CaptureError {
    let code = unsafe { GetLastError() };
    CaptureError::CaptureFailed {
        message: format!("{context}: Win32 error {code}"),
    }
}

fn wide_to_string(wide: &[u16]) -> String {
    let end = wide
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

fn wide_cstring(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_invalid_gdi_object(object: HGDIOBJ) -> bool {
    object.is_null() || object == (-1isize as HGDIOBJ)
}

struct OwnedDc(HDC);

impl Drop for OwnedDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
}

struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

/// 메모리 DC에 선택했던 이전 객체를 되돌린다. 스톡 객체는 삭제하지 않는다.
struct SelectedObject {
    dc: HDC,
    previous: HGDIOBJ,
}

impl Drop for SelectedObject {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
        }
    }
}
