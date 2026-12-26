//! The native close path must not depend on the desktop mutex, IO or destructors.
pub(super) fn exit() -> ! {
    #[cfg(unix)]
    unsafe {
        libc::_exit(0)
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 0);
        std::process::exit(0)
    }
}

pub(super) fn closing(input: &eframe::egui::RawInput) -> bool {
    input.viewport_id == eframe::egui::ViewportId::ROOT && input.viewport().close_requested()
}

#[test]
fn only_root_close_ends_the_process() {
    use eframe::egui::{RawInput, ViewportEvent, ViewportId};
    let mut input = RawInput::default();
    assert!(!closing(&input));
    input
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    assert!(closing(&input));
    input.viewport_id = ViewportId::from_hash_of("rumby-settings");
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    assert!(!closing(&input));
}

#[cfg(unix)]
mod unix {
    use std::io::{self, Read};
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;

    // Keep an isolated group for short-lived tools (curl, FFmpeg, dialogs).
    // Only the GUI owns the write end. Even an uncatchable parent death closes
    // it, without a signal handler, polling timer or list of potentially stale PIDs.
    static TOOLS: OnceLock<(std::process::Child, UnixStream)> = OnceLock::new();

    pub(crate) fn init() -> io::Result<()> {
        let (owner, watch) = UnixStream::pair()?;
        let guard = Command::new(std::env::current_exe()?)
            .arg("--rumby-tool-group")
            .process_group(0)
            .stdin(OwnedFd::from(watch))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        TOOLS
            .set((guard, owner))
            .expect("desktop already initialized");
        Ok(())
    }

    pub(crate) fn tool(command: &mut Command) {
        if let Some((guard, _)) = TOOLS.get() {
            command.process_group(guard.id() as libc::pid_t);
        }
    }

    pub(crate) fn guard_tools() -> io::Result<()> {
        check_group(libc::S_IFSOCK)?;
        let _ = io::stdin().read_exact(&mut [0]);
        stop_group()
    }

    fn check_group(kind: libc::mode_t) -> io::Result<()> {
        // Never signal the invoking shell's group when run from a terminal.
        let mut info = std::mem::MaybeUninit::uninit();
        if unsafe {
            libc::getpgrp() != libc::getpid()
                || libc::fstat(0, info.as_mut_ptr()) != 0
                || info.assume_init().st_mode & libc::S_IFMT != kind
        } {
            return Err(io::Error::other("Expected a private Rumby process group"));
        }
        Ok(())
    }

    fn stop_group() -> ! {
        unsafe {
            libc::kill(0, libc::SIGKILL);
            libc::_exit(0)
        }
    }

    // The player has a separate group so changing tracks can stop its decoder
    // independently. Watch the control pipe even during probing or buffering.
    pub(crate) fn watch_player() -> io::Result<()> {
        check_group(libc::S_IFIFO)?;
        std::thread::Builder::new()
            .name("rumby-parent".into())
            .spawn(|| {
                let mut pipe = libc::pollfd {
                    fd: 0,
                    events: 0,
                    revents: 0,
                };
                // HUP is always reported, even with no requested events. Never
                // consume the ready byte or the gapless playback instructions.
                loop {
                    if unsafe { libc::poll(&mut pipe, 1, -1) } > 0 {
                        stop_group();
                    }
                    if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                        return;
                    }
                }
            })?;
        Ok(())
    }
}

#[cfg(unix)]
pub(crate) use unix::*;

#[cfg(windows)]
pub(super) fn init() -> std::io::Result<()> {
    // All tools inherit this job. The player also has a nested job per track.
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::{
        JobObjects::AssignProcessToJobObject, Threading::GetCurrentProcess,
    };
    let job = super::playback::Job::new()?;
    if unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), GetCurrentProcess()) } != 0 {
        // The OS closes this non-inheritable handle when the GUI dies.
        std::mem::forget(job);
    }
    Ok(())
}
