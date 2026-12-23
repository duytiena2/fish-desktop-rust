//! Real per-monitor desktop occlusion & fullscreen/lock-screen detector for automatic CPU/DWM throttling.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, GWL_EXSTYLE,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use super::hook::read_window_class;

struct OcclusionQuery<'a> {
    surface_hwnds: &'a [HWND],
    works: &'a [RECT],
    occluded: Vec<bool>,
}

/// Returns a per-surface occlusion vector (`true` = that monitor's desktop work area is >= 94%
/// covered by an opaque maximized/fullscreen window, or the session is locked/fullscreen/presenting).
pub(super) fn detect_surface_occlusion(surface_hwnds: &[HWND], works: &[RECT]) -> Vec<bool> {
    if works.is_empty() {
        return Vec::new();
    }

    // Fast path: Lock screen, screensaver, D3D fullscreen game, or presentation mode
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_NOT_PRESENT
                || state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE
            {
                return vec![true; works.len()];
            }
        }
    }

    let mut query = OcclusionQuery {
        surface_hwnds,
        works,
        occluded: vec![false; works.len()],
    };

    unsafe {
        let _ = EnumWindows(
            Some(occlusion_enum_proc),
            LPARAM(&mut query as *mut OcclusionQuery as isize),
        );
    }

    query.occluded
}

fn rect_overlap_ratio(win: RECT, work: RECT) -> f32 {
    let work_w = (work.right - work.left).max(1) as i64;
    let work_h = (work.bottom - work.top).max(1) as i64;
    let work_area = work_w * work_h;

    let ix0 = win.left.max(work.left);
    let iy0 = win.top.max(work.top);
    let ix1 = win.right.min(work.right);
    let iy1 = win.bottom.min(work.bottom);
    if ix1 <= ix0 || iy1 <= iy0 {
        return 0.0;
    }
    let inter = (ix1 - ix0) as i64 * (iy1 - iy0) as i64;
    (inter as f32) / (work_area as f32)
}

unsafe extern "system" fn occlusion_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let query = &mut *(lparam.0 as *mut OcclusionQuery);

    if query.occluded.iter().all(|&o| o) {
        return BOOL(0);
    }

    if query.surface_hwnds.contains(&hwnd) {
        return BOOL(1);
    }

    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }

    // Skip cloaked UWP/WinUI windows hidden on other virtual desktops or suspended
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }

    // Skip transparent click-through overlays and helper tool windows
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TRANSPARENT.0) != 0 || (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }
    if (ex_style & WS_EX_LAYERED.0) != 0 {
        // Layered non-opaque windows might still reveal desktop fish underneath; skip them safely
        return BOOL(1);
    }

    let cls = read_window_class(hwnd);
    if matches!(
        cls.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "ApplicationFrameWindow"
            | "AsciiAquariumSurface"
            | "AsciiAquariumController"
    ) {
        // Note: ApplicationFrameWindow hosts maximized UWP apps too, so only skip pure desktop/shell classes
        if cls != "ApplicationFrameWindow" {
            return BOOL(1);
        }
    }

    let mut rect = RECT::default();
    let got_rect = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    )
    .is_ok()
        || GetWindowRect(hwnd, &mut rect).is_ok();

    if !got_rect || rect.right <= rect.left || rect.bottom <= rect.top {
        return BOOL(1);
    }

    for (idx, &work) in query.works.iter().enumerate() {
        if !query.occluded[idx] && rect_overlap_ratio(rect, work) >= 0.94 {
            query.occluded[idx] = true;
        }
    }

    BOOL(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_overlap_ratio_handles_full_partial_and_disjoint() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert!((rect_overlap_ratio(work, work) - 1.0).abs() < 0.001);

        let half = RECT {
            left: 0,
            top: 0,
            right: 960,
            bottom: 1040,
        };
        assert!((rect_overlap_ratio(half, work) - 0.5).abs() < 0.001);

        let other_monitor = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };
        assert_eq!(rect_overlap_ratio(other_monitor, work), 0.0);
    }
}
