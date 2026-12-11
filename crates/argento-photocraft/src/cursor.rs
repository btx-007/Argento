//! Pointer placement for the "drop onto the canvas" return route.
//!
//! Tested on PhotoCraft 0.24.5: a simulated `ui.drop` becomes a layer only when the real mouse pointer is
//! over PhotoCraft's canvas; otherwise PhotoCraft opens the file as a new tab (`ui.move` alone does not help).
//! So, for the moment of the drop, the pointer is placed on the canvas and then put back.

/// Puts the real pointer on point `(x, y)` (PhotoCraft window coordinates, in points) of the foreground
/// PhotoCraft window. Returns a guard that moves the pointer back when dropped, or `None` if the
/// foreground window is not PhotoCraft or this is not Windows.
pub fn place_on_photocraft(x: f64, y: f64, pixels_per_point: f64) -> Option<PointerGuard> {
    imp::place(x, y, pixels_per_point)
}

/// Restores the pointer position when dropped.
pub struct PointerGuard {
    #[allow(dead_code)]
    back: (i32, i32),
}

impl Drop for PointerGuard {
    fn drop(&mut self) {
        imp::set_cursor(self.back);
    }
}

#[cfg(windows)]
mod imp {
    use super::PointerGuard;
    use windows_sys::Win32::Foundation::{CloseHandle, POINT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, SetCursorPos,
    };

    fn foreground_is_photocraft() -> Option<windows_sys::Win32::Foundation::HWND> {
        // SAFETY: plain Win32 calls with valid out-pointers; the process handle is closed below.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
            let exe = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
            exe.ends_with("photocraft.exe").then_some(hwnd)
        }
    }

    pub fn place(x: f64, y: f64, ppp: f64) -> Option<PointerGuard> {
        let hwnd = foreground_is_photocraft()?;
        // SAFETY: valid window handle and out-pointers.
        unsafe {
            let mut back = POINT { x: 0, y: 0 };
            GetCursorPos(&mut back);
            let mut p = POINT {
                x: (x * ppp).round() as i32,
                y: (y * ppp).round() as i32,
            };
            if ClientToScreen(hwnd, &mut p) == 0 {
                return None;
            }
            SetCursorPos(p.x, p.y);
            Some(PointerGuard {
                back: (back.x, back.y),
            })
        }
    }

    pub fn set_cursor(p: (i32, i32)) {
        // SAFETY: plain Win32 call.
        unsafe {
            SetCursorPos(p.0, p.1);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::PointerGuard;
    pub fn place(_x: f64, _y: f64, _ppp: f64) -> Option<PointerGuard> {
        None
    }
    pub fn set_cursor(_p: (i32, i32)) {}
}
