//! Buffered HTTP transfers. Live audio uses the same connection and idle
//! limits, but FFmpeg handles retries by byte range through the media relay.
use super::{EmbyHttpError, Request, transient_curl_error};
use crate::{Process, Result};
use std::io::{self, Read};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(crate) const READ_BUDGET: Duration = Duration::from_secs(300);
const WRITE_BUDGET: Duration = Duration::from_secs(90);
const CHECK_INTERVAL: Duration = Duration::from_millis(100);
type Check<'a> = &'a dyn Fn() -> Result<()>;

pub(super) fn error_status(error: &(dyn std::error::Error + 'static)) -> Option<u16> {
    let code = error.downcast_ref::<TransferError>()?.http;
    (300..=599).contains(&code).then_some(code)
}

pub(crate) fn not_found(error: &(dyn std::error::Error + 'static)) -> bool {
    error_status(error) == Some(404)
}

fn transient_status(code: u16) -> bool {
    matches!(code, 408 | 429 | 500 | 502 | 503 | 504)
}

#[derive(Debug)]
struct TransferError {
    http: u16,
    status: std::process::ExitStatus,
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.http >= 300 {
            return write!(f, "Connexion impossible (HTTP {}).", self.http);
        }
        let detail = match self.status.code() {
            Some(5 | 6) => "nom du serveur introuvable",
            Some(7) => "impossible de joindre le serveur à cette adresse",
            Some(28) => "délai d’attente dépassé",
            Some(35 | 60) => "échec de la connexion HTTPS. Vérifie le certificat du serveur",
            Some(18 | 52 | 55 | 56) => "réponse interrompue",
            _ => "aucune réponse HTTP exploitable",
        };
        write!(f, "Connexion impossible · {detail} ({}).", self.status)
    }
}

impl std::error::Error for TransferError {}

pub(crate) fn transient_error(error: &(dyn std::error::Error + 'static)) -> bool {
    if let Some(error) = error.downcast_ref::<EmbyHttpError>() {
        return transient_status(error.0);
    }
    error.downcast_ref::<TransferError>().is_some_and(|err| {
        if err.http >= 300 {
            transient_status(err.http)
        } else {
            transient_curl_error(err.status.code())
        }
    })
}

impl Request {
    pub fn json(&self) -> Result<serde_json::Value> {
        let bytes = self.server_bytes(
            "GET",
            "header = \"Accept: application/json\"\n",
            32 * 1024 * 1024,
        )?;
        serde_json::from_slice(&bytes)
            .map_err(|_| "Réponse JSON invalide. Vérifier l’adresse du serveur.".into())
    }

    pub fn cover(&self) -> Result<Vec<u8>> {
        self.server_bytes("GET", "", 8 * 1024 * 1024)
    }

    pub(super) fn server_bytes(
        &self,
        method: &str,
        config: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>> {
        let budget = if method == "GET" {
            READ_BUDGET
        } else {
            WRITE_BUDGET
        };
        self.transfer(method, config, max_bytes, budget, None)
    }

    pub(crate) fn lookup(&self, max_bytes: u64, check: Check<'_>) -> Result<Vec<u8>> {
        self.transfer("GET", "", max_bytes, READ_BUDGET, Some(check))
    }

    // Only public downloads follow redirects. Never forward a server's authentication.
    pub(crate) fn download_https(
        url: &str,
        max_bytes: u64,
        budget: Duration,
        check: Check<'_>,
    ) -> Result<Vec<u8>> {
        let request = Self {
            url: url.into(),
            header: None,
        };
        let config = "proto = \"=https\"\nlocation\nmax-redirs = 4\nproto-redir = \"=https\"\n";
        request.transfer("GET", config, max_bytes, budget, Some(check))
    }

    fn transfer(
        &self,
        method: &str,
        config: &str,
        max_bytes: u64,
        budget: Duration,
        check: Option<Check<'_>>,
    ) -> Result<Vec<u8>> {
        let started = Instant::now();
        // Even a retry must respect the one-request-per-second lookup limit.
        let mut delays = [1100, 2200, 4400].into_iter();
        loop {
            if let Some(check) = check {
                check()?;
            }
            let remaining = budget
                .as_secs()
                .saturating_sub(started.elapsed().as_secs())
                .max(1);
            let command = self.server_command(method, remaining);
            // Each attempt gets a separate buffer. curl --retry on a pipe can append
            // the next response to bytes already delivered by a failed transfer.
            let child = self.start_with_config(command, config)?;
            let result = read_response(child, max_bytes, check);
            let Err(error) = &result else { return result };
            // Do not replay a write whose response may have been lost.
            if method != "GET" || !transient_error(error.as_ref()) {
                return result;
            }
            let Some(delay) = delays.next().map(Duration::from_millis) else {
                return result;
            };
            if started.elapsed() + delay >= budget {
                return result;
            }
            let until = Instant::now() + delay;
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                if let Some(check) = check {
                    check()?;
                    std::thread::sleep(left.min(CHECK_INTERVAL));
                } else {
                    std::thread::sleep(left);
                }
            }
        }
    }

    fn server_command(&self, method: &str, seconds: u64) -> Command {
        let mut command = self.command();
        command.args([
            "--request",
            method,
            "--compressed",
            "--max-time",
            &seconds.to_string(),
            "--write-out",
            "\n%{http_code}",
        ]);
        command
    }
}

fn read_response(mut child: Process, max_bytes: u64, check: Option<Check<'_>>) -> Result<Vec<u8>> {
    let output = child.0.stdout.take().unwrap();
    let read = move || -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        output.take(max_bytes + 5).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let mut bytes = if let Some(check) = check {
        // The pipe can block even before the first byte. Keep Cancel responsive
        // by terminating curl, which also wakes the scoped reader.
        std::thread::scope(|scope| -> Result<Vec<u8>> {
            let (send, receive) = mpsc::channel();
            scope.spawn(move || {
                let _ = send.send(read());
            });
            loop {
                match receive.recv_timeout(CHECK_INTERVAL) {
                    Ok(bytes) => return Ok(bytes?),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(io::Error::from(io::ErrorKind::BrokenPipe).into());
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Err(error) = check() {
                            let _ = child.0.kill();
                            return Err(error);
                        }
                    }
                }
            }
        })?
    } else {
        read()?
    };
    if bytes.len() as u64 > max_bytes + 4 {
        return Err("Réponse trop volumineuse.".into());
    }
    let status = child.0.wait()?;
    let split = bytes.len().saturating_sub(4);
    let http = bytes[split..]
        .strip_prefix(b"\n")
        .and_then(|code| std::str::from_utf8(code).ok()?.parse::<u16>().ok())
        .unwrap_or_default();
    if !status.success() || !(200..=299).contains(&http) {
        return Err(TransferError { http, status }.into());
    }
    bytes.truncate(split);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Emby;
    use std::io::Write;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn slow_servers_have_time_to_connect_and_stream_without_a_total_playback_deadline() {
        let request = Emby::new("https://emby.example".into(), "fixture".into())
            .unwrap()
            .audio_request("song")
            .unwrap();
        let command = request.command();
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--connect-timeout", "30"])
        );
        assert!(args.windows(2).any(|pair| pair == ["--speed-time", "120"]));
        assert!(!args.contains(&"--max-time"));
        assert!(!args.contains(&"--retry"));
    }

    fn with_replies(replies: &[(&str, &[u8])], run: impl FnOnce(Emby)) {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let server = Emby::new(
            format!("http://{}", socket.local_addr().unwrap()),
            "fixture".into(),
        )
        .unwrap();
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                for (method, reply) in replies {
                    let start = Instant::now();
                    let mut stream = loop {
                        match socket.accept() {
                            Ok((stream, _)) => break stream,
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                                assert!(
                                    start.elapsed() < Duration::from_secs(8),
                                    "missing {method}"
                                );
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            Err(e) => panic!("{e}"),
                        }
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut lines = BufReader::new(&stream).lines();
                    assert_eq!(
                        lines.next().unwrap().unwrap().split_whitespace().next(),
                        Some(*method)
                    );
                    let headers: Vec<_> = lines
                        .map_while(|line| line.ok())
                        .take_while(|line| !line.is_empty())
                        .collect();
                    assert!(
                        headers
                            .iter()
                            .any(|h| h.eq_ignore_ascii_case("X-Emby-Token: fixture"))
                    );
                    stream.write_all(reply).unwrap();
                }
            });
            run(server);
            worker.join().unwrap();
        });
    }

    #[test]
    #[ignore = "exercises the former 90-second server deadline with real curl"]
    fn a_slow_first_response_does_not_restart_the_request() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Emby::new(
            format!("http://{}", socket.local_addr().unwrap()),
            "fixture".into(),
        )
        .unwrap();
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                for line in BufReader::new(&stream).lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_secs(95));
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                    .unwrap();
            });
            assert_eq!(server.get("/Items", 2).unwrap(), b"{}");
            worker.join().unwrap();
        });
    }

    #[test]
    fn reads_discard_partial_bytes_and_retry_temporary_errors() {
        with_replies(
            &[
                ("GET", b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\nbad"),
                ("GET", b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n"),
                ("GET", b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ngood"),
                ("GET", b""),
                ("GET", b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"),
            ],
            |server| {
                assert_eq!(server.get("/Items", 4).unwrap(), b"good");
                assert_eq!(
                    server.audio_request("test").unwrap().json().unwrap(),
                    serde_json::json!({})
                );
            },
        );
    }

    #[test]
    fn cancelling_a_lookup_interrupts_a_silent_server() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let request = Request {
            url: format!("http://{}/lookup", socket.local_addr().unwrap()),
            header: None,
        };
        let start = Instant::now();
        let client = std::cell::RefCell::new(None);
        let error = request
            .lookup(4096, &|| {
                if let Ok((stream, _)) = socket.accept() {
                    client.replace(Some(stream));
                    return Err("cancel".into());
                }
                if start.elapsed() > Duration::from_secs(3) {
                    return Err("no connection".into());
                }
                Ok(())
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "cancel");
        assert!(start.elapsed() < Duration::from_secs(3));
        let mut client = client.into_inner().unwrap();
        client.set_nonblocking(false).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut sent = Vec::new();
        client.read_to_end(&mut sent).unwrap();
        assert!(sent.starts_with(b"GET /lookup "));
    }

    #[test]
    fn optional_lookups_and_artwork_share_retries_and_respect_missing_results() {
        with_replies(
            &[
                ("GET", b"HTTP/1.1 429 Busy\r\nContent-Length: 0\r\n\r\n"),
                ("GET", b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"),
                ("GET", b"HTTP/1.1 404 Missing\r\nContent-Length: 0\r\n\r\n"),
                ("GET", b"HTTP/1.1 502 Busy\r\nContent-Length: 0\r\n\r\n"),
                ("GET", b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nimg"),
            ],
            |server| {
                let request = server.audio_request("test").unwrap();
                assert_eq!(request.lookup(2, &|| Ok(())).unwrap(), b"{}");
                let error = request.lookup(2, &|| Ok(())).unwrap_err();
                assert!(not_found(error.as_ref()));
                assert_eq!(request.cover().unwrap(), b"img");
            },
        );
    }

    #[test]
    fn public_downloads_reject_plain_http() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let url = format!("http://{}/download", socket.local_addr().unwrap());
        let error =
            Request::download_https(&url, 16, Duration::from_secs(1), &|| Ok(())).unwrap_err();
        assert_eq!(
            error.downcast_ref::<TransferError>().unwrap().status.code(),
            Some(1)
        );
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn writes_and_permanent_failures_are_never_replayed() {
        with_replies(
            &[
                ("POST", b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n"),
                (
                    "DELETE",
                    b"HTTP/1.1 504 Timeout\r\nContent-Length: 0\r\n\r\n",
                ),
                (
                    "GET",
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n",
                ),
                (
                    "GET",
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
                ),
                ("GET", b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nlarge"),
            ],
            |server| {
                for (method, status) in [("POST", 503), ("DELETE", 504), ("GET", 401), ("GET", 403)]
                {
                    let err = server.api(method, "/Items", 4).unwrap_err();
                    assert_eq!(err.downcast_ref::<EmbyHttpError>().unwrap().0, status);
                }
                assert!(
                    server
                        .get("/Items", 4)
                        .unwrap_err()
                        .to_string()
                        .contains("volumineuse")
                );
            },
        );
    }
}
