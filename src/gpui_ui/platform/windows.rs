use gpui_kit::{Window, WindowBackgroundAppearance};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_BORDER_COLOR,
    DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
};

use super::{Chrome, WINDOW_TITLE};

/// Mica, never custom acrylic. GPUI itself ignores it below build 22621.
pub const GLASS_BACKGROUND: WindowBackgroundAppearance = WindowBackgroundAppearance::MicaBackdrop;

/// `DWMWA_SYSTEMBACKDROP_TYPE` exists from Windows 11 22H2, the same bar
/// `apply_native_backdrop` in `src/main.rs` uses.
const MIN_BACKDROP_BUILD: u32 = 22_621;

pub fn backdrop_supported() -> bool {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    unsafe {
        RtlGetVersion(&mut version).is_ok()
            && version.dwMajorVersion >= 10
            && version.dwBuildNumber >= MIN_BACKDROP_BUILD
    }
}

fn find_own_window(title: &str) -> Option<HWND> {
    struct Search {
        title: Vec<u16>,
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) };
        if owner != search.pid {
            return BOOL(1);
        }
        let mut buffer = vec![0u16; search.title.len() + 2];
        let length = unsafe { GetWindowTextW(hwnd, &mut buffer) }.max(0) as usize;
        if buffer[..length.min(buffer.len())] == search.title[..] {
            search.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        title: title.encode_utf16().collect(),
        pid: unsafe { GetCurrentProcessId() },
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize));
    }
    search.found
}

fn set_attribute<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            attribute,
            value as *const T as _,
            std::mem::size_of::<T>() as u32,
        );
    }
}

fn style_title_bar(hwnd: HWND, dark: bool, glass: bool) {
    let dark_mode = BOOL::from(dark);
    let caption = COLORREF(if glass {
        DWMWA_COLOR_DEFAULT
    } else if dark {
        0x00211b11
    } else {
        0x00f5f2f0
    });
    let text = COLORREF(if dark { 0x00efede9 } else { 0x00211b11 });
    let border = COLORREF(if dark { 0x003e3424 } else { 0x00e7e4e0 });
    set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_mode);
    set_attribute(hwnd, DWMWA_CAPTION_COLOR, &caption);
    set_attribute(hwnd, DWMWA_TEXT_COLOR, &text);
    set_attribute(hwnd, DWMWA_BORDER_COLOR, &border);
}

#[derive(Default)]
pub struct Native;

impl Native {
    pub fn apply(&mut self, _window: &mut Window, chrome: Chrome, supported: bool, glass: bool) {
        let Some(hwnd) = find_own_window(WINDOW_TITLE) else {
            return;
        };
        // GPUI's opaque path does not clear a Mica backdrop set earlier, so
        // the DWM material is switched explicitly in both directions.
        if supported {
            let backdrop: DWM_SYSTEMBACKDROP_TYPE = if glass {
                DWMSBT_MAINWINDOW
            } else {
                DWMSBT_NONE
            };
            set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop);
        }
        style_title_bar(hwnd, chrome.dark, glass);
    }
}
