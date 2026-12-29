use super::*;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};
struct Item {
    src: PathBuf,
    settings: Settings,
    copy: bool,
    _guard: std::fs::File,
}
#[derive(Clone)]
pub(super) struct Queue {
    send: SyncSender<Item>,
    pub pending: Arc<AtomicUsize>,
}
impl Queue {
    pub(super) fn push(&self, src: PathBuf, settings: Settings, copy: bool) -> Result<()> {
        media::library_video(&settings, &src).context("Export source unavailable")?;
        let guard = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&src)
            .context("Export source busy")?;
        self.pending.fetch_add(1, Relaxed);
        if let Err(err) = self.send.try_send(Item {
            src,
            settings,
            copy,
            _guard: guard,
        }) {
            self.pending.fetch_sub(1, Relaxed);
            anyhow::bail!(match err {
                mpsc::TrySendError::Full(_) => "Export queue full. Try again later.",
                mpsc::TrySendError::Disconnected(_) => "Export worker unavailable.",
            })
        }
        Ok(())
    }
}
pub(super) fn start(ui: Ui) -> (Queue, thread::JoinHandle<()>) {
    let (send, rx) = mpsc::sync_channel::<Item>(8);
    let queue = Queue {
        send,
        pending: Arc::default(),
    };
    let count = queue.pending.clone();
    let handle = thread::spawn(move || {
        for job in rx {
            let message = match media::export(&job.settings, &job.src) {
                Ok(path) => {
                    let _ = ui.send(Update::Exported);
                    if !job.copy {
                        "Automatic MP4 saved".into()
                    } else if arboard::Clipboard::new()
                        .and_then(|mut c| c.set().file_list(&[path]))
                        .is_ok()
                    {
                        "MP4 copied. Paste in Discord.".into()
                    } else {
                        "MP4 saved. Clipboard unavailable.".into()
                    }
                }
                Err(e) => format!("Export failed. {e}"),
            };
            count.fetch_sub(1, Relaxed);
            let _ = ui.send(Update::Notice(message));
        }
    });
    (queue, handle)
}
#[test]
fn queue_bounds_and_unlocks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let s = Settings {
        library: dir.path().into(),
        ..Default::default()
    };
    let src = s.library.join("clip.mkv");
    std::fs::write(&src, [])?;
    let (send, rx) = mpsc::sync_channel(1);
    let q = Queue {
        send,
        pending: Arc::default(),
    };
    q.push(src.clone(), s.clone(), false)?;
    assert!(q.push(src.clone(), s.clone(), false).is_err());
    assert_eq!(q.pending.load(Relaxed), 1);
    assert!(std::fs::remove_file(&src).is_err());
    drop(rx);
    assert!(q.push(src.clone(), s, false).is_err());
    std::fs::remove_file(src)?;
    Ok(())
}
