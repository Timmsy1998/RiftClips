use anyhow::{Result, ensure};
use std::{fs, io::Read, os::windows::fs::MetadataExt, path::Path};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    version: u8,
    pub name: String,
    pub query: String,
    #[serde(default)]
    pub favourites: bool,
}
#[derive(Default)]
pub(super) struct Views {
    pub items: Vec<View>,
    pub invalid: bool,
}
fn read(path: &Path) -> Result<View> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.file_attributes() & 0x400 == 0 && meta.len() <= 4096,
        "Invalid extension"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(4097).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4096, "View too large");
    let v: View = serde_json::from_slice(&bytes)?;
    ensure!(
        v.version == 1
            && (1..=40).contains(&v.name.len())
            && v.name.trim() == v.name
            && v.name
                .chars()
                .all(|ch| ch.is_alphanumeric() || " _-".contains(ch))
            && v.query.len() <= 160
            && !v.query.chars().any(char::is_control)
            && (v.favourites || !v.query.trim().is_empty()),
        "Invalid view"
    );
    Ok(v)
}
pub(super) fn load(dir: &Path) -> Views {
    let mut views = Views::default();
    if matches!(dir.try_exists(), Ok(false)) {
        return views;
    }
    if !dir
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    {
        views.invalid = true;
        return views;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        views.invalid = true;
        return views;
    };
    for (i, entry) in entries.take(65).enumerate() {
        if i == 64 {
            views.invalid = true;
            break;
        }
        let Ok(entry) = entry else {
            views.invalid = true;
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        match read(&path) {
            Ok(view)
                if !views
                    .items
                    .iter()
                    .any(|v| v.name.eq_ignore_ascii_case(&view.name)) =>
            {
                views.items.push(view)
            }
            _ => views.invalid = true,
        }
    }
    views.items.sort_by(|a, b| a.name.cmp(&b.name));
    views
}
#[test]
fn isolate_invalid_extensions() {
    let dir = tempfile::tempdir().unwrap();
    for (i, body) in [
        r##"{"version":1,"name":"Plays","query":"#review"}"##,
        r#"{"version":2,"name":"Future","query":"A"}"#,
        r#"{"version":1,"name":"Untrusted","query":"A","run":"cmd"}"#,
        &" ".repeat(4097),
    ]
    .iter()
    .enumerate()
    {
        fs::write(dir.path().join(format!("{i}.json")), body).unwrap();
    }
    let views = load(dir.path());
    assert!(views.invalid);
    assert_eq!(views.items.len(), 1);
    assert_eq!(views.items[0].name, "Plays");
}
