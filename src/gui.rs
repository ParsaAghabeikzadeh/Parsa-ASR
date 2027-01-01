//! Native Windows GUI: small window + tray icon, no console.
//! Button or Ctrl+Alt+D toggles recording; recognized text is shown
//! (Persian rendered by Windows itself) and pasted at the cursor of
//! the window that had focus before dictation.

use crate::{paste, record, Engine, Lang};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontW, COLOR_WINDOW, HFONT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, RegisterHotKey, MOD_ALT, MOD_CONTROL};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_READY: u32 = WM_APP + 2;
const WM_RESULT: u32 = WM_APP + 3;
const TIMER_FG: usize = 7;
const ID_BUTTON: i32 = 101;
const ID_STATUS: i32 = 102;
const ID_TEXT: i32 = 103;
const ID_MENU_SHOW: usize = 201;
const ID_MENU_EXIT: usize = 202;

struct SendRec(record::Recording);
unsafe impl Send for SendRec {}

struct State {
    engine: Option<Arc<Engine>>,
    stop: Arc<AtomicBool>,
    recording: Option<SendRec>,
    busy: bool,
    prev_fg: isize,
    result: String,
    status: String,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State {
            engine: None,
            stop: Arc::new(AtomicBool::new(false)),
            recording: None,
            busy: false,
            prev_fg: 0,
            result: String::new(),
            status: "در حال آماده‌سازی مدل‌ها…".into(),
        })
    })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn set_text(hwnd: HWND, id: i32, text: &str) {
    if let Ok(ctrl) = GetDlgItem(hwnd, id) {
        let _ = SetWindowTextW(ctrl, PCWSTR(wide(text).as_ptr()));
    }
}

unsafe fn refresh(hwnd: HWND) {
    let (status, result, recording, busy, ready) = {
        let s = state().lock().unwrap();
        (
            s.status.clone(),
            s.result.clone(),
            s.recording.is_some(),
            s.busy,
            s.engine.is_some(),
        )
    };
    set_text(hwnd, ID_STATUS, &status);
    set_text(hwnd, ID_TEXT, &result);
    let label = if recording {
        "پایان ضبط"
    } else if !ready {
        "در حال آماده‌سازی…"
    } else {
        "شروع ضبط  •  Ctrl+Alt+D"
    };
    set_text(hwnd, ID_BUTTON, label);
    if let Ok(btn) = GetDlgItem(hwnd, ID_BUTTON) {
        let _ = EnableWindow(btn, ready && (!busy || recording));
    }
}

unsafe fn toggle(hwnd: HWND) {
    let fg = GetForegroundWindow();
    if fg != hwnd && !fg.0.is_null() {
        state().lock().unwrap().prev_fg = fg.0 as isize;
    }
    let is_recording = state().lock().unwrap().recording.is_some();
    if is_recording {
        // Stop: worker finishes the session and pastes the tail.
        let rec = state().lock().unwrap().recording.take();
        drop(rec);
        state().lock().unwrap().stop.store(true, Ordering::Relaxed);
        state().lock().unwrap().status = "در حال تبدیل…".into();
        refresh(hwnd);
        return;
    }
    let engine = state().lock().unwrap().engine.clone();
    let Some(engine) = engine else { return };
    if state().lock().unwrap().busy { return; }
    match record::start_streaming() {
        Ok((rec, rx)) => {
            let stop = Arc::new(AtomicBool::new(false));
            {
                let mut s = state().lock().unwrap();
                s.recording = Some(SendRec(rec));
                s.stop = Arc::clone(&stop);
                s.busy = true;
                s.result = String::new();
                s.status = "● در حال ضبط — حرف بزن".into();
            }
            set_text(hwnd, ID_TEXT, "");
            refresh(hwnd);
            // Hide ourselves so typing lands in the previously focused app.
            let prev = state().lock().unwrap().prev_fg;
            let _ = ShowWindow(hwnd, SW_HIDE);
            if prev != 0 {
                let _ = SetForegroundWindow(HWND(prev as *mut _));
            }
            let hwnd_isize = hwnd.0 as isize;
            std::thread::spawn(move || {
                let mut first = true;
                let out = engine.stream(
                    rx,
                    &stop,
                    |seg| {
                        // Type each final segment at the cursor immediately.
                        let prev = state().lock().unwrap().prev_fg;
                        {
                            let mut s = state().lock().unwrap();
                            if !s.result.is_empty() { s.result.push(' '); }
                            s.result.push_str(seg);
                        }
                        unsafe {
                            let prev_hwnd = HWND(prev as *mut _);
                            if !prev_hwnd.0.is_null() && GetForegroundWindow() != prev_hwnd {
                                let _ = SetForegroundWindow(prev_hwnd);
                                std::thread::sleep(std::time::Duration::from_millis(40));
                            }
                        }
                        let text = if first { seg.to_string() } else { format!(" {seg}") };
                        first = false;
                        let _ = paste::paste_at_cursor(&text);
                        unsafe {
                            let _ = PostMessageW(HWND(hwnd_isize as *mut _), WM_RESULT, WPARAM(0), LPARAM(0));
                        }
                    },
                    |partial| {
                        state().lock().unwrap().status = format!("● {partial}");
                        unsafe {
                            let _ = PostMessageW(HWND(hwnd_isize as *mut _), WM_RESULT, WPARAM(0), LPARAM(0));
                        }
                    },
                );
                {
                    let mut s = state().lock().unwrap();
                    s.busy = false;
                    match out {
                        Ok((full, code)) => {
                            if !full.is_empty() { s.result = full; }
                            let name = if code == "en" { "English" } else { "فارسی" };
                            s.status = format!("آماده — {name}");
                        }
                        Err(e) => s.status = format!("خطا: {e}"),
                    }
                }
                unsafe {
                    let _ = ShowWindow(HWND(hwnd_isize as *mut _), SW_SHOWNOACTIVATE);
                    let _ = PostMessageW(HWND(hwnd_isize as *mut _), WM_RESULT, WPARAM(0), LPARAM(0));
                }
            });
        }
        Err(e) => {
            state().lock().unwrap().status =
                format!("میکروفون باز نشد: {e}");
            refresh(hwnd);
        }
    }
}

