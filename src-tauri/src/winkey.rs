//! Win+Shift+S übernehmen: Windows reserviert diese Tastenkombination für sich,
//! deshalb fängt ein Tastatur-Hook sie ab, bevor das System sie sieht.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ENABLED: AtomicBool = AtomicBool::new(false);
static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && ENABLED.load(Ordering::SeqCst) {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if kb.vkCode == 'S' as u32 && (down(VK_LWIN) || down(VK_RWIN)) && down(VK_SHIFT) {
                // Unbenutzte Taste senden, damit beim Loslassen von Win kein Startmenü aufgeht.
                keybd_event(0xE8, 0, KEYBD_EVENT_FLAGS(0), 0);
                keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                if let Some(cb) = CALLBACK.get() {
                    cb();
                }
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Startet den Hook einmalig in einem eigenen Thread (mit Nachrichtenschleife).
pub fn install(cb: impl Fn() + Send + Sync + 'static) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = CALLBACK.set(Box::new(cb));
    std::thread::spawn(|| unsafe {
        let hmod = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok();
        let _h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), hmod.map(|m| m.into()), 0);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}
