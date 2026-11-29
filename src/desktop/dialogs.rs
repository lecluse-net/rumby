use std::path::PathBuf;

use crate::Result;

#[cfg(unix)]
pub use kde::{open_audio, save};
#[cfg(windows)]
pub use windows::{open_audio, save};

#[cfg(unix)]
mod kde {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::process::{Command, Output};

    fn checked(output: std::io::Result<Output>) -> Result<Option<Vec<u8>>> {
        let output = output.map_err(|err| format!("Impossible de lancer kdialog · {err}"))?;
        match output.status.code() {
            Some(0) => Ok(Some(output.stdout)),
            Some(1) => Ok(None),
            _ => Err(format!("La boîte de dialogue a échoué ({}).", output.status).into()),
        }
    }

    pub fn open_audio() -> Result<Vec<PathBuf>> {
        let output = Command::new("kdialog")
            .args([
                "--getopenfilename",
                "",
                "*|Tous les fichiers",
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

    pub fn save(title: &str, filename: &str, extension: &str) -> Result<Option<PathBuf>> {
        let initial = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(filename);
        let output = Command::new("kdialog")
            .args(["--title", title, "--getsavefilename"])
            .arg(initial)
            .arg(format!("*.{extension}|Fichier {extension} (*.{extension})"))
            .env_remove("EMBY_TOKEN")
            .output();
        Ok(checked(output)?.map(|bytes| {
            let path = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
            PathBuf::from(OsString::from_vec(path.to_vec()))
        }))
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
        dialog("Ouvrir des fichiers audio", "", "", false)
    }

    pub fn save(title: &str, filename: &str, extension: &str) -> Result<Option<PathBuf>> {
        Ok(dialog(title, filename, extension, true)?.into_iter().next())
    }

    fn dialog(title: &str, initial: &str, extension: &str, save: bool) -> Result<Vec<PathBuf>> {
        let title: Vec<_> = title.encode_utf16().chain([0]).collect();
        let extension_wide: Vec<_> = extension.encode_utf16().chain([0]).collect();
        let filter: Vec<_> = if save {
            format!("Fichier {extension}\0*.{extension}\0\0")
        } else {
            "Tous les fichiers\0*.*\0\0".into()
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
                } else {
                    OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST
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
                Err(format!("La boîte de dialogue Windows a échoué ({error:#x}).").into())
            };
        }
        let mut names = buffer
            .split(|&unit| unit == 0)
            .take_while(|part| !part.is_empty())
            .map(OsString::from_wide);
        let root = PathBuf::from(names.next().ok_or("Windows n’a renvoyé aucun chemin.")?);
        let items: Vec<_> = names.map(|name| root.join(name)).collect();
        Ok(if items.is_empty() { vec![root] } else { items })
    }
}