unsafe fn tray(hwnd: HWND, add: bool) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    nid.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
    let tip = wide("iTzParsa ASR — Ctrl+Alt+D");
    nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
    let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &nid);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            let font: HFONT = CreateFontW(
                -17, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
                w!("Segoe UI"),
            );
            let mk = |class: PCWSTR, text: &str, style: WINDOW_STYLE, x, y, wdt, hgt, id: i32| {
                let c = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    PCWSTR(wide(text).as_ptr()),
                    style | WS_CHILD | WS_VISIBLE,
                    x, y, wdt, hgt,
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut _),
                    None,
                    None,
                )
                .unwrap_or_default();
                SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
                c
            };
            mk(w!("STATIC"), "", WINDOW_STYLE(0), 14, 10, 312, 22, ID_STATUS);
            mk(
                w!("EDIT"),
                "",
                WINDOW_STYLE(ES_MULTILINE as u32 | ES_READONLY as u32 | WS_VSCROLL.0 | WS_BORDER.0),
                14, 38, 312, 64, ID_TEXT,
            );
            mk(w!("BUTTON"), "در حال آماده‌سازی…", WINDOW_STYLE(BS_DEFPUSHBUTTON as u32), 14, 110, 312, 40, ID_BUTTON);
            let _ = RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT, 0x44);
            let _ = SetTimer(hwnd, TIMER_FG, 250, None);
            tray(hwnd, true);
            refresh(hwnd);
            LRESULT(0)
        }
        WM_COMMAND if wp.0 & 0xffff == ID_BUTTON as usize => {
            toggle(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            let fg = GetForegroundWindow();
            if fg != hwnd && !fg.0.is_null() && state().lock().unwrap().recording.is_none() {
                state().lock().unwrap().prev_fg = fg.0 as isize;
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            toggle(hwnd);
            LRESULT(0)
        }
        WM_READY | WM_RESULT => {
            refresh(hwnd);
            LRESULT(0)
        }
        WM_TRAY => {
            match lp.0 as u32 {
                WM_LBUTTONDBLCLK => {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(hwnd);
                }
                WM_RBUTTONUP => {
                    let menu = CreatePopupMenu().unwrap_or_default();
                    let _ = AppendMenuW(menu, MF_STRING, ID_MENU_SHOW, w!("نمایش"));
                    let _ = AppendMenuW(menu, MF_STRING, ID_MENU_EXIT, w!("خروج"));
                    let mut pt = windows::Win32::Foundation::POINT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        pt.x, pt.y, 0, hwnd, None,
                    );
                    let _ = DestroyMenu(menu);
                    match cmd.0 as usize {
                        ID_MENU_SHOW => {
                            let _ = ShowWindow(hwnd, SW_SHOW);
                            let _ = SetForegroundWindow(hwnd);
                        }
                        ID_MENU_EXIT => {
                            tray(hwnd, false);
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Minimize to tray instead of quitting.
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_DESTROY => {
            tray(hwnd, false);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn run(lang: Lang) -> Result<(), String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let class = w!("iTzParsaASRWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH((COLOR_WINDOW.0 + 1) as *mut _),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("iTzParsa ASR"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT, CW_USEDEFAULT, 356, 196,
            HWND::default(), HMENU::default(), instance, None,
        )
        .map_err(|e| e.to_string())?;
        let _ = ShowWindow(hwnd, SW_SHOW);

        // Load models off the UI thread.
        let hwnd_isize = hwnd.0 as isize;
        std::thread::spawn(move || {
            match crate::load_engine(lang) {
                Ok(engine) => {
                    let mut s = state().lock().unwrap();
                    s.engine = Some(Arc::new(engine));
                    s.status = "آماده — Ctrl+Alt+D رو بزن و حرف بزن".into();
                }
                Err(e) => {
                    state().lock().unwrap().status =
                        format!("مدل لود نشد: {e}");
                }
            }
            let _ = PostMessageW(HWND(hwnd_isize as *mut _), WM_READY, WPARAM(0), LPARAM(0));
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
