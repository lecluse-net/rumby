use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::Result;
use crate::source::{Emby, Source};

pub struct MediaInput {
    location: OsString,
    relay: Option<Relay>,
}

impl MediaInput {
    pub fn open(source: &Source) -> Result<Self> {
        match source {
            Source::File(path) => {
                let path = std::fs::canonicalize(path).map_err(|err| {
                    io::Error::new(err.kind(), format!("{} ({err})", path.display()))
                })?;
                Ok(Self::local(path))
            }
            Source::Emby(id) => Self::emby(source.emby()?, id),
        }
    }

    pub fn local(path: PathBuf) -> Self {
        Self {
            location: path.into_os_string(),
            relay: None,
        }
    }

    pub fn emby(server: Emby, id: &str) -> Result<Self> {
        let relay = Relay::start(server, id)?;
        let location = relay.url.clone().into();
        Ok(Self {
            location,
            relay: Some(relay),
        })
    }

    pub fn add_input(&self, command: &mut Command) {
        if self.relay.is_some() {
            command
                .env_remove("http_proxy")
                .env_remove("HTTP_PROXY")
                .args([
                    "-protocol_whitelist",
                    "http,tcp",
                    "-max_redirects",
                    "0",
                    "-rw_timeout",
                    "18000000",
                ]);
        } else {
            command.args(["-protocol_whitelist", "file"]);
        }
        command.arg("-i").arg(&self.location);
    }
}

struct Relay {
    url: String,
    stopped: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
}

impl Relay {
    fn start(emby: Emby, id: &str) -> Result<Self> {
        if !crate::source::valid_item_id(id) {
            return Err("Identifiant de piste Emby invalide.".into());
        }
        // FFmpeg can seek over HTTP. Relay byte ranges locally and keep the Emby
        // token on curl's stdin so it is absent from FFmpeg's URL and arguments.
        let socket = TcpListener::bind("127.0.0.1:0")?;
        socket.set_nonblocking(true)?;
        let mut salt = [0; 24];
        getrandom::fill(&mut salt).map_err(io::Error::other)?;
        let path = format!("/{:x}", u128::from_ne_bytes(salt[..16].try_into().unwrap()))
            + &format!("{:x}", u64::from_ne_bytes(salt[16..].try_into().unwrap()));
        let url = format!("http://{}{path}", socket.local_addr()?);
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped = stopped.clone();
        let uri = format!("/Audio/{id}/stream?Static=true");
        let listener = thread::Builder::new().spawn(move || {
            loop {
                if worker_stopped.load(Ordering::Relaxed) {
                    break;
                }
                match socket.accept() {
                    Ok((stream, _)) => {
                        let emby = emby.clone();
                        let uri = uri.clone();
                        let path = path.clone();
                        thread::spawn(move || {
                            if let Err(err) = forward(stream, &path, &emby, &uri)
                                && err.kind() != io::ErrorKind::BrokenPipe
                                && err.kind() != io::ErrorKind::ConnectionReset
                            {
                                eprintln!("Flux Emby interrompu ({err}).");
                            }
                        });
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(_) => break,
                }
            }
        })?;
        Ok(Self {
            url,
            stopped,
            listener: Some(listener),
        })
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
    }
}

fn forward(mut stream: TcpStream, path: &str, emby: &Emby, uri: &str) -> io::Result<()> {
    // On Windows, accept inherits nonblocking mode from the listener.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut headers = BufReader::new(&stream).take(8192);
    let mut request = String::new();
    headers.read_line(&mut request)?;
    let mut request = request.split_whitespace();
    let method = request.next().unwrap_or_default();
    if !matches!(method, "GET" | "HEAD") || request.next() != Some(path) {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    let mut line = String::new();
    let mut range = None;
    loop {
        line.clear();
        if headers.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("Range")
        {
            let value = value.trim();
            if let Some(range_value) = value.strip_prefix("bytes=")
                && !range_value.is_empty()
                && range_value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'-')
            {
                range = Some(range_value.to_owned());
            }
        }
    }
    let mut curl = emby.command(uri);
    curl.args([
        "--no-fail",
        "--no-location",
        "--include",
        "--raw",
        "--no-buffer",
        "--http1.1",
        "--suppress-connect-headers",
    ])
    .stderr(Stdio::null());
    if method == "HEAD" {
        curl.arg("--head");
    }
    if let Some(range) = range {
        curl.args(["--range", &range]);
    }
    let mut download = emby.request(curl)?;
    let mut upstream = BufReader::new(download.0.stdout.take().unwrap());
    forward_response(&mut upstream, &mut stream)?;
    let status = download.0.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("requête audio ({status})")));
    }
    Ok(())
}

fn forward_response(upstream: &mut impl BufRead, client: &mut impl Write) -> io::Result<()> {
    // Each relay connection serves one request. FFmpeg must open a new connection for the next seek.
    let mut headers = (&mut *upstream).take(64 * 1024);
    let mut line = Vec::new();
    loop {
        read_response_line(&mut headers, &mut line)?;
        let informational = line
            .split(u8::is_ascii_whitespace)
            .filter(|field| !field.is_empty())
            .nth(1)
            .is_some_and(|status| matches!(status, [b'1', b'0'..=b'9', b'0'..=b'9']));
        let mut response = line.clone();
        loop {
            read_response_line(&mut headers, &mut line)?;
            if matches!(line.as_slice(), b"\r\n" | b"\n") {
                break;
            }
            let name = line.split(|byte| *byte == b':').next().unwrap_or_default();
            if !name.eq_ignore_ascii_case(b"Connection")
                && !name.eq_ignore_ascii_case(b"Keep-Alive")
                && !name.eq_ignore_ascii_case(b"Proxy-Connection")
            {
                response.extend_from_slice(&line);
            }
        }
        if !informational {
            response.extend_from_slice(b"Connection: close\r\n\r\n");
            client.write_all(&response)?;
            break;
        }
    }
    io::copy(upstream, client)?;
    Ok(())
}

fn read_response_line(headers: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<()> {
    line.clear();
    headers.read_until(b'\n', line)?;
    if !line.ends_with(b"\n") {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "En-têtes audio Emby incomplets.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_relay_waits_for_request_data_on_a_nonblocking_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let (stream, _) = listener.accept().unwrap();
        stream.set_nonblocking(true).unwrap();
        let emby = Emby::new("http://127.0.0.1:1".into(), "fixture".into()).unwrap();

        thread::scope(|scope| {
            let relay = scope.spawn(|| forward(stream, "/audio", &emby, "/unused"));
            thread::sleep(Duration::from_millis(50));
            client.write_all(b"GET /other HTTP/1.1\r\n\r\n").unwrap();
            let mut response = Vec::new();
            client.read_to_end(&mut response).unwrap();
            relay.join().unwrap().unwrap();
            assert!(response.starts_with(b"HTTP/1.1 404 Not Found\r\n"));
        });
    }

    #[test]
    fn audio_relay_announces_connection_close_and_preserves_the_range() {
        let mut response = &b"HTTP/1.1 103 \r\nLink: </hint>\r\n\r\nHTTP/1.1 206 Partial Content\r\nContent-Range: bytes 8-11/12\r\nContent-Length: 4\r\ncOnNection: keep-alive\r\nKeep-Alive: timeout=5\r\n\r\n\0Ogg"[..];
        let mut forwarded = Vec::new();
        forward_response(&mut response, &mut forwarded).unwrap();
        assert_eq!(forwarded, b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 8-11/12\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\0Ogg");
    }
}
