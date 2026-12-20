use crate::desktop::i18n::{msg, tr};
use std::env;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::dialogs;
use super::preferences::{save_json, write_atomic};
use crate::Result;

const SKILL: &str = include_str!("../../skills/rumby/SKILL.md");

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Configuration,
    Skill,
}

#[derive(Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Choosing,
    Saved(PathBuf),
    Failed(String),
}

impl Kind {
    pub(super) fn export(self) -> Result<Option<PathBuf>> {
        let (title, filename, extension) = match self {
            Self::Configuration => (
                tr("Enregistrer la configuration MCP Rumby"),
                "rumby.mcp.json",
                "json",
            ),
            Self::Skill => (tr("Télécharger le skill Rumby"), "rumby.md", "md"),
        };
        let Some(path) = dialogs::save(title, filename, extension)? else {
            return Ok(None);
        };
        if !path.is_absolute()
            || !path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        {
            return Err(msg!(
                "Choisis un fichier se terminant par .{extension}.",
                [extension]
            )
            .into());
        }

        match self {
            Self::Configuration => save_json(&path, &configuration(&relay_executable()?)?, true)?,
            Self::Skill => write_atomic(&path, |writer| {
                writer.write_all(SKILL.as_bytes())?;
                Ok(())
            })?,
        }
        Ok(Some(path))
    }
}

fn relay_executable() -> Result<PathBuf> {
    let current = env::current_exe()?;
    if current.is_file() {
        return Ok(current);
    }
    // Linux appends this marker when a build replaces the running executable.
    #[cfg(unix)]
    if let Some(bytes) = current.as_os_str().as_bytes().strip_suffix(b" (deleted)") {
        let replacement = PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec()));
        if replacement.is_file() {
            return Ok(replacement);
        }
    }
    Err(tr("Impossible de localiser le binaire Rumby pour la configuration MCP.").into())
}

fn configuration(executable: &Path) -> Result<Value> {
    let executable = executable
        .to_str()
        .ok_or(tr("Le chemin du binaire Rumby doit être en UTF-8."))?;
    Ok(json!({
        "mcpServers": {
            "rumby": {
                "command": executable,
                "args": ["mcp"]
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_is_importable_and_does_not_include_credentials() {
        let executable = Path::new("/home/demo/Outils audio/rumby");
        let config = configuration(executable).unwrap();
        assert_eq!(
            config,
            json!({
                "mcpServers": {
                    "rumby": {
                        "command": "/home/demo/Outils audio/rumby",
                        "args": ["mcp"]
                    }
                }
            })
        );
    }
}
