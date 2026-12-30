//! Native dialogs and local video playback. COM objects stay on their creating thread.
use crate::config::local;
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, LPARAM, RECT},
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

pub(super) fn browse(pattern: Option<&str>) -> Result<Option<PathBuf>> {
    let _com = Apartment::enter()?;
    // SAFETY: dialog, owner and filter strings live through the modal call.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options =
            dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT | FOS_PATHMUSTEXIST;
        let filter = pattern.map(HSTRING::from);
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
                && match pattern {
                    Some("*.png") =>
                        path.extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                            && path.is_file(),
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

// MFPlay can reset the position at EOF. Only a real end event should
// restart playback, never a pause or a scrub near the last frame.
#[windows_core::implement(IMFPMediaPlayerCallback)]
struct PlaybackEvents(Arc<AtomicBool>);

impl IMFPMediaPlayerCallback_Impl for PlaybackEvents_Impl {
    fn OnMediaPlayerEvent(&self, header: *const MFP_EVENT_HEADER) {
        // SAFETY: MFPlay supplies an aligned, initialized MFP_EVENT_HEADER
        // that remains readable for this callback. as_ref handles null. Only
        // the atomic flag escapes the call, never a reference to the event.
        if let Some(event) = unsafe { header.as_ref() }
            && event.eEventType == MFP_EVENT_TYPE_PLAYBACK_ENDED
            && event.hrEvent.is_ok()
        {
            self.0.store(true, Ordering::Relaxed);
        }
    }
}

fn create_player(window: HWND, file: &Path, ended: Arc<AtomicBool>) -> Result<IMFPMediaPlayer> {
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
        let callback: IMFPMediaPlayerCallback = PlaybackEvents(ended).into();
        let path = HSTRING::from(file.as_os_str());
        let mut raw = std::ptr::null_mut();
        create(
            PCWSTR(path.as_ptr()),
            true.into(),
            MFP_OPTION_NONE,
            callback.as_raw(),
            window,
            &mut raw,
        )
        .ok()?;
        ensure!(!raw.is_null(), "Missing player");
        Ok(IMFPMediaPlayer::from_raw(raw))
    }
}

pub(super) fn validate(file: &Path) -> Result<()> {
    ensure!(
        local(file)
            && file.is_file()
            && file
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("mkv") || x.eq_ignore_ascii_case("mp4")),
        "Invalid clip"
    );
    Ok(())
}

pub(super) const TITLE: &str = "RiftClips - Clip player";

// eframe does not expose handles for secondary viewports. Only consider
// windows created by this UI thread, never another instance of RiftClips.
fn thread_window(expected: &str) -> Result<HWND> {
    struct Search<'a> {
        expected: &'a str,
        hwnd: HWND,
    }
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        let mut title = [0; 64];
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            let len = GetWindowTextW(hwnd, &mut title);
            if title[..len as usize]
                .iter()
                .copied()
                .eq(search.expected.encode_utf16())
            {
                search.hwnd = hwnd;
                return false.into();
            }
        }
        true.into()
    }
    let mut search = Search {
        expected,
        hwnd: HWND::default(),
    };
    // SAFETY: enumeration is synchronous, so the output pointer stays valid.
    unsafe {
        let _ = EnumThreadWindows(
            windows_sys::Win32::System::Threading::GetCurrentThreadId(),
            Some(find),
            LPARAM(std::ptr::addr_of_mut!(search) as isize),
        );
    }
    ensure!(!search.hwnd.is_invalid(), "Missing window");
    Ok(search.hwnd)
}

// Hidden or minimized windows can stop repainting. Wake the native root
// before posting WM_CLOSE so eframe still runs its normal shutdown hooks.
pub(super) fn tray_action(quit: bool) -> Result<()> {
    let root = thread_window(crate::TITLE)?;
    // SAFETY: the root belongs to this thread. No pointers cross the message queue.
    unsafe {
        let show = if IsIconic(root).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        ShowWindowAsync(root, show).ok()?;
        if quit {
            PostMessageW(Some(root), WM_CLOSE, Default::default(), Default::default())?;
        } else {
            let _ = SetForegroundWindow(root);
        }
    }
    Ok(())
}

// During cross-thread synchronous resize messages COM rejects outgoing
// calls (RPC_E_CANTCALLOUT_ININPUTSYNCCALL). Resume on the next repaint.
pub(super) fn in_send_message() -> bool {
    // SAFETY: queries the current thread only.
    unsafe { InSendMessage().as_bool() }
}

pub(super) struct Video {
    player: IMFPMediaPlayer,
    ended: Arc<AtomicBool>,
    surface: HWND,
    bounds: RECT,
    started: std::time::Instant,
    _com: Apartment,
}

