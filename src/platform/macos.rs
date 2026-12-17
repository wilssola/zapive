unsafe extern "C" {
    // From libSystem: hands free heap pages back to the system.
    fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
}

// macOS has no working set to trim; the nearest thing is returning the
// allocator's free pages, which is what the idle caches leave behind.
pub fn trim_working_set() {
    // SAFETY: a null zone means every zone, and a goal of 0 means all it can.
    unsafe {
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

pub fn tune_allocator() {}

pub fn focus_window() {
    let script = format!(
        "tell application \"System Events\" to set frontmost of (first process whose unix id is {}) to true",
        std::process::id()
    );
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .spawn();
}

// Same handling as the main window: the process comes forward and the
// call window, just shown, is the one on top.
pub fn focus_call_window() {
    focus_window();
}

// Only Windows guards the foreground; the AppleScript above needs no
// handover.
pub fn allow_foreground(_pid: u32) {}

// ---- start at login: a LaunchAgent with RunAtLoad ----

const AGENT: &str = "io.github.wilssola.Zapive";

fn autostart_file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{AGENT}.plist"))
}

pub fn autostart_enabled() -> bool {
    autostart_file().is_file()
}

pub fn autostart_set(on: bool) -> Result<(), String> {
    let file = autostart_file();
    let path = file.to_string_lossy().to_string();
    if !on {
        let _ = std::process::Command::new("launchctl")
            .args(["unload", &path])
            .status();
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe
        .display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{AGENT}</string>
    <key>ProgramArguments</key>
    <array><string>{exe}</string><string>--autostart</string></array>
    <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    );
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, plist).map_err(|e| e.to_string())?;
    // Registers it for this session too, so the toggle does not need a
    // logout to take effect.
    let _ = std::process::Command::new("launchctl")
        .args(["load", &path])
        .status();
    Ok(())
}

pub fn open_path(target: &str) {
    let _ = std::process::Command::new("open").arg(target).spawn();
}

pub fn register_app_id(_icon_path: &str) {}

// Banner through the user notification center under our own bundle id, so
// launches from Zapive.app show the app icon instead of the script icon.
// osascript stays as the fallback for bare-binary dev runs.
pub fn toast(title: &str, body: &str, _payload: super::ToastPayload) {
    static BUNDLE: std::sync::Once = std::sync::Once::new();
    BUNDLE.call_once(|| {
        let _ = notify_rust::set_application("io.github.wilssola.Zapive");
    });
    if notify_rust::Notification::new()
        .summary(title)
        .body(body)
        .show()
        .is_ok()
    {
        return;
    }
    let script = format!(
        "display notification \"{}\" with title \"{}\"",
        body.replace('"', "'"),
        title.replace('"', "'")
    );
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .spawn();
}

// Unused here: the UI scale setting is only offered where the system DPI can
// be read before the window exists (Windows).
pub fn system_dpi() -> u32 {
    96
}

pub fn system_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_lowercase()
                .contains("dark")
        })
        .unwrap_or(false)
}

// ---- vault key wrapping: the login keychain holds the secret itself ----

const SERVICE: &str = "Zapive";
const ACCOUNT: &str = "vault";

#[cfg_attr(test, allow(dead_code))] // the vault uses a test-only stand-in
pub fn wrap_secret(inner: &str) -> String {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(inner.as_bytes());
    let ok = std::process::Command::new("security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            SERVICE,
            "-a",
            ACCOUNT,
            "-w",
            &b64,
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        "keychain:".to_string()
    } else {
        eprintln!("[vault] keychain store failed; storing with weak protection");
        format!("raw:{b64}")
    }
}

#[cfg_attr(test, allow(dead_code))] // the vault uses a test-only stand-in
pub fn unwrap_secret(stored: &str) -> Result<String, String> {
    use base64::Engine as _;
    let b64 = if stored == "keychain:" {
        let out = std::process::Command::new("security")
            .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w"])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("keychain lookup failed".into());
        }
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else if let Some(rest) = stored.strip_prefix("raw:") {
        rest.to_string()
    } else {
        return Err("unknown key wrapping format".into());
    };
    let plain = base64::engine::general_purpose::STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| e.to_string())?;
    String::from_utf8(plain).map_err(|e| e.to_string())
}
