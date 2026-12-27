use super::*;
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use windows_sys::Win32::Storage::FileSystem::*;

pub fn plan(root: &Path, clips: &[Clip], limit: u64, newest: Option<&Path>) -> Vec<Removal> {
    if limit == 0 {
        return vec![];
    }
    let mut excess = clips
        .iter()
        .fold(0u64, |sum, c| sum.saturating_add(c.bytes))
        .saturating_sub(limit);
    let mut eligible = clips
        .iter()
        .filter(|c| {
            c.file.starts_with(root)
                && !c.export
                && c.modified.is_some()
                && c.bytes > 0
                && Some(c.file.as_path()) != newest
                && match c.protection.as_deref() {
                    Some("managed") => true,
                    Some("") => newest.is_none(),
                    _ => false,
                }
        })
        .collect::<Vec<_>>();
    eligible.sort_by_key(|c| c.modified);
    let mut result = vec![];
    for clip in eligible {
        if excess == 0 {
            break;
        }
        let mut item = Removal::new(root, clip);
        item.cleanup = clip.protection.clone();
        result.push(item);
        excess = excess.saturating_sub(clip.bytes);
    }
    result
}
#[test]
fn cleanup_respects_ownership_and_favourites() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for name in ["a.mp4", "b.mp4", "c.mp4", "d.mp4"] {
        fs::write(root.join(name), b"123")?;
    }
    let mut clips = scan(root)?;
    for (i, c) in clips.iter_mut().enumerate() {
        c.modified = Some(std::time::UNIX_EPOCH + Duration::from_secs(i as u64));
    }
    clips[0].protection = Some("saved".into());
    clips[2].protection = Some("managed".into());
    clips[3].export = true;
    assert!(plan(root, &clips, 0, None).is_empty());
    assert_eq!(plan(root, &clips, 10, None)[0].file, clips[1].file);
    let auto = plan(root, &clips, 1, Some(&clips[3].file));
    assert_eq!(auto.len(), 1);
    assert_eq!(auto[0].file, clips[2].file);
    assert!(plan(root, &clips, 1, Some(&clips[2].file)).is_empty());
    Ok(())
}
pub struct Removal {
    root: PathBuf,
    pub file: PathBuf,
    pub bytes: u64,
    cleanup: Option<String>,
    modified: Option<std::time::SystemTime>,
}
impl Removal {
    pub fn new(root: &Path, clip: &Clip) -> Self {
        Self {
            root: root.into(),
            cleanup: None,
            file: clip.file.clone(),
            bytes: clip.bytes,
            modified: clip.modified,
        }
    }
    pub fn execute(self) -> Result<PathBuf> {
        let path = &self.file;
        ensure!(local(&self.root) && local(path) && path.starts_with(&self.root) && path!=&self.root
            && path.extension().is_some_and(|x|x.eq_ignore_ascii_case("mp4")||x.eq_ignore_ascii_case("mkv")),"Invalid recording");
        let root = self.root.canonicalize()?;
        ensure!(root.is_dir(), "Missing library");
        let file = fs::OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let info = file.metadata()?;
        ensure!(
            info.is_file()
                && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && info.len() == self.bytes
                && Some(info.modified()?) == self.modified,
            "Recording changed"
        );
        // Resolve the actual opened file, then delete through that same exclusive handle.
        let mut buf = vec![0u16; 32768];
        let handle = file.as_raw_handle();
        let n = unsafe { GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, 0) }
            as usize;
        ensure!(n > 0 && n < buf.len(), "Cannot resolve recording");
        use std::os::windows::ffi::OsStringExt;
        let resolved = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
        ensure!(
            resolved == root.join(path.strip_prefix(&self.root)?),
            "Recording moved"
        );
        if let Some(expected) = self.cleanup {
            ensure!(
                annotation::protection(path, &info)? == expected
                    && matches!(expected.as_str(), "" | "managed"),
                "Protection changed"
            );
        }
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        if unsafe {
            SetFileInformationByHandle(
                handle,
                FileDispositionInfo,
                (&raw const disposition).cast(),
                size_of_val(&disposition) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        drop(file);
        Ok(self.root)
    }
}
#[test]
fn only_remove_unchanged_unlocked_library_video() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    fs::create_dir(&root).unwrap();
    let path = root.join("video.mkv");
    fs::write(&path, b"first").unwrap();
    let clip = scan(&root).unwrap().pop().unwrap();
    assert!(Removal::new(&root.join("other"), &clip).execute().is_err());
    let lock = fs::File::open(&path).unwrap();
    assert!(Removal::new(&root, &clip).execute().is_err());
    drop(lock);
    fs::write(&path, b"changed").unwrap();
    assert!(Removal::new(&root, &clip).execute().is_err());
    let clip = scan(&root).unwrap().pop().unwrap();
    let mut stale = Removal::new(&root, &clip);
    stale.cleanup = Some("managed".into());
    assert!(stale.execute().is_err());
    assert!(path.exists());
    Removal::new(&root, &clip).execute().unwrap();
    assert!(!path.exists());
}
