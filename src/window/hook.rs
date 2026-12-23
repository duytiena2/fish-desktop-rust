//! Dynamic low-level desktop mouse hook (`WH_MOUSE_LL`) & desktop background hit-test helper.
//!
//! Only installed when `click_desktop_to_feed && ghost_mode && !paused` so disabling click-to-feed
//! or pausing removes the system-wide mouse hook completely.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetParent, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    WindowFromPoint, HHOOK, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_LBUTTONDOWN,
};

use super::WM_DESKTOP_CLICK_FEED;

static MOUSE_HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static MOUSE_HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);

pub(super) fn read_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}

/// Returns `true` strictly when `pt` lands on the Windows Desktop background (never on apps/taskbar).
pub(super) unsafe fn is_desktop_background_point(pt: POINT) -> bool {
    let hwnd = WindowFromPoint(pt);
    if hwnd.is_invalid() {
        return false;
    }
    let cls = read_window_class(hwnd);
    if cls == "Progman" || cls == "WorkerW" || cls == "SHELLDLL_DefView" {
        return true;
    }
    if cls == "SysListView32" {
        if let Ok(parent) = GetParent(hwnd) {
            return read_window_class(parent) == "SHELLDLL_DefView";
        }
    }
    false
}

pub(super) unsafe fn set_desktop_click_hook_enabled(controller_hwnd: HWND, enable: bool) {
    let currently_installed = MOUSE_HOOK_HANDLE.load(Ordering::Relaxed) != 0;
    if enable && !currently_installed {
        MOUSE_HOOK_TARGET_HWND.store(controller_hwnd.0 as isize, Ordering::Relaxed);
        if let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) {
            MOUSE_HOOK_HANDLE.store(hook.0 as isize, Ordering::Relaxed);
        }
    } else if !enable && currently_installed {
        uninstall_desktop_click_hook();
    }
}

pub(super) unsafe fn uninstall_desktop_click_hook() {
    MOUSE_HOOK_TARGET_HWND.store(0, Ordering::Relaxed);
    let raw = MOUSE_HOOK_HANDLE.swap(0, Ordering::Relaxed);
    if raw != 0 {
        let _ = UnhookWindowsHookEx(HHOOK(raw as *mut c_void));
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if n_code >= 0 && wparam.0 as u32 == WM_LBUTTONDOWN && lparam.0 != 0 {
        let target_raw = MOUSE_HOOK_TARGET_HWND.load(Ordering::Relaxed);
        if target_raw != 0 {
            let pt = (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt;
            if is_desktop_background_point(pt) {
                let target = HWND(target_raw as *mut c_void);
                let _ = PostMessageW(
                    Some(target),
                    WM_DESKTOP_CLICK_FEED,
                    WPARAM(pt.x as isize as usize),
                    LPARAM(pt.y as isize),
                );
            }
        }
    }
    CallNextHookEx(None, n_code, wparam, lparam)
}
