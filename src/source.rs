use std::env;
#[cfg(feature = "desktop")]
use std::fs::File;
#[cfg(feature = "desktop")]
use std::io::Read;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::{Process, Result};

#[cfg(feature = "desktop")]
const CONNECT_TIMEOUT: &str = "5";
const READ_CONNECT_TIMEOUT: &str = "15";
#[cfg(feature = "desktop")]
const API_READ_TIMEOUT: &str = "90";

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

#[cfg(feature = "desktop")]
pub struct Input {
    pub reader: Box<dyn Read + Send>,
    _download: Option<Process>,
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

    #[cfg(feature = "desktop")]
    pub fn open(&self) -> Result<Input> {
        match self {
            #[cfg(feature = "desktop")]
            Self::Remote(source, id) => crate::desktop::sources::resolve(source, id)?.open(),
            Self::File(path) => Ok(Input {
                reader: Box::new(File::open(path).map_err(|err| {
                    io::Error::new(err.kind(), format!("{} ({err})", path.display()))
                })?),
                _download: None,
            }),
            Self::Emby(id) => self.emby()?.open(id),
        }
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

    #[cfg(feature = "desktop")]
    pub fn open(&self, id: &str) -> Result<Input> {
        if !valid_item_id(id) {
            return Err("Identifiant de piste Emby invalide.".into());
        }
        let mut command = self.command(&format!("/Audio/{id}/stream?Static=true"));
        command.arg("--show-error");
        let mut download = self.request(command)?;
        Ok(Input {
            reader: Box::new(download.0.stdout.take().unwrap()),
            _download: Some(download),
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
        let mut response = Process::start(&mut self.api_command(method, uri))?;
        {
            let mut input = response.0.stdin.take().unwrap();
            // Curl config quoting keeps both authentication and request data off the command line.
            writeln!(
                input,
                "header = {}",
                serde_json::to_string(&format!("X-Emby-Token: {}", self.token))?
            )?;
            if let Some(body) = body {
                writeln!(input, "header = \"Content-Type: application/json\"")?;
                writeln!(
                    input,
                    "data-binary = {}",
                    serde_json::to_string(&body.to_string())?
                )?;
            } else if method == "POST" {
                writeln!(input, "data = \"\"")?;
            }
        }
        let mut data = Vec::new();
        response
            .0
            .stdout
            .take()
            .unwrap()
            .take(max_bytes + 5)
            .read_to_end(&mut data)?;
        if data.len() as u64 > max_bytes + 4 {
            return Err("Réponse Emby trop volumineuse.".into());
        }

        let status = response.0.wait()?;
        let code = data
            .len()
            .checked_sub(4)
            .filter(|&start| data[start] == b'\n')
            .and_then(|start| {
                let code = std::str::from_utf8(&data[start + 1..])
                    .ok()?
                    .parse::<u16>()
                    .ok()?;
                data.truncate(start);
                Some(code)
            });
        if let Some(code @ 300..=599) = code {
            return Err(EmbyHttpError(code).into());
        }
        if status.code() == Some(28) {
            return Err("Délai d’attente Emby dépassé. Le serveur peut être occupé par une mise à jour de la bibliothèque.".into());
        }
        if !status.success() || !matches!(code, Some(200..=299)) {
            let detail = match status.code() {
                Some(5 | 6) => "nom du serveur introuvable",
                Some(7) => "impossible de joindre le serveur à cette adresse",
                Some(35 | 60) => "échec de la connexion HTTPS. Vérifie le certificat du serveur",
                _ => "aucune réponse HTTP exploitable",
            };
            return Err(format!("Connexion Emby impossible · {detail} ({status}).").into());
        }
        Ok(data)
    }

    #[cfg(feature = "desktop")]
    fn api_command(&self, method: &str, uri: &str) -> Command {
        let (connect_timeout, total_timeout) = if method == "GET" {
            (READ_CONNECT_TIMEOUT, API_READ_TIMEOUT)
        } else {
            (CONNECT_TIMEOUT, "12")
        };
        let mut command = self.curl(uri, connect_timeout);
        command.args([
            "--request",
            method,
            "--max-time",
            total_timeout,
            "--write-out",
            "\n%{http_code}",
            "--config",
            "-",
        ]);
        command
    }

    #[cfg(feature = "desktop")]
    fn command(&self, uri: &str) -> Command {
        let mut curl = self.curl(uri, CONNECT_TIMEOUT);
        curl.args(["--speed-limit", "1", "--speed-time", "15", "--header", "@-"]);
        curl
    }

    #[cfg(feature = "desktop")]
    fn curl(&self, uri: &str, connect_timeout: &str) -> Command {
        let url = format!("{}{uri}", self.base);
        let mut curl = crate::platform::command("curl");
        curl.env_remove("EMBY_TOKEN")
            .args([
                "--disable",
                "--silent",
                "--fail",
                "--globoff",
                "--proto",
                "=http,https",
                "--location",
                "--max-redirs",
                "0",
                "--connect-timeout",
                connect_timeout,
                "--url",
                &url,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        curl
    }

    #[cfg(feature = "desktop")]
    pub fn request(&self, mut command: Command) -> io::Result<Process> {
        let mut response = Process::start(&mut command)?;
        // Provide the header on stdin so the token stays out of the command line.
        writeln!(
            response.0.stdin.take().unwrap(),
            "X-Emby-Token: {}",
            self.token
        )?;
        Ok(response)
    }
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use super::*;

    #[test]
    fn emby_reads_allow_a_slow_first_response() {
        let emby = Emby::new("https://emby.example".into(), "fixture".into()).unwrap();
        let read = emby.api_command("GET", "/Items");
        let args = read
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect::<Vec<_>>();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--connect-timeout", "15"])
        );
        assert!(args.windows(2).any(|pair| pair == ["--max-time", "90"]));
        assert!(!args.contains(&"--speed-time"));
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
                READ_CONNECT_TIMEOUT,
                "--speed-limit",
                "1",
                "--speed-time",
                "45",
                "--config",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        curl
    }

    pub fn start(&self, mut command: Command) -> io::Result<Process> {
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
        Ok(child)
    }

    #[cfg(feature = "desktop")]
    pub fn open(&self) -> Result<Input> {
        let mut download = self.start(self.command())?;
        Ok(Input {
            reader: Box::new(download.0.stdout.take().unwrap()),
            _download: Some(download),
        })
    }

    #[cfg(feature = "desktop")]
    pub fn json(&self) -> Result<serde_json::Value> {
        let mut command = self.command();
        command.args([
            "--max-time",
            "90",
            "--header",
            "Accept: application/json",
            "--write-out",
            "\n%{http_code}",
        ]);
        let mut child = self.start(command)?;
        let mut bytes = Vec::new();
        const LIMIT: u64 = 32 * 1024 * 1024;
        child
            .0
            .stdout
            .take()
            .unwrap()
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err("Réponse trop volumineuse.".into());
        }
        let status = child.0.wait()?;
        let (body, code) = bytes.split_at(bytes.len().saturating_sub(3));
        if !status.success() || !code.starts_with(b"2") {
            return Err(format!(
                "Connexion impossible (HTTP {}, {status}).",
                String::from_utf8_lossy(code)
            )
            .into());
        }
        serde_json::from_slice(body)
            .map_err(|_| "Réponse JSON invalide. Vérifier l’adresse du serveur.".into())
    }
}
