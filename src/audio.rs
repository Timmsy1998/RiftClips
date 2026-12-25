//! Windows process loopback. The exact window owner supplies both streams.
use anyhow::{Context, Result, ensure};
use std::{io::Write, process::ChildStdin};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible},
};

#[derive(Clone, Copy)]
pub struct Game {
    pub hwnd: usize,
    pid: u32,
}
impl Game {
    fn current(self) -> bool {
        let mut pid = 0;
        // The OS validates the opaque window handle on each query.
        unsafe { GetWindowThreadProcessId(self.hwnd as HWND, &mut pid) };
        pid == self.pid
    }
    pub fn find() -> Result<Self> {
        unsafe extern "system" fn visit(hwnd: HWND, state: isize) -> i32 {
            // EnumWindows calls synchronously. state points to the caller's live Option.
            unsafe {
                if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                    return 1;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if handle.is_null() {
                    return 1;
                }
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
                CloseHandle(handle);
                if ok != 0
                    && String::from_utf16_lossy(&buf[..len as usize])
                        .rsplit('\\')
                        .next()
                        .is_some_and(|name| name.eq_ignore_ascii_case("League of Legends.exe"))
                {
                    *(state as *mut Option<Game>) = Some(Game {
                        hwnd: hwnd as usize,
                        pid,
                    });
                    return 0;
                }
            }
            1
        }
        let mut found: Option<Game> = None;
        unsafe { EnumWindows(Some(visit), std::ptr::addr_of_mut!(found) as isize) };
        found.context("Waiting for a visible League game window")
    }

    pub fn stream(self, pipe: ChildStdin) -> Result<()> {
        wasapi::initialize_mta().ok()?;
        let result = self.capture(pipe);
        // All COM objects have been dropped on this worker.
        unsafe { wasapi::deinitialize() };
        result
    }
    fn capture(self, mut pipe: ChildStdin) -> Result<()> {
        ensure!(self.current(), "Game closed");
        let mut client = AudioClient::new_application_loopback_client(self.pid, true)?;
        let format = WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None);
        client.initialize_client(
            &format,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 0,
            },
            None,
        )?;
        let event = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;
        let mut data = vec![0; 48000 * 8 / 4];
        client.start_stream()?;
        loop {
            event.wait_for_event(1500)?;
            ensure!(self.current(), "Game closed");
            while capture.get_next_packet_size()?.unwrap_or_default() > 0 {
                let (frames, _) = capture.read_from_device(&mut data)?;
                if frames == 0 {
                    break;
                }
                pipe.write_all(&data[..frames as usize * 8])?;
            }
        }
    }
}
