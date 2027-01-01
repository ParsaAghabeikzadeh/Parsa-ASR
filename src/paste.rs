//! Paste recognized text at the cursor + global hotkey (Windows).
//! On other platforms dictation falls back to pressing Enter in the terminal.

use std::sync::mpsc::Sender;

/// Put `text` on the clipboard and send Ctrl+V to the focused window.
pub fn paste_at_cursor(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
            VK_V,
        };
        let key = |vk, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                    ..Default::default()
                },
            },
        };
        let inputs = [
            key(VK_CONTROL, false),
            key(VK_V, false),
            key(VK_V, true),
            key(VK_CONTROL, true),
        ];
        unsafe {
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
    Ok(())
}

/// Ctrl+Alt+D toggles recording. Sends `()` on each press.
#[cfg(windows)]
pub fn spawn_hotkey(tx: Sender<()>) -> Result<(), String> {
    std::thread::spawn(move || unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL};
        use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
        let _ = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT, 0x44); // 'D'
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY && tx.send(()).is_err() {
                break;
            }
        }
    });
    Ok(())
}

#[cfg(not(windows))]
pub fn spawn_hotkey(tx: Sender<()>) -> Result<(), String> {
    println!("(non-Windows: press Enter to start/stop instead of Ctrl+Alt+D)");
    std::thread::spawn(move || {
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).unwrap_or(0) > 0 {
            line.clear();
            if tx.send(()).is_err() {
                break;
            }
        }
    });
    Ok(())
}
