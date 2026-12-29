use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Copy)]
pub enum Field {
    Name,
    Note,
    Review,
}
impl Field {
    pub fn limit(self) -> usize {
        match self {
            Self::Name => 80,
            Self::Note => 2000,
            Self::Review => 32768,
        }
    }
    fn path(self, dir: &Path, file: &Path, meta: &fs::Metadata) -> Result<PathBuf> {
        let mut hash = Sha256::new();
        hash.update(file.as_os_str().as_encoded_bytes());
        hash.update(meta.len().to_le_bytes());
        hash.update(
            meta.modified()?
                .duration_since(UNIX_EPOCH)?
                .as_nanos()
                .to_le_bytes(),
        );
        let suffix = match self {
            Self::Name => "name",
            Self::Note => "note",
            Self::Review => "review",
        };
        Ok(dir.join(format!(
            "{}-{suffix}.txt",
            format_args!("{:x}", hash.finalize())
        )))
    }
    fn validate(self, value: &str) -> Result<()> {
        ensure!(
            value.chars().count() <= self.limit()
                && !value
                    .chars()
                    .any(|c| c.is_control() && !(matches!(self, Self::Note) && c == '\n')),
            "Invalid recording text"
        );
        Ok(())
    }
    pub fn read(self, path: &Path) -> Result<String> {
        let mut value = String::new();
        match fs::File::open(path) {
            Ok(f) => {
                f.take((self.limit() * 4 + 1) as u64)
                    .read_to_string(&mut value)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(value),
            Err(e) => return Err(e.into()),
        }
        self.validate(&value)?;
        Ok(value)
    }
    fn write(self, path: &Path, value: &str) -> Result<()> {
        self.validate(value)?;
        let dir = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Missing directory"))?;
        if value.is_empty() {
            if path.try_exists()? {
                fs::remove_file(path)?;
            }
            return Ok(());
        }
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(value.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
    pub fn save(self, file: &Path, path: &Path, original: &str, value: &str) -> Result<()> {
        ensure!(
            self.location(file, &fs::metadata(file)?)? == path && self.read(path)? == original,
            "Recording changed"
        );
        self.write(path, value.trim())
    }
    pub fn location(self, file: &Path, meta: &fs::Metadata) -> Result<PathBuf> {
        self.path(&crate::config::data().join("annotations"), file, meta)
    }
}

fn flag(file: &Path, meta: &fs::Metadata) -> Result<PathBuf> {
    Ok(Field::Name.location(file, meta)?.with_extension("keep"))
}
pub fn protection(file: &Path, meta: &fs::Metadata) -> Result<String> {
    let value = Field::Name.read(&flag(file, meta)?)?;
    ensure!(
        matches!(value.as_str(), "" | "star" | "managed" | "saved"),
        "Invalid protection"
    );
    Ok(value)
}
pub fn register(file: &Path) -> Result<()> {
    let path = flag(file, &fs::metadata(file)?)?;
    ensure!(!path.try_exists()?, "Recording already registered");
    Field::Name.write(&path, "managed")
}
pub fn toggle(file: &Path, expected: &Path, old: &str) -> Result<()> {
    let meta = fs::metadata(file)?;
    ensure!(
        Field::Name.location(file, &meta)? == expected && protection(file, &meta)? == old,
        "Refresh the library before changing favourites"
    );
    let next = match old {
        "" => "star",
        "star" => "",
        "managed" => "saved",
        "saved" => "managed",
        _ => anyhow::bail!("Invalid protection"),
    };
    Field::Name.write(&flag(file, &meta)?, next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_do_not_overwrite_names() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("play.mp4");
        fs::write(&file, b"video")?;
        let path = |field: Field| field.path(dir.path(), &file, &file.metadata()?);
        Field::Name.write(&path(Field::Name)?, "Fight")?;
        let note = path(Field::Note)?;
        Field::Note.write(&note, "Watch vision\nThen check smite")?;
        assert_eq!(Field::Note.read(&note)?, "Watch vision\nThen check smite");
        assert!(Field::Note.write(&note, &"x".repeat(2001)).is_err());
        Field::Note.write(&note, "")?;
        assert_eq!(Field::Name.read(&path(Field::Name)?)?, "Fight");
        Ok(())
    }
    #[test]
    fn names_are_bounded_and_tied_to_one_version_of_a_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let video = tmp.path().join("game.mp4");
        fs::write(&video, b"original")?;
        let name = Field::Name;
        let path = name.path(tmp.path(), &video, &video.metadata()?)?;
        name.write(&path, "Baron / 逆転")?;
        assert!(name.write(&path, &"x".repeat(81)).is_err());
        assert!(name.write(&path, "a\nb").is_err());
        assert_eq!(name.read(&path)?, "Baron / 逆転");
        assert_eq!(fs::read(&video)?, b"original");
        fs::write(&video, b"replacement")?;
        assert_ne!(name.path(tmp.path(), &video, &video.metadata()?)?, path);
        name.write(&path, "")?;
        assert!(!path.exists());
        Ok(())
    }
}