impl Video {
    pub fn open(file: &Path) -> Result<Self> {
        validate(file)?;
        let com = Apartment::enter()?;
        let parent = thread_window(TITLE)?;
        // SAFETY: the child belongs to this viewport. Disable its input so
        // the parent continues receiving video clicks and resize gestures.
        unsafe {
            let surface = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                Some(parent),
                None,
                None,
                None,
            )?;
            let ended = Arc::new(AtomicBool::new(false));
            let player = create_player(surface, file, ended.clone()).inspect_err(|_| {
                let _ = DestroyWindow(surface);
            })?;
            Ok(Self {
                player,
                ended,
                surface,
                bounds: RECT::default(),
                started: std::time::Instant::now(),
                _com: com,
            })
        }
    }

    pub fn take_ended(&self) -> bool {
        self.ended.swap(false, Ordering::Relaxed)
    }

    pub fn update(
        &mut self,
        rect: eframe::egui::Rect,
        scale: f32,
    ) -> Result<Option<super::player::Controls>> {
        let rect = rect * scale;
        let bounds = RECT {
            left: rect.left().round() as _,
            top: rect.top().round() as _,
            right: rect.right().round() as _,
            bottom: rect.bottom().round() as _,
        };
        // SAFETY: all calls stay on the viewport STA with a live surface.
        unsafe {
            let state = self.player.GetState()?;
            if !matches!(
                state,
                MFP_MEDIAPLAYER_STATE_PLAYING
                    | MFP_MEDIAPLAYER_STATE_PAUSED
                    | MFP_MEDIAPLAYER_STATE_STOPPED
            ) {
                ensure!(self.started.elapsed().as_secs() < 10, "Cannot load clip");
                return Ok(None);
            }
            if self.bounds != bounds && rect.is_positive() {
                // Media Foundation may accept only the audio track.
                let mut selected = BOOL::default();
                self.player
                    .GetMediaItem()?
                    .HasVideo(None, Some(&mut selected))?;
                ensure!(selected.as_bool(), "No playable video track");
                SetWindowPos(
                    self.surface,
                    None,
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                )?;
                self.player.UpdateVideo()?;
                self.bounds = bounds;
            }
            let seconds = |value: StructuredStorage::PROPVARIANT| {
                i64::try_from(&value).map(|ticks| ticks as f64 / 10_000_000.)
            };
            Ok(Some(super::player::Controls {
                rate: self.player.GetRate().unwrap_or(1.),
                step: false,
                playing: state == MFP_MEDIAPLAYER_STATE_PLAYING,
                position: self
                    .player
                    .GetPosition(&MFP_POSITIONTYPE_100NS)
                    .and_then(seconds)
                    .unwrap_or_default(),
                duration: self
                    .player
                    .GetDuration(&MFP_POSITIONTYPE_100NS)
                    .and_then(seconds)
                    .unwrap_or_default(),
                volume: self.player.GetVolume().ok(),
                muted: self.player.GetMute().is_ok_and(|v| v.as_bool()),
            }))
        }
    }

    pub fn apply(
        &self,
        before: &super::player::Controls,
        after: &super::player::Controls,
    ) -> Result<bool> {
        // SAFETY: commands are issued on the owning STA, in 100 ns units.
        unsafe {
            if after.position != before.position {
                let ticks = (after.position * 10_000_000.) as i64;
                self.player
                    .SetPosition(&MFP_POSITIONTYPE_100NS, &ticks.into())?;
            }
            if let Some(volume) = after.volume
                && after.volume != before.volume
            {
                self.player.SetVolume(volume)?;
            }
            if after.muted != before.muted {
                self.player.SetMute(after.muted)?;
            }
            if after.playing != before.playing {
                if after.playing {
                    self.player.Play()?;
                } else {
                    self.player.Pause()?;
                }
            }
            if after.rate != before.rate && self.player.SetRate(after.rate).is_err() {
                return Ok(false);
            }
            if after.step && !before.playing && self.player.FrameStep().is_err() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: shut down rendering before releasing the window and STA.
        unsafe {
            let _ = self.player.Shutdown();
            if IsWindow(Some(self.surface)).as_bool() {
                let _ = DestroyWindow(self.surface);
            }
        }
    }
}

#[test]
fn tray_quit_posts_close_to_hidden_root_only() -> Result<()> {
    // SAFETY: these hidden test windows and their queues are thread-local.
    unsafe {
        let window = |title: &str| {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                &HSTRING::from(title),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        };
        let root = window(crate::TITLE)?;
        let player = window(TITLE)?;
        let result = tray_action(true);
        let mut message = MSG::default();
        let closed = PeekMessageW(&mut message, None, WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool();
        DestroyWindow(player)?;
        DestroyWindow(root)?;
        result?;
        assert!(closed && message.hwnd == root);
    }
    Ok(())
}

#[test]
fn reject_remote_or_non_video_paths_before_playback() {
    let file = tempfile::Builder::new().suffix(".txt").tempfile().unwrap();
    for path in [Path::new(r"\\server\share\clip.mkv"), file.path()] {
        assert_eq!(validate(path).unwrap_err().to_string(), "Invalid clip");
    }
}
