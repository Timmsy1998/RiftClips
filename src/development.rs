//! Build the contributor's current worktree without switching or fetching refs.
use eframe::egui::{Button, TextEdit, Ui};
use std::{
    env,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread::{self, JoinHandle},
};

type Outcome = Result<String, &'static str>;

fn tool(name: &str) -> Result<Command, &'static str> {
    // Never resolve a tool relative to the checkout or the app's working directory.
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|dir| crate::config::local(dir))
        .map(|dir| dir.join(name))
        .find(|exe| exe.is_file())
        .map(Command::new)
        .ok_or("Install Git for Windows and Rust with Cargo, then restart RiftClips.")
}

fn branch(root: &Path) -> Outcome {
    if !crate::config::local(root)
        || !root.join(".git").exists()
        || !root.join("Cargo.lock").is_file()
        || !root.join("Cargo.toml").is_file()
        || !root.join("src/main.rs").is_file()
    {
        return Err("Choose the root of a local RiftClips checkout.");
    }
    let result = tool("git.exe")?
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .current_dir(root)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .output()
        .map_err(|_| "Could not start Git.")?;
    let name = String::from_utf8(result.stdout).map_err(|_| "Use a UTF-8 branch name.")?;
    if !result.status.success() || name.trim().is_empty() {
        return Err("Check out a local branch first. Detached HEAD is unsupported.");
    }
    name.trim()
        .strip_prefix("refs/heads/")
        .map(str::to_owned)
        .ok_or("Select a local branch first.")
}

fn run(root: PathBuf, expected: Option<String>) -> Outcome {
    let current = branch(&root)?;
    let Some(expected) = expected else {
        return Ok(current);
    };
    if current != expected {
        return Err("Branch changed. Check the branch again before launching.");
    }

    // Cargo owns the console and waits for the debug process to exit.
    let status = tool("cargo.exe")?
        .args(["run", "--locked", "--bin", "riftclips"])
        .current_dir(root)
        .env("RIFTCLIPS_DEV_BRANCH", &current)
        .creation_flags(0x10) // CREATE_NEW_CONSOLE
        .status()
        .map_err(|_| "Could not start Cargo. Check your Rust installation.")?;
    if !status.success() {
        return Err(
            "Quit any existing Dev instance and run cargo run --locked in the checkout for diagnostics.",
        );
    }
    Ok(current)
}

#[derive(Default)]
pub struct Launcher {
    pub branch: Option<String>,
    folder: String,
    selected: Option<String>,
    task: Option<JoinHandle<Outcome>>,
    message: String,
}

impl Launcher {
    pub fn new() -> Self {
        Self {
            branch: env::var("RIFTCLIPS_DEV_BRANCH").ok(),
            ..Self::default()
        }
    }

    fn start(&mut self, expected: Option<String>) {
        let root = PathBuf::from(self.folder.trim().trim_matches('"'));
        self.selected = None;
        self.message = if expected.is_some() {
            "Building or running RiftClips Dev. See the Cargo console."
        } else {
            "Checking branch…"
        }
        .into();
        match thread::Builder::new().spawn(move || run(root, expected)) {
            Ok(task) => self.task = Some(task),
            Err(_) => self.message = "Could not start developer task.".into(),
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        let label = ui.label("Local RiftClips repository");
        let input = ui.add(
            TextEdit::singleline(&mut self.folder)
                .hint_text(r"C:\Code\RiftClips")
                .desired_width(f32::INFINITY),
        );
        if input.labelled_by(label.id).changed() {
            self.selected = None;
            self.message.clear();
        }
        if let Some(name) = &self.selected {
            ui.monospace(name);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.folder.trim().is_empty(), Button::new("Check branch"))
                .clicked()
            {
                self.start(None);
            }
            if ui
                .add_enabled(
                    self.selected.is_some(),
                    Button::new("Open development build"),
                )
                .clicked()
            {
                self.start(self.selected.clone());
            }
        });
    }

    pub fn show(&mut self, ui: &mut Ui) {
        ui.separator();
        if cfg!(debug_assertions) {
            ui.label("Development build · Choose Quit RiftClips before rebuilding.");
            return;
        }
        ui.collapsing("Developer tools", |ui| {
            ui.label("Only build a checkout you trust. Cargo runs local code, including uncommitted changes.");
            if self.task.as_ref().is_some_and(|task| task.is_finished()) {
                let task = self.task.take().unwrap();
                match task.join().unwrap_or(Err("Developer task failed.")) {
                    Ok(name) => {
                        self.message.clear();
                        self.selected = Some(name);
                    }
                    Err(message) => self.message = message.into(),
                }
            }
            ui.add_enabled_ui(self.task.is_none(), |ui| self.controls(ui));
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_non_checkout_and_remote_paths() {
        for path in [r"\\server\repo", r"..\repo", r"C:\repo\..\other"] {
            assert!(branch(Path::new(path)).is_err());
        }
        let empty = tempfile::tempdir().unwrap();
        assert!(branch(empty.path()).is_err());
    }

    #[test]
    fn recheck_branch_before_running_cargo() {
        let repo = tempfile::Builder::new()
            .prefix("test checkout ")
            .tempdir()
            .unwrap();
        let root = repo.path();
        let init = tool("git.exe")
            .unwrap()
            .args(["init", "-q", "-b", "feat/test"])
            // A pre-push hook in a linked worktree inherits the real repository.
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .current_dir(root)
            .status()
            .unwrap();
        assert!(init.success());
        std::fs::create_dir(root.join("src")).unwrap();
        for file in ["Cargo.toml", "Cargo.lock", "src/main.rs"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        assert_eq!(branch(root).unwrap(), "feat/test");
        assert!(
            run(root.to_owned(), Some("feat/old".into()))
                .unwrap_err()
                .contains("changed")
        );
    }
}
