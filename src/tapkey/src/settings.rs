
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};

use windows::core::{Result, w};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::{
    blit, fill_rounded, stroke_rounded, BTN_PRESSED, BTN_RADIUS, ICON_DARK, ICON_WHITE, PANEL_RADIUS,
};

const SETTINGS_PANEL_BG: u32 = 0xFF1A1033;
const SETTINGS_BTN_FILL: u32 = 0xFF453670;

pub const SETTINGS_SIZE: (i32, i32) = (360, 520);
const FLASH_TIMER_ID: usize = 20;
const FLASH_MS: u32 = 250;
const VALUE_LAVENDER: u32 = 0xFFC4B5FD;

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
static FLASH: AtomicU8 = AtomicU8::new(255);
static STATUS: AtomicU8 = AtomicU8::new(0);

fn btn_rects() -> [(f64, f64, f64, f64); 13] {
    [
        (234.0, 58.0, 52.0, 44.0),
        (294.0, 58.0, 52.0, 44.0),
        (234.0, 126.0, 52.0, 44.0),
        (294.0, 126.0, 52.0, 44.0),
        (234.0, 194.0, 52.0, 44.0),
        (294.0, 194.0, 52.0, 44.0),
        (234.0, 262.0, 52.0, 44.0),
        (294.0, 262.0, 52.0, 44.0),
        (234.0, 330.0, 52.0, 44.0),
        (294.0, 330.0, 52.0, 44.0),
        (16.0, 392.0, 328.0, 48.0),
        (16.0, 456.0, 158.0, 48.0),
        (186.0, 456.0, 158.0, 48.0),
    ]
}

const ROW_Y: [f64; 5] = [52.0, 120.0, 188.0, 256.0, 324.0];
const ROW_LABELS: [&str; 5] = ["Double-tap", "Tap radius", "Idle close", "Move hold", "Scroll"];
const STEP_LABELS: [&str; 10] = ["-10", "+10", "-1", "+1", "-500", "+500", "-25", "+25", "-1", "+1"];

fn hit_test(p: POINT) -> Option<usize> {
    for (i, (x, y, w, h)) in btn_rects().iter().enumerate() {
        if (p.x as f64) >= *x && (p.x as f64) < x + w && (p.y as f64) >= *y && (p.y as f64) < y + h {
            return Some(i);
        }
    }
    None
}

fn settings_hwnd() -> HWND {
    HWND(SETTINGS_HWND.load(Ordering::SeqCst) as *mut core::ffi::c_void)
}

pub fn point_in_settings(x: i32, y: i32) -> bool {
    let h = settings_hwnd();
    if h.is_invalid() {
        return false;
    }
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).is_ok() && x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }
}


fn repaint(hwnd: HWND) -> Result<()> {
    let (w, h) = SETTINGS_SIZE;
    let mut buf = vec![0u32; (w * h) as usize];
    fill_rounded(&mut buf, w, h, (0.0, 0.0, w as f64, h as f64), PANEL_RADIUS, SETTINGS_PANEL_BG);

    let paused = !crate::config::detection_enabled();
    let flash = FLASH.load(Ordering::SeqCst);
    let rects = btn_rects();
    for (i, rect) in rects.iter().enumerate() {
        let is_p = flash as usize == i;
        let state_fill = i == 10 && paused;
        let fill = if is_p || state_fill { BTN_PRESSED } else { SETTINGS_BTN_FILL };
        fill_rounded(&mut buf, w, h, *rect, BTN_RADIUS, fill);
        if !is_p && !state_fill {
            stroke_rounded(&mut buf, w, h, *rect, BTN_RADIUS, 1.2, 0x40C4B5FD);
        }
    }

    let mut labels: Vec<(f64, f64, f64, f64, String)> = Vec::new();
    let mut colors: Vec<u32> = Vec::new();
    let mut push = |rect: (f64, f64, f64, f64), text: String, col: u32| {
        labels.push((rect.0, rect.1, rect.2, rect.3, text));
        colors.push(col);
    };

    push((16.0, 12.0, 200.0, 26.0), "TapKey Settings".into(), ICON_WHITE);
    if STATUS.load(Ordering::SeqCst) == 2 {
        push((220.0, 12.0, 124.0, 26.0), "Save failed".into(), VALUE_LAVENDER);
    }

    let values = [
        format!("{} ms", crate::config::double_tap_window_ms()),
        format!("{} px", crate::config::tap_radius_px()),
        format!("{} ms", crate::config::overlay_idle_ms()),
        format!("{} ms", crate::config::move_hold_ms()),
        format!(
            "{} {}",
            crate::config::scroll_notches(),
            if crate::config::scroll_notches() == 1 { "notch" } else { "notches" }
        ),
    ];
    for r in 0..5 {
        let y = ROW_Y[r];
        push((16.0, y, 120.0, 56.0), ROW_LABELS[r].into(), ICON_WHITE);
        push((136.0, y, 94.0, 56.0), values[r].clone(), VALUE_LAVENDER);
        for s in 0..2 {
            let i = r * 2 + s;
            let col = if flash as usize == i { ICON_DARK } else { ICON_WHITE };
            push(rects[i], STEP_LABELS[i].into(), col);
        }
    }
    let pause_label = if paused { "Resume detection" } else { "Pause detection" };
    let pause_col = if flash == 10 || paused { ICON_DARK } else { ICON_WHITE };
    push(rects[10], pause_label.into(), pause_col);
    for (i, text) in [(11usize, "Close"), (12, "Quit")] {
        let col = if flash as usize == i { ICON_DARK } else { ICON_WHITE };
        push(rects[i], text.into(), col);
    }

    let refs: Vec<(f64, f64, f64, f64, &str)> = labels
        .iter()
        .map(|(x, y, w, h, s)| (*x, *y, *w, *h, s.as_str()))
        .collect();
    unsafe { blit(hwnd, w, h, buf, &refs, &colors, 19, true) }
}


