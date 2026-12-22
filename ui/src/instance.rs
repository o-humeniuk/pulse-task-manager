//! Serialize just the window creation step across launches on this desktop.
use super::*;

pub(super) struct Startup(HANDLE);
impl Drop for Startup {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
impl Startup {
    pub fn acquire(class: &[u16]) -> Option<Self> {
        unsafe {
            let m = CreateMutexW(
                null(),
                0,
                wide(r"Local\PulseTaskManager-1e38efef-489c-492b-a831-fe8c746c2330").as_ptr(),
            );
            if m.is_null() {
                return None;
            }
            match WaitForSingleObject(m, 8000) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => {}
                _ => {
                    CloseHandle(m);
                    return None;
                }
            }
            let startup = Self(m);
            let existing = FindWindowW(class.as_ptr(), wide("Pulse").as_ptr());
            if existing.is_null() {
                return Some(startup);
            }
            if IsIconic(existing) != 0 {
                ShowWindowAsync(existing, SW_RESTORE);
                for _ in 0..50 {
                    if IsIconic(existing) == 0 {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            } else if IsWindowVisible(existing) == 0 {
                ShowWindowAsync(existing, SW_SHOW);
            }
            if IsWindow(existing) == 0 {
                return Some(startup);
            }
            // A confirmation may be modal. Bring its window forward if present.
            let popup = GetLastActivePopup(existing);
            let target = if !popup.is_null() && IsWindowVisible(popup) != 0 {
                popup
            } else {
                existing
            };
            if SetForegroundWindow(target) == 0 {
                let flash = FLASHWINFO {
                    cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                    hwnd: existing,
                    dwFlags: FLASHW_TRAY,
                    uCount: 3,
                    dwTimeout: 0,
                };
                FlashWindowEx(&flash);
            }
            None
        }
    }
}
