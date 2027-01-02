use anyhow::{Result, ensure};
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

pub(crate) const RESERVE: u64 = 1024 * 1024 * 1024;

fn sufficient(free: u64, needed: u64) -> bool {
    free.checked_sub(needed).is_some_and(|left| left >= RESERVE)
}

pub(crate) fn available(dir: &Path) -> Result<u64> {
    let mut path: Vec<u16> = dir.as_os_str().encode_wide().collect();
    ensure!(
        !path.is_empty() && !path.contains(&0),
        "Invalid output folder"
    );
    path.push(0);
    let mut free = 0;
    // SAFETY: path is NUL terminated. Request bytes available to this user.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    ensure!(ok != 0, "Cannot check free disk space.");
    Ok(free)
}

pub(crate) fn check(dir: &Path, needed: u64) -> Result<()> {
    ensure!(
        sufficient(available(dir)?, needed),
        "Insufficient disk space. Keep at least 1 GiB free."
    );
    Ok(())
}

#[test]
fn reserve_accounts_for_pending_writes() {
    assert!(sufficient(RESERVE + 1, 1));
    assert!(!sufficient(RESERVE, 1));
    assert!(!sufficient(0, u64::MAX));
    let dir = tempfile::tempdir().unwrap();
    assert!(check(&dir.path().join("missing"), 0).is_err());
    assert!(check(dir.path(), u64::MAX).is_err());
}
