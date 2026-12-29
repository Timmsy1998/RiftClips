//! Use LeagueRPC's own editor and settings. Never rewrite an existing profile.
use anyhow::{Context, Result, ensure};
use std::{fs, io::Write, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Registry::{HKEY_CURRENT_USER, RRF_RT_ANY, RegGetValueW},
    },
};

pub(super) fn running() -> Result<bool> {
    // SAFETY: read-only snapshot. The initialized buffer lives for the full enumeration.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(h != INVALID_HANDLE_VALUE);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(h, &mut entry);
        let result = loop {
            if ok == 0 {
                // Read the enumeration error before CloseHandle can overwrite it.
                break enumeration_end(std::io::Error::last_os_error());
            }
            let len = entry
                .szExeFile
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if [
                "LeagueRPC-A.exe",
                "LeagueRPC-B.exe",
                "league-rpc.exe",
                "LeagueRPC.exe",
                "league-rpc-gui.exe",
            ]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
            {
                break Ok(true);
            }
            ok = Process32NextW(h, &mut entry);
        };
        CloseHandle(h);
        result
    }
}

fn enumeration_end(error: std::io::Error) -> Result<bool> {
    if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
        Ok(false)
    } else {
        Err(error).context("Could not enumerate processes")
    }
}

#[test]
fn only_completed_enumeration_allows_launch() {
    use std::io::Error;
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    assert!(matches!(
        enumeration_end(Error::from_raw_os_error(ERROR_NO_MORE_FILES as i32)),
        Ok(false)
    ));
    assert!(enumeration_end(Error::from_raw_os_error(ERROR_ACCESS_DENIED as i32)).is_err());
}

pub(super) fn prepare() -> Result<()> {
    // Haze's startup reconciler owns this value. Don't displace a standalone install.
    let key: Vec<_> = r"Software\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain([0])
        .collect();
    let name: Vec<_> = "LeagueRPC".encode_utf16().chain([0]).collect();
    // SAFETY: both strings are NUL-terminated, no output buffer is supplied.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    ensure!(result == ERROR_FILE_NOT_FOUND);
    let root = std::path::PathBuf::from(std::env::var_os("APPDATA").context("Missing AppData")?);
    ensure!(crate::config::local(&root));
    seed(&root.join("league-rpc"))
}

fn seed(dir: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    fs::create_dir_all(dir)?;
    ensure!(dir.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
    let path = dir.join("config.json");
    if path.try_exists()? {
        ensure!(path.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
        let file = fs::File::open(path)?;
        ensure!(file.metadata()?.len() <= 1024 * 1024);
        let cfg: serde_json::Value =
            serde_json::from_reader(std::io::Read::take(file, 1024 * 1024))?;
        ensure!(cfg["behavior"]["launch_at_startup"] == false);
        return Ok(());
    }
    // Schema 4 fills missing phase templates from the running build's defaults.
    let initial = include_bytes!("profile.json");
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(initial)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}

#[test]
fn private_defaults_and_preserve_standalone_settings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path().join("config.json");
    seed(dir.path())?;
    let mut cfg: serde_json::Value = serde_json::from_slice(&fs::read(&p)?)?;
    assert_eq!(cfg["display"]["default"]["show_rank"], false);
    assert_eq!(cfg["tft"]["show_stats"], false);
    cfg["presence"]["show_emojis"] = false.into();
    fs::write(&p, serde_json::to_vec(&cfg)?)?;
    seed(dir.path())?;
    assert_eq!(fs::read(&p)?, serde_json::to_vec(&cfg)?);
    cfg["behavior"]["launch_at_startup"] = true.into();
    fs::write(&p, serde_json::to_vec(&cfg)?)?;
    assert!(seed(dir.path()).is_err());
    assert_eq!(fs::read(&p)?, serde_json::to_vec(&cfg)?);
    Ok(())
}
