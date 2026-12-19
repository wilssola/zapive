// Free space on the volume that holds the app's data. A full disk makes the
// databases fail and the app crawl, so the user is told before that point.
use std::path::Path;

// Below this the user is warned.
pub const LOW_BYTES: u64 = 300 * 1024 * 1024;
// Back above this the warning is over; the gap stops it from flickering.
pub const RECOVERED_BYTES: u64 = 600 * 1024 * 1024;

// Whether the disk counts as low, given what it was a minute ago.
pub fn is_low(free: u64, was_low: bool) -> bool {
    if was_low {
        free < RECOVERED_BYTES
    } else {
        free < LOW_BYTES
    }
}

// Bytes a normal user can still write on the volume of `path`; `None` when
// the system will not say.
#[cfg(windows)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: `wide` is NUL-terminated and outlives the call; `free` is a
    // valid out pointer.
    unsafe {
        windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            windows::core::PCWSTR(wide.as_ptr()),
            Some(&mut free),
            None,
            None,
        )
        .ok()?;
    }
    Some(free)
}

// The field widths differ between Unix systems, so the conversions are not
// useless everywhere.
#[cfg(unix)]
#[allow(clippy::useless_conversion)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt as _;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `c_path` is NUL-terminated and `stats` is a valid out pointer.
    let status = unsafe { libc::statvfs(c_path.as_ptr(), stats.as_mut_ptr()) };
    if status != 0 {
        return None;
    }
    // SAFETY: statvfs succeeded and filled the structure.
    let stats = unsafe { stats.assume_init() };
    Some(u64::from(stats.f_bavail).saturating_mul(u64::from(stats.f_frsize)))
}

#[cfg(not(any(windows, unix)))]
pub fn free_bytes(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_warning_has_a_gap_before_it_clears() {
        let mb = 1024 * 1024;
        assert!(!is_low(400 * mb, false));
        assert!(is_low(100 * mb, false));
        assert!(is_low(400 * mb, true));
        assert!(!is_low(700 * mb, true));
        assert!(is_low(0, false));
    }

    #[test]
    fn the_free_space_of_a_real_folder_is_known() {
        assert!(free_bytes(&std::env::temp_dir()).is_some());
        assert!(free_bytes(Path::new("this/does/not/exist/anywhere")).is_none());
    }
}
