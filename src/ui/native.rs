//! Native dialogs and local video playback. COM objects stay on their creating thread.
use crate::config::local;
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Media::MediaFoundation::*,
        System::{Com::*, LibraryLoader::*},
        UI::{
            Input::KeyboardAndMouse::GetActiveWindow,
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HRESULT, HSTRING, Interface, PCWSTR, s, w},
};

struct Apartment;
impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: each successful initialization is balanced on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) fn browse(exe: Option<&str>) -> Result<Option<PathBuf>> {
    let _com = Apartment::enter()?;
    // SAFETY: dialog, owner and filter strings live through the modal call.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options =
            dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT | FOS_PATHMUSTEXIST;
        let filter = exe.map(HSTRING::from);
        if let Some(file) = &filter {
            options |= FOS_FILEMUSTEXIST;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: windows::core::PCWSTR(file.as_ptr()),
                pszSpec: windows::core::PCWSTR(file.as_ptr()),
            }])?;
        } else {
            options |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(options)?;
        if let Err(err) = dialog.Show(Some(GetActiveWindow())) {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(err.into());
        }
        let ptr = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let value = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        let path = PathBuf::from(value?);
        ensure!(
            local(&path)
                && match exe {
                    Some(name) =>
                        path.file_name()
                            .is_some_and(|f| f.eq_ignore_ascii_case(name))
                            && path.is_file(),
                    None => path.is_dir(),
                },
            "Invalid selection"
        );
        Ok(Some(path))
    }
}

pub(super) struct Player {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<Result<()>>>,
}
impl Player {
    pub fn finished(&self) -> bool {
        self.handle.as_ref().is_none_or(|h| h.is_finished())
    }
    pub fn success(mut self) -> bool {
        self.handle
            .take()
            .is_some_and(|h| matches!(h.join(), Ok(Ok(()))))
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
pub(super) fn play(file: PathBuf) -> Player {
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    Player {
        stop,
        handle: Some(thread::spawn(move || popup(&file, &signal))),
    }
}

// Delay loading so Windows editions without the Media Feature Pack can
// still start RiftClips. Keep the system module loaded for the process lifetime.
type CreatePlayer = unsafe extern "system" fn(
    PCWSTR,
    BOOL,
    MFP_CREATION_OPTIONS,
    *mut std::ffi::c_void,
    HWND,
    *mut *mut std::ffi::c_void,
) -> HRESULT;

fn create_player(window: HWND, file: &Path) -> Result<IMFPMediaPlayer> {
    static CREATE: std::sync::OnceLock<Option<CreatePlayer>> = std::sync::OnceLock::new();
    // SAFETY: exact MFPCreateMediaPlayer ABI. The filename lives through
    // creation and the successful call transfers one COM reference.
    unsafe {
        let create = CREATE
            .get_or_init(|| {
                let module =
                    LoadLibraryExW(w!("mfplay.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                let proc = GetProcAddress(module, s!("MFPCreateMediaPlayer"))?;
                Some(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    CreatePlayer,
                >(proc))
            })
            .context("Media Foundation unavailable")?;
        let path = HSTRING::from(file.as_os_str());
        let mut raw = std::ptr::null_mut();
        create(
            PCWSTR(path.as_ptr()),
            true.into(),
            MFP_OPTION_NONE,
            std::ptr::null_mut(),
            window,
            &mut raw,
        )
        .ok()?;
        ensure!(!raw.is_null(), "Missing player");
        Ok(IMFPMediaPlayer::from_raw(raw))
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn popup(file: &Path, stop: &AtomicBool) -> Result<()> {
    ensure!(
        local(file)
            && file.is_file()
            && file
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("mkv") || x.eq_ignore_ascii_case("mp4")),
        "Invalid clip"
    );
    let _com = Apartment::enter()?;
    // SAFETY: this thread owns the window and pumps messages until playback
    // ends or the user closes it. Shut the player down before releasing COM.
    unsafe {
        let class = w!("RiftClipsPlayer");
        let instance = GetModuleHandleW(None)?.into();
        let descriptor = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        ensure!(RegisterClassW(&descriptor) != 0, "Cannot register player");
        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            w!(
                "RiftClips    |    Click or Space to pause / play    |    M to mute    |    Esc to close"
            ),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            580,
            None,
            None,
            Some(instance),
            None,
        );
        let result = (|| {
            let window = window?;
            let result = play_window(window, file, stop);
            if IsWindow(Some(window)).as_bool() {
                DestroyWindow(window)?;
            }
            result
        })();
        UnregisterClassW(class, Some(instance))?;
        result
    }
}

fn play_window(window: HWND, file: &Path, stop: &AtomicBool) -> Result<()> {
    // SAFETY: window belongs to this STA. The timer is destroyed with the window.
    unsafe {
        ensure!(
            SetTimer(Some(window), 1, 100, None) != 0,
            "Cannot start player timer"
        );
        let player = create_player(window, file)?;
        let result = (|| -> Result<()> {
            let mut msg = MSG::default();
            let mut size = RECT::default();
            let startup = std::time::Instant::now();
            while !stop.load(Ordering::Acquire) && IsWindow(Some(window)).as_bool() {
                let status = GetMessageW(&mut msg, None, 0, 0).0;
                ensure!(status >= 0, "Player window failed");
                if status == 0 || !IsWindow(Some(window)).as_bool() {
                    break;
                }
                if msg.hwnd == window {
                    let key = if msg.message == WM_KEYDOWN {
                        msg.wParam.0
                    } else {
                        0
                    };
                    if key == 27 || msg.message == WM_CLOSE {
                        break;
                    }
                    if key == 32 || msg.message == WM_LBUTTONUP {
                        match player.GetState()? {
                            MFP_MEDIAPLAYER_STATE_PLAYING => player.Pause()?,
                            MFP_MEDIAPLAYER_STATE_PAUSED | MFP_MEDIAPLAYER_STATE_STOPPED => {
                                player.Play()?
                            }
                            _ => {}
                        }
                    } else if key == 77 && size != RECT::default() {
                        player.SetMute(!player.GetMute()?.as_bool())?;
                    }
                    if msg.message == WM_TIMER {
                        let mut rect = RECT::default();
                        GetClientRect(window, &mut rect)?;
                        if rect != size && rect.right > 0 && rect.bottom > 0 {
                            if !matches!(
                                player.GetState()?,
                                MFP_MEDIAPLAYER_STATE_PLAYING | MFP_MEDIAPLAYER_STATE_PAUSED
                            ) {
                                ensure!(
                                    size != RECT::default() || startup.elapsed().as_secs() < 10,
                                    "Cannot load clip"
                                );
                                continue;
                            }
                            player.UpdateVideo().context("resize")?;
                            size = rect;
                        }
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            Ok(())
        })();
        player.Shutdown().context("shutdown")?;
        result
    }
}

#[test]
fn reject_remote_or_non_video_paths_before_playback() {
    let stop = AtomicBool::new(false);
    let file = tempfile::Builder::new().suffix(".txt").tempfile().unwrap();
    for path in [Path::new(r"\\server\share\clip.mkv"), file.path()] {
        assert_eq!(popup(path, &stop).unwrap_err().to_string(), "Invalid clip");
    }
}
