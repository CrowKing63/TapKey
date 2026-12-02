
use std::sync::{atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicU8, Ordering}, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const EXTRA_MARKER: u32 = 0x54415050;

pub const WM_TAPKEY_OPEN: u32 = WM_APP + 1;
pub const WM_TAPKEY_OUTSIDE: u32 = WM_APP + 2;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[derive(Clone, Copy)]
struct LastTap { t: u64, x: i32, y: i32 }

static DETECTION_ON: AtomicBool = AtomicBool::new(true);
static LAST: Mutex<Option<LastTap>> = Mutex::new(None);
static PENDING_UPS: AtomicU8 = AtomicU8::new(0);
static OUTSIDE_PENDING: AtomicBool = AtomicBool::new(false);
static HOLD_DOWN_AT: AtomicU64 = AtomicU64::new(0);
static MSG_HWND: AtomicIsize = AtomicIsize::new(0);
static GUARD_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn msg_hwnd() -> HWND {
    HWND(MSG_HWND.load(Ordering::SeqCst) as *mut core::ffi::c_void)
}

pub fn install(msg_hwnd: HWND) -> Result<()> {
    MSG_HWND.store(msg_hwnd.0 as isize, Ordering::SeqCst);
    let h = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), None, 0) }?;
    println!("hook: WH_MOUSE_LL installed (pass-through double-tap, window {}ms)", crate::config::double_tap_window_ms());
    let _ = h;
    Ok(())
}

pub fn detection_set(enabled: bool) {
    DETECTION_ON.store(enabled, Ordering::Release);
    if !enabled {
        *LAST.lock().unwrap() = None;
    }
}

pub fn guard_set(h: HWND) {
    GUARD_HWND.store(h.0 as isize, Ordering::SeqCst);
}

pub fn guard_clear() {
    GUARD_HWND.store(0, Ordering::SeqCst);
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == 0 {
        let s = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        if wparam.0 == WM_LBUTTONUP as usize && s.dwExtraInfo != EXTRA_MARKER as usize {
            if on_tap_up(s.pt.x, s.pt.y) == TapVerdict::Swallow {
                return LRESULT(1);
            }
            if OUTSIDE_PENDING.swap(false, Ordering::SeqCst) {
                return LRESULT(1);
            }
        }
        if wparam.0 == WM_LBUTTONDOWN as usize && s.dwExtraInfo != EXTRA_MARKER as usize {
            if crate::settings::point_in_settings(s.pt.x, s.pt.y) {
                *LAST.lock().unwrap() = None;
            } else if crate::overlay::cursor_move_armed() || crate::overlay::drag_armed() {
                let h = msg_hwnd();
                if !h.is_invalid() {
                    unsafe {
                        let _ = PostMessageW(
                            None,
                            WM_TAPKEY_OUTSIDE,
                            WPARAM(s.pt.x as usize),
                            LPARAM(s.pt.y as isize),
                        );
                    }
                }
                OUTSIDE_PENDING.store(true, Ordering::SeqCst);
                return LRESULT(1);
            } else {
                let g = GUARD_HWND.load(Ordering::SeqCst);
                if g != 0 && !point_in(g as *mut core::ffi::c_void, s.pt.x, s.pt.y) {
                    let h = msg_hwnd();
                    if !h.is_invalid() {
                        unsafe {
                            let _ = PostMessageW(
                                None,
                                WM_TAPKEY_OUTSIDE,
                                WPARAM(s.pt.x as usize),
                                LPARAM(s.pt.y as isize),
                            );
                        }
                    }
                } else if DETECTION_ON.load(Ordering::Acquire)
                    && crate::config::detection_enabled()
                    && on_tap_down(s.pt.x, s.pt.y) == TapVerdict::Swallow
                {
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn point_in(hwnd_raw: *mut core::ffi::c_void, x: i32, y: i32) -> bool {
    let h = HWND(hwnd_raw);
    if h.is_invalid() {
        return false;
    }
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).is_ok() && x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }
}

#[derive(PartialEq)]
enum TapVerdict { Pass, Swallow }

fn on_tap_down(x: i32, y: i32) -> TapVerdict {
    let now = now_ms();
    let mut last = LAST.lock().unwrap();
    if let Some(l) = *last {
        if now - l.t <= crate::config::double_tap_window_ms() && within(x, y, l.x, l.y) {
            println!("double-tap @ ({},{}) gap={}ms — opening overlay (t2 swallowed, t1 passed)", l.x, l.y, now - l.t);
            let h = msg_hwnd();
            if !h.is_invalid() {
                unsafe { let _ = PostMessageW(None, WM_TAPKEY_OPEN, WPARAM(l.x as usize), LPARAM(l.y as isize)); }
            }
            PENDING_UPS.store(1, Ordering::SeqCst);
            HOLD_DOWN_AT.store(now, Ordering::SeqCst);
            *last = None;
            return TapVerdict::Swallow;
        }
    }
    *last = Some(LastTap { t: now, x, y });
    TapVerdict::Pass
}

fn on_tap_up(x: i32, y: i32) -> TapVerdict {
    let now = now_ms();
    if PENDING_UPS.load(Ordering::SeqCst) > 0
        && now.saturating_sub(HOLD_DOWN_AT.load(Ordering::SeqCst)) <= crate::config::double_tap_window_ms()
    {
        PENDING_UPS.fetch_sub(1, Ordering::SeqCst);
        println!("lup: swallowed t2 up @ ({x},{y})");
        return TapVerdict::Swallow;
    }
    TapVerdict::Pass
}

fn within(x: i32, y: i32, cx: i32, cy: i32) -> bool {
    let r = crate::config::tap_radius_px() as i64;
    let dx = (x - cx) as i64;
    let dy = (y - cy) as i64;
    dx * dx + dy * dy <= r * r
}