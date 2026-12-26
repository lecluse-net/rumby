use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[cfg(feature = "desktop")]
mod http;
#[cfg(feature = "desktop")]
pub(crate) use http::{READ_BUDGET, not_found, transient_error};

use crate::{Process, Result};

const CONNECT_TIMEOUT: &str = "30";
pub(crate) const STREAM_IDLE_SECONDS: u64 = 120;

pub(crate) fn transient_curl_error(code: Option<i32>) -> bool {
    // Proxy/DNS/connect, HTTP/2, partial body, timeout, empty reply, send/receive.
    matches!(code, Some(5 | 6 | 7 | 16 | 18 | 28 | 52 | 55 | 56 | 92))
}

#[cfg(feature = "desktop")]
#[derive(Debug)]
pub struct EmbyHttpError(pub u16);

#[cfg(feature = "desktop")]
impl std::fmt::Display for EmbyHttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let detail = match self.0 {
            300..=399 => "le serveur redirige la requête. Saisis son adresse finale.",
            400 => {
                "Emby a refusé la requête. Vérifie notamment l’identifiant utilisateur s’il est renseigné."
            }
            401 => {
                "Emby a refusé le jeton. Utilise une clé API Emby ou un jeton de session valide."
            }
            403 => "accès à la bibliothèque refusé. Vérifie les droits du compte.",
            404 => "API ou ressource introuvable. Vérifie l’adresse du serveur.",
            500..=599 => "le serveur a rencontré une erreur.",
            _ => "le serveur a refusé la requête.",
        };
        write!(formatter, "HTTP {} · {detail}", self.0)
    }
}

#[cfg(feature = "desktop")]
impl std::error::Error for EmbyHttpError {}

pub enum Source {
    #[cfg(feature = "desktop")]
    Remote(String, String),
    Emby(String),
    File(PathBuf),
}

#[derive(Clone)]
pub struct Emby {
    pub base: String,
    pub token: String,
}

impl Source {
    pub fn emby(&self) -> Result<Emby> {
        let base = env::var("EMBY_URL").map_err(|_| "Renseigner EMBY_URL dans l’environnement.")?;
        let token =
            env::var("EMBY_TOKEN").map_err(|_| "Renseigner EMBY_TOKEN dans l’environnement.")?;
        Emby::new(base, token)
    }
}

pub fn valid_item_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

impl Emby {
    pub fn new(base: String, token: String) -> Result<Self> {
        let base = base.trim_end_matches('/').to_string();
        let origin = base
            .strip_prefix("http://")
            .or_else(|| base.strip_prefix("https://"));
        if origin.is_none_or(|rest| rest.split('/').next().unwrap_or_default().is_empty())
            || base.contains(['?', '#', '@'])
            || base.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("EMBY_URL doit contenir l’adresse HTTP(S) de l’API Emby.".into());
        }
        if token.is_empty() || token.bytes().any(|byte| !byte.is_ascii_graphic()) {
            return Err("EMBY_TOKEN est vide ou comporte des caractères invalides.".into());
        }

        Ok(Self { base, token })
    }

    pub fn audio_request(&self, id: &str) -> Result<Request> {
        if !valid_item_id(id) {
            return Err("Identifiant de piste Emby invalide.".into());
        }
        Ok(Request {
            url: format!("{}/Audio/{id}/stream?Static=true", self.base),
            header: Some(format!("X-Emby-Token: {}", self.token)),
        })
    }

    #[cfg(feature = "desktop")]
    pub fn get(&self, uri: &str, max_bytes: u64) -> Result<Vec<u8>> {
        self.api("GET", uri, max_bytes)
    }

    #[cfg(feature = "desktop")]
    pub fn api(&self, method: &str, uri: &str, max_bytes: u64) -> Result<Vec<u8>> {
        self.api_request(method, uri, None, max_bytes)
    }

    #[cfg(feature = "desktop")]
    pub fn post_json(
        &self,
        uri: &str,
        body: &serde_json::Value,
        max_bytes: u64,
    ) -> Result<Vec<u8>> {
        self.api_request("POST", uri, Some(body), max_bytes)
    }

    #[cfg(feature = "desktop")]
    fn api_request(
        &self,
        method: &str,
        uri: &str,
        body: Option<&serde_json::Value>,
        max_bytes: u64,
    ) -> Result<Vec<u8>> {
        let request = Request {
            url: format!("{}{uri}", self.base),
            header: Some(format!("X-Emby-Token: {}", self.token)),
        };
        // Keep request data on curl's stdin along with the authentication header.
        let config = if let Some(body) = body {
            format!(
                "header = \"Content-Type: application/json\"\ndata-binary = {}\n",
                serde_json::to_string(&body.to_string())?
            )
        } else if method == "POST" {
            "data = \"\"\n".into()
        } else {
            String::new()
        };
        request
            .server_bytes(method, &config, max_bytes)
            .map_err(|error| {
                if let Some(status) = http::error_status(error.as_ref()) {
                    return EmbyHttpError(status).into();
                }
                error
            })
    }
}

/// Only the local relay address and opaque item IDs reach command lines.
#[derive(Clone)]
pub struct Request {
    pub url: String,
    pub header: Option<String>,
}

impl Request {
    pub fn command(&self) -> Command {
        let mut curl = crate::platform::command("curl");
        curl.env_remove("EMBY_TOKEN")
            .args([
                "--disable",
                "--silent",
                "--fail",
                "--globoff",
                "--proto",
                "=http,https",
                "--connect-timeout",
                CONNECT_TIMEOUT,
                "--speed-limit",
                "1",
                "--speed-time",
                &STREAM_IDLE_SECONDS.to_string(),
                "--config",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        curl
    }

    pub fn start(&self, command: Command) -> io::Result<Process> {
        self.start_with_config(command, "")
    }

    fn start_with_config(&self, mut command: Command, config: &str) -> io::Result<Process> {
        let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        if self.url.chars().any(char::is_control)
            || self
                .header
                .as_ref()
                .is_some_and(|s| s.chars().any(char::is_control))
        {
            return Err(io::Error::other("Adresse ou authentification invalide."));
        }
        let mut child = Process::start(&mut command)?;
        let mut stdin = child.0.stdin.take().unwrap();
        writeln!(stdin, "url = \"{}\"", quote(&self.url))?;
        if let Some(header) = &self.header {
            writeln!(stdin, "header = \"{}\"", quote(header))?;
        }
        stdin.write_all(config.as_bytes())?;
        Ok(child)
    }
}
