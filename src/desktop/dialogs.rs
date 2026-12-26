use crate::desktop::i18n::{msg, tr};
use std::path::PathBuf;

use crate::Result;

#[cfg(all(unix, not(target_os = "macos")))]
pub use kde::{open_audio, open_playlist, save};
#[cfg(windows)]
pub use windows::{open_audio, open_playlist, save};

#[cfg(all(unix, not(target_os = "macos")))]
mod kde {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::process::Output;

    fn checked(output: std::io::Result<Output>) -> Result<Option<Vec<u8>>> {
        let output = output.map_err(|err| msg!("Impossible de lancer kdialog · {err}", [err]))?;
        match output.status.code() {
            Some(0) => Ok(Some(output.stdout)),
            Some(1) => Ok(None),
            _ => Err(msg!("La boîte de dialogue a échoué ({}).", [], output.status).into()),
        }
    }

    pub fn open_audio() -> Result<Vec<PathBuf>> {
        let output = crate::platform::command("kdialog")
            .args([
                "--getopenfilename",
                "",
                &format!("*|{}", tr("Tous les fichiers")),
                "--multiple",
                "--separate-output",
            ])
            .env_remove("EMBY_TOKEN")
            .output();
        Ok(checked(output)?
            .unwrap_or_default()
            .split(|&byte| byte == b'\n')
            .filter(|path| !path.is_empty())
            .map(|path| PathBuf::from(OsString::from_vec(path.to_vec())))
            .collect())
    }

    pub fn open_playlist() -> Result<Option<PathBuf>> {
        let output = crate::platform::command("kdialog")
            .args([
                "--title",
                tr("Importer un M3U…"),
                "--getopenfilename",
                "",
                "*.m3u *.m3u8|M3U (*.m3u *.m3u8)",
            ])
            .env_remove("EMBY_TOKEN")
            .output();
        Ok(checked(output)?.map(single_path))
    }

    fn single_path(bytes: Vec<u8>) -> PathBuf {
        let path = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        PathBuf::from(OsString::from_vec(path.to_vec()))
    }

    pub fn save(title: &str, filename: &str, extension: &str) -> Result<Option<PathBuf>> {
        let initial = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(filename);
        let output = crate::platform::command("kdialog")
            .args(["--title", title, "--getsavefilename"])
            .arg(initial)
            .arg(format!("*.{extension}|{extension} (*.{extension})"))
            .env_remove("EMBY_TOKEN")
            .output();
        Ok(checked(output)?.map(single_path))
    }
}

#[cfg(target_os = "macos")]
pub use macos::{choose_directory, open_audio, open_playlist, save};

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    // Arguments are passed separately so names are never evaluated as script.
    const PICKER: &str = r#"
    function run(args) {
        const app = Application.currentApplication();
        app.includeStandardAdditions = true;
        try {
            let paths;
            switch (args[0]) {
                case "open":
                    paths = app.chooseFile({multipleSelectionsAllowed:true, withPrompt:args[1]});
                    break;
                case "playlist":
                    paths = [app.chooseFile({withPrompt:args[1]})];
                    break;
                case "save":
                    paths = [app.chooseFileName({withPrompt:args[1], defaultName:args[2]})];
                    break;
                case "folder":
                    paths = [app.chooseFolder()];
                    break;
            }
            return JSON.stringify(paths.map(p => p.toString()));
        } catch (e) {
            if (e.errorNumber === -128) return "[]";
            throw e;
        }
    }"#;

    fn pick(args: &[&str]) -> Result<Vec<PathBuf>> {
        let out = crate::platform::command("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", PICKER])
            .args(args)
            .env_remove("EMBY_TOKEN")
            .output()?;
        if !out.status.success() {
            return Err(msg!("La boîte de dialogue a échoué ({}).", [], out.status).into());
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    pub fn open_audio() -> Result<Vec<PathBuf>> {
        pick(&["open", tr("Ouvrir des fichiers audio")])
    }

    pub fn open_playlist() -> Result<Option<PathBuf>> {
        Ok(pick(&["playlist", tr("Importer un M3U…")])?.pop())
    }

    pub fn save(title: &str, filename: &str, _: &str) -> Result<Option<PathBuf>> {
        Ok(pick(&["save", title, filename])?.pop())
    }

    pub fn choose_directory() -> Result<Option<PathBuf>> {
        Ok(pick(&["folder"])?.pop())
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{ffi::OsString, mem::size_of, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT,
        OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    pub fn open_audio() -> Result<Vec<PathBuf>> {
        dialog(tr("Ouvrir des fichiers audio"), "", "", false)
    }

    pub fn open_playlist() -> Result<Option<PathBuf>> {
        Ok(dialog(tr("Importer un M3U…"), "", "m3u", false)?.pop())
    }

    pub fn save(title: &str, filename: &str, extension: &str) -> Result<Option<PathBuf>> {
        Ok(dialog(title, filename, extension, true)?.into_iter().next())
    }

    fn dialog(title: &str, initial: &str, extension: &str, save: bool) -> Result<Vec<PathBuf>> {
        let title: Vec<_> = title.encode_utf16().chain([0]).collect();
        let extension_wide: Vec<_> = extension.encode_utf16().chain([0]).collect();
        let filter: Vec<_> = if save {
            format!("{extension}\0*.{extension}\0\0")
        } else if extension == "m3u" {
            "M3U\0*.m3u;*.m3u8\0\0".into()
        } else {
            format!("{}\0*.*\0\0", tr("Tous les fichiers"))
        }
        .encode_utf16()
        .collect();
        let mut buffer = vec![0u16; 65_536];
        for (slot, value) in buffer.iter_mut().zip(initial.encode_utf16()) {
            *slot = value;
        }
        let mut data = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            lpstrFile: buffer.as_mut_ptr(),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: title.as_ptr(),
            lpstrDefExt: extension_wide.as_ptr(),
            lpstrFilter: filter.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | OFN_HIDEREADONLY
                | if save {
                    OFN_OVERWRITEPROMPT
                } else if extension.is_empty() {
                    OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST
                } else {
                    OFN_FILEMUSTEXIST
                },
            ..Default::default()
        };
        let accepted = unsafe {
            if save {
                GetSaveFileNameW(&mut data)
            } else {
                GetOpenFileNameW(&mut data)
            }
        };
        if accepted == 0 {
            let error = unsafe { CommDlgExtendedError() };
            return if error == 0 {
                Ok(Vec::new())
            } else {
                Err(msg!(
                    "La boîte de dialogue a échoué ({}).",
                    [],
                    format_args!("{error:#x}")
                )
                .into())
            };
        }
        let mut names = buffer
            .split(|&unit| unit == 0)
            .take_while(|part| !part.is_empty())
            .map(OsString::from_wide);
        let root = PathBuf::from(
            names
                .next()
                .ok_or(tr("Windows n’a renvoyé aucun chemin."))?,
        );
        let items: Vec<_> = names.map(|name| root.join(name)).collect();
        Ok(if items.is_empty() { vec![root] } else { items })
    }
}
