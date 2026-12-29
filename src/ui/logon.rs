//! Per-user Windows sign-in. Never run a shell or change StartupApproved.
use anyhow::{Result, bail, ensure};
use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    },
};

const RUN: *const u16 = windows_sys::w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: *const u16 = windows_sys::w!("RiftClips");
const MAX_COMMAND: usize = 260;

fn command(exe: &Path) -> Result<Vec<u16>> {
    ensure!(crate::config::local(exe));
    let mut value = vec![b'"' as u16];
    value.extend(exe.as_os_str().encode_wide());
    ensure!(!value[1..].iter().any(|&c| c == 0 || c == b'"' as u16));
    value.extend([b'"' as u16, 0]);
    ensure!(value.len() <= MAX_COMMAND);
    Ok(value)
}

#[derive(Debug, PartialEq)]
enum Change {
    None,
    Register,
    Remove,
}

fn change(current: Option<&[u16]>, target: &[u16], enabled: bool) -> Result<Change> {
    match (current, enabled) {
        (None, true) => Ok(Change::Register),
        (None, false) => Ok(Change::None),
        (Some(value), _) if value != target => bail!("Another startup command owns this entry"),
        (Some(_), true) => Ok(Change::None),
        (Some(_), false) => Ok(Change::Remove),
    }
}

pub(super) fn sync(enabled: bool) -> Result<()> {
    if cfg!(any(debug_assertions, test)) {
        return Ok(());
    }
    let target = command(&std::env::current_exe()?)?;
    let mut buffer = [0u16; MAX_COMMAND];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: constant NUL-terminated strings and a writable buffer sized in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let current = match status {
        ERROR_FILE_NOT_FOUND => None,
        ERROR_SUCCESS if size.is_multiple_of(2) => Some(&buffer[..size as usize / 2]),
        _ => bail!("Cannot read the Windows startup entry"),
    };
    // SAFETY: only the current user's named value is touched. REG_SZ includes
    // the terminating NUL, and the command remains alive for the entire call.
    let status = unsafe {
        match change(current, &target, enabled)? {
            Change::None => return Ok(()),
            Change::Register => RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                target.as_ptr().cast(),
                size_of_val(target.as_slice()) as u32,
            ),
            Change::Remove => RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME),
        }
    };
    ensure!(status == ERROR_SUCCESS);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_is_quoted_local_and_bounded() {
        let exe = r"C:\Games & Tools\Clips Ω\riftclips.exe";
        assert_eq!(
            command(Path::new(exe)).unwrap(),
            format!("\"{exe}\"\0").encode_utf16().collect::<Vec<_>>()
        );
        for bad in [
            r"riftclips.exe",
            r"\\server\app.exe",
            r#"C:\app.exe" extra"#,
        ] {
            assert!(command(Path::new(bad)).is_err());
        }
        assert!(command(Path::new(&format!(r"C:\{}.exe", "a".repeat(260)))).is_err());
    }

    #[test]
    fn only_manage_our_own_command() {
        let ours = command(Path::new(r"C:\RiftClips\riftclips.exe")).unwrap();
        assert_eq!(change(None, &ours, true).unwrap(), Change::Register);
        assert_eq!(change(None, &ours, false).unwrap(), Change::None);
        assert_eq!(change(Some(&ours), &ours, true).unwrap(), Change::None);
        assert_eq!(change(Some(&ours), &ours, false).unwrap(), Change::Remove);
        for enabled in [true, false] {
            assert!(change(Some(&[1, 0]), &ours, enabled).is_err());
        }
    }
}
