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

/// Brings the PhotoCraft window whose title starts with `doc_name` to the front. `ui.focus` alone is
/// not enough: Windows lets a program take the foreground only in some cases (for example not when the
/// caller is a background program), and then the pointer cannot be placed on the canvas. Returns
/// whether that window is now the foreground window. No-op (`false`) outside Windows.
pub fn raise_photocraft(doc_name: &str) -> bool {
    imp::raise(doc_name)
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
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetCursorPos, GetForegroundWindow,
        GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, SetCursorPos,
        SetForegroundWindow, ASFW_ANY,
    };

    fn is_photocraft(hwnd: HWND) -> bool {
        // SAFETY: plain Win32 calls with valid out-pointers; the process handle is closed below.
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            ok != 0
                && String::from_utf16_lossy(&buf[..len as usize])
                    .to_ascii_lowercase()
                    .ends_with("photocraft.exe")
        }
    }

    fn foreground_is_photocraft() -> Option<HWND> {
        // SAFETY: plain Win32 call.
        let hwnd = unsafe { GetForegroundWindow() };
        (!hwnd.is_null() && is_photocraft(hwnd)).then_some(hwnd)
    }

    fn title(hwnd: HWND) -> String {
        let mut buf = [0u16; 512];
        // SAFETY: valid buffer and length.
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: lparam is the &mut Vec passed by `raise` below, alive for the whole EnumWindows call.
        let v = unsafe { &mut *(lparam as *mut Vec<HWND>) };
        // SAFETY: plain Win32 call.
        if unsafe { IsWindowVisible(hwnd) } != 0 {
            v.push(hwnd);
        }
        1
    }

    pub fn raise(doc_name: &str) -> bool {
        let mut all: Vec<HWND> = Vec::new();
        // SAFETY: the callback only pushes into `all`, which outlives the call.
        unsafe { EnumWindows(Some(collect), &mut all as *mut Vec<HWND> as LPARAM) };
        // The title is "<document> — PhotoCraft"; with two PhotoCraft windows (the user's own and the
        // linked one) the document name tells them apart.
        let Some(hwnd) = all
            .into_iter()
            .find(|h| title(*h).starts_with(doc_name) && is_photocraft(*h))
        else {
            return false;
        };
        // SAFETY: plain Win32 calls on a valid window handle; the input attachment is undone.
        unsafe {
            if GetForegroundWindow() == hwnd {
                return true;
            }
            AllowSetForegroundWindow(ASFW_ANY);
            SetForegroundWindow(hwnd);
            if GetForegroundWindow() != hwnd {
                // Windows refuses a background program; sharing the foreground thread's input state
                // for a moment is the documented way around that.
                let fg = GetForegroundWindow();
                let fg_thread = GetWindowThreadProcessId(fg, std::ptr::null_mut());
                let me = GetCurrentThreadId();
                if fg_thread != 0 && fg_thread != me {
                    AttachThreadInput(me, fg_thread, 1);
                    BringWindowToTop(hwnd);
                    SetForegroundWindow(hwnd);
                    AttachThreadInput(me, fg_thread, 0);
                }
            }
            GetForegroundWindow() == hwnd
        }
    }

    /// Makes this thread work in real screen pixels while it lives. Without it, a program that is not
    /// marked DPI-aware gets scaled coordinates from `ClientToScreen`/`SetCursorPos` (half size at 200 %),
    /// and the pointer lands outside the canvas.
    struct PhysicalPixels(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT);

    impl PhysicalPixels {
        fn new() -> Self {
            use windows_sys::Win32::UI::HiDpi::{
                SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            };
            // SAFETY: plain Win32 call; the previous context is restored on drop.
            Self(unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            })
        }
    }

    impl Drop for PhysicalPixels {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: restores the context returned by the call in `new`.
                unsafe { windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(self.0) };
            }
        }
    }

    pub fn place(x: f64, y: f64, ppp: f64) -> Option<PointerGuard> {
        let hwnd = foreground_is_photocraft()?;
        let _px = PhysicalPixels::new();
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
        let _px = PhysicalPixels::new();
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
    pub fn raise(_doc_name: &str) -> bool {
        false
    }
    pub fn set_cursor(_p: (i32, i32)) {}
}
