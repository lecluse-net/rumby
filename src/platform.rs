use std::process::Command;

pub fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = resolve_command(program);
    #[cfg(all(feature = "desktop", unix))]
    crate::desktop::shutdown::tool(&mut command);
    command
}

fn resolve_command(program: &str) -> Command {
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        if matches!(program, "ffmpeg" | "ffprobe") {
            if let Ok(exe) = std::env::current_exe()
                && let Some(bin) = exe.parent()
                && bin.join(program).is_file()
            {
                return Command::new(bin.join(program));
            }
            // Finder does not inherit the user's interactive shell PATH.
            for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
                let path = std::path::Path::new(dir).join(program);
                if path.is_file() {
                    return Command::new(path);
                }
            }
        }
        Command::new(program)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|path| {
                path.parent()
                    .map(|dir| dir.join("tools").join(format!("{program}.exe")))
            })
            .filter(|path| path.is_file());
        let system_curl = (program == "curl")
            .then(|| std::env::var_os("SystemRoot"))
            .flatten()
            .map(|root| std::path::PathBuf::from(root).join("System32/curl.exe"))
            .filter(|path| path.is_file());
        let mut command = Command::new(bundled.or(system_curl).unwrap_or_else(|| program.into()));
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        command
    }
}

#[cfg(feature = "desktop")]
pub use desktop_paths::*;

#[cfg(feature = "desktop")]
mod desktop_paths {
    #[cfg(unix)]
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::{
        env,
        fs::{DirBuilder, OpenOptions},
        io,
        path::{Path, PathBuf},
    };

    pub fn private_directory(path: &Path) -> io::Result<()> {
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        builder.mode(0o700);
        builder.recursive(true).create(path)
    }

    pub fn private_file() -> OpenOptions {
        #[cfg(unix)]
        {
            let mut options = OpenOptions::new();
            options.mode(0o600);
            options
        }
        #[cfg(windows)]
        {
            OpenOptions::new()
        }
    }

    fn absolute_env(key: &str) -> Option<PathBuf> {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }

    pub fn config_root() -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            absolute_env("HOME").map(|home| home.join("Library/Application Support"))
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            absolute_env("XDG_CONFIG_HOME")
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        }
        #[cfg(windows)]
        {
            absolute_env("APPDATA")
        }
    }

    pub fn cache_root() -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            absolute_env("HOME").map(|home| home.join("Library/Caches"))
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            absolute_env("XDG_CACHE_HOME")
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        }
        #[cfg(windows)]
        {
            absolute_env("LOCALAPPDATA")
        }
    }
}

#[cfg(windows)]
pub fn attach_parent_console() {
    // Inherited pipes must remain in place for MCP and the playback subprocess.
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
        if stdout.is_null() || stdout == INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