fn persist() {
    if crate::config::save() {
        STATUS.store(0, Ordering::SeqCst);
    } else {
        STATUS.store(2, Ordering::SeqCst);
    }
}

fn execute(hwnd: HWND, i: usize) {
    use crate::config as cfg;
    match i {
        0 => { cfg::set_double_tap_window_ms(cfg::double_tap_window_ms() as i32 - 10); persist(); }
        1 => { cfg::set_double_tap_window_ms(cfg::double_tap_window_ms() as i32 + 10); persist(); }
        2 => { cfg::set_tap_radius_px(cfg::tap_radius_px() - 1); persist(); }
        3 => { cfg::set_tap_radius_px(cfg::tap_radius_px() + 1); persist(); }
        4 => { cfg::set_overlay_idle_ms(cfg::overlay_idle_ms() as i32 - 500); persist(); }
        5 => { cfg::set_overlay_idle_ms(cfg::overlay_idle_ms() as i32 + 500); persist(); }
        6 => { cfg::set_move_hold_ms(cfg::move_hold_ms() as i32 - 25); persist(); }
        7 => { cfg::set_move_hold_ms(cfg::move_hold_ms() as i32 + 25); persist(); }
        8 => { cfg::set_scroll_notches(cfg::scroll_notches() - 1); persist(); }
        9 => { cfg::set_scroll_notches(cfg::scroll_notches() + 1); persist(); }
        10 => {
            let next = !cfg::detection_enabled();
            cfg::set_detection_enabled(next);
            crate::tray::update_icon();
            persist();
        }
        11 => close_settings(hwnd),
        12 => {
            if crate::overlay::is_visible() {
                crate::overlay::dismiss_all("settings quit");
            }
            unsafe {
                let _ = KillTimer(Some(hwnd), FLASH_TIMER_ID);
                let _ = DestroyWindow(hwnd);
            }
            SETTINGS_HWND.store(0, Ordering::SeqCst);
            println!("settings: quit requested");
            unsafe { PostQuitMessage(0) };
        }
        _ => {}
    }
}

fn close_settings(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(Some(hwnd), FLASH_TIMER_ID);
        let _ = DestroyWindow(hwnd);
    }
    SETTINGS_HWND.store(0, Ordering::SeqCst);
    FLASH.store(255, Ordering::SeqCst);
    STATUS.store(0, Ordering::SeqCst);
    println!("settings: closed");
}

pub fn open() {
    let existing = settings_hwnd();
    if !existing.is_invalid() {
        unsafe {
            let _ = SetWindowPos(existing, Some(HWND_TOPMOST), 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        return;
    }
    if crate::overlay::is_visible() {
        crate::overlay::dismiss_all("settings open");
    }
    FLASH.store(255, Ordering::SeqCst);
    STATUS.store(0, Ordering::SeqCst);

    let (w, h) = SETTINGS_SIZE;
    let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let x = (sw - w) / 2;
    let y = (sh - h) / 2;
    match create(x, y) {
        Ok(hwnd) => {
            if repaint(hwnd).is_err() {
                println!("settings: first blit failed — closing");
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
            SETTINGS_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            unsafe { let _ = ShowWindow(hwnd, SW_SHOW); }
            unsafe {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            println!("settings: open @ ({x},{y})");
        }
        Err(e) => {
            println!("settings: create failed: {e:?}");
        }
    }
}

fn create(x: i32, y: i32) -> Result<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None)?.into();
        let mut wc = WNDCLASSEXW::default();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpszClassName = w!("TapKeySettings");
        wc.style = CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = Some(settings_wnd_proc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let _ = RegisterClassExW(&mut wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("TapKeySettings"),
            w!("TapKey Settings"),
            WS_POPUP,
            x,
            y,
            SETTINGS_SIZE.0,
            SETTINGS_SIZE.1,
            None,
            None,
            Some(hinst),
            None,
        )
    }
}

unsafe extern "system" fn settings_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let lp = lparam.0;
            let p = POINT {
                x: (lp & 0xFFFF) as i16 as i32,
                y: ((lp >> 16) & 0xFFFF) as i16 as i32,
            };
            let hit = hit_test(p);
            println!("settings: down @ ({},{}) -> btn={:?}", p.x, p.y, hit);
            if let Some(i) = hit {
                FLASH.store(i as u8, Ordering::SeqCst);
                let _ = KillTimer(Some(hwnd), FLASH_TIMER_ID);
                let _ = SetTimer(Some(hwnd), FLASH_TIMER_ID, FLASH_MS, None);
                let _ = repaint(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = KillTimer(Some(hwnd), FLASH_TIMER_ID);
            let i = FLASH.swap(255, Ordering::SeqCst);
            if i != 255 {
                execute(hwnd, i as usize);
                if !settings_hwnd().is_invalid() {
                    let _ = repaint(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == FLASH_TIMER_ID => {
            if FLASH.load(Ordering::SeqCst) != 255 {
                FLASH.store(255, Ordering::SeqCst);
                let _ = repaint(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            close_settings(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
