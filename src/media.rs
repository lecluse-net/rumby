use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::Result;
use crate::source::{Emby, Request, STREAM_IDLE_SECONDS, Source, transient_curl_error};

type InspectStart = Box<dyn FnOnce(&mut dyn Read) + Send>;

pub struct MediaInput {
    location: OsString,
    relay: Option<Relay>,
}

impl MediaInput {
    pub fn open(source: &Source) -> Result<Self> {
        match source {
            #[cfg(feature = "desktop")]
            Source::Remote(source, id) => {
                Self::remote(crate::desktop::sources::resolve(source, id)?)
            }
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
        Self::remote(server.audio_request(id)?)
    }

    pub fn remote(request: Request) -> Result<Self> {
        Self::remote_with_inspector(request, None)
    }

    pub fn remote_with_inspector(request: Request, inspect: Option<InspectStart>) -> Result<Self> {
        let relay = Relay::start(request, inspect)?;
        let location = relay.url.clone().into();
        Ok(Self {
            location,
            relay: Some(relay),
        })
    }

    pub fn is_remote(&self) -> bool {
        self.relay.is_some()
    }

    pub fn add_input(&self, command: &mut Command) {
        if self.is_remote() {
            // Let curl time out first so FFmpeg can see a retryable HTTP error or a
            // truncated response and resume at the next byte. Do not retry normal EOF.
            command
                .env_remove("http_proxy")
                .env_remove("HTTP_PROXY")
                .args([
                    "-protocol_whitelist",
                    "http,tcp",
                    "-max_redirects",
                    "0",
                    "-rw_timeout",
                    &Duration::from_secs(STREAM_IDLE_SECONDS + 30)
                        .as_micros()
                        .to_string(),
                    "-reconnect",
                    "1",
                    "-reconnect_on_http_error",
                    "408,429,500,502,503,504",
                    "-reconnect_delay_max",
                    "32",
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
    fn start(request: Request, inspect: Option<InspectStart>) -> Result<Self> {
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
        let inspect = Arc::new(Mutex::new(inspect));

        let listener = thread::Builder::new().spawn(move || {
            loop {
                if worker_stopped.load(Ordering::Relaxed) {
                    break;
                }
                match socket.accept() {
                    Ok((stream, _)) => {
                        let request = request.clone();
                        let path = path.clone();
                        let inspect = inspect.clone();
                        thread::spawn(move || {
                            if let Err(err) = forward(stream, &path, &request, &inspect)
                                && err.kind() != io::ErrorKind::BrokenPipe
                                && err.kind() != io::ErrorKind::ConnectionReset
                            {
                                eprintln!("Flux audio interrompu ({err}).");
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

fn forward(
    mut stream: TcpStream,
    path: &str,
    upstream_request: &Request,
    inspect: &Mutex<Option<InspectStart>>,
) -> io::Result<()> {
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
    let inspect_start = method == "GET"
        && range.as_deref().is_none_or(|r| r.starts_with("0-"))
        && inspect.lock().unwrap().is_some();
    let mut curl = upstream_request.command();
    curl.args([
        "--no-fail",
        "--no-location",
        "--include",
        "--no-buffer",
        "--http1.1",
        "--suppress-connect-headers",
    ])
    .stderr(Stdio::null());
    // Let curl unwrap chunked transfer encoding when reading media tags.
    if !inspect_start {
        curl.arg("--raw");
    }
    if method == "HEAD" {
        curl.arg("--head");
    }
    if let Some(range) = range {
        curl.args(["--range", &range]);
    }
    let mut download = upstream_request.start(curl)?;
    let mut upstream = BufReader::new(download.0.stdout.take().unwrap());
    let response = match response_headers(&mut upstream, inspect_start) {
        Ok(response) => response,
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            // No final headers reached FFmpeg yet. Report a transient upstream failure
            // as HTTP so it can retry even if curl never connected to Emby.
            let status = download.0.wait()?;
            if let Some(reason) = retryable_gateway_status(status.code()) {
                return write!(
                    stream,
                    "HTTP/1.1 {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
            return Err(io::Error::other(format!("{err} Requête audio ({status}).")));
        }
        Err(err) => return Err(err),
    };
    stream.write_all(&response)?;
    if inspect_start
        && matches!(
            response.split(u8::is_ascii_whitespace).nth(1),
            Some(b"200" | b"206")
        )
    {
        let callback = inspect.lock().unwrap().take();
        if let Some(callback) = callback {
            // Forward bytes as the parser reads them. Even if it stops on an invalid
            // tag, the decoder receives the complete stream in the original order.
            let prefix = ForwardingReader {
                input: &mut upstream,
                output: &mut stream,
            };
            callback(&mut BufReader::new(prefix));
        }
    }
    io::copy(&mut upstream, &mut stream)?;
    let status = download.0.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("requête audio ({status})")));
    }
    Ok(())
}

struct ForwardingReader<'a> {
    input: &'a mut dyn Read,
    output: &'a mut dyn Write,
}

impl Read for ForwardingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.output.write_all(&buf[..n])?;
        Ok(n)
    }
}

fn retryable_gateway_status(curl_code: Option<i32>) -> Option<&'static str> {
    match curl_code {
        Some(28) => Some("504 Gateway Timeout"),
        code if transient_curl_error(code) => Some("502 Bad Gateway"),
        _ => None,
    }
}

fn response_headers(upstream: &mut impl BufRead, decoded: bool) -> io::Result<Vec<u8>> {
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
                && !(decoded && name.eq_ignore_ascii_case(b"Transfer-Encoding"))
            {
                response.extend_from_slice(&line);
            }
        }
        if !informational {
            response.extend_from_slice(b"Connection: close\r\n\r\n");
            return Ok(response);
        }
    }
}

fn read_response_line(headers: &mut io::Take<impl BufRead>, line: &mut Vec<u8>) -> io::Result<()> {
    line.clear();
    headers.read_until(b'\n', line)?;
    if !line.ends_with(b"\n") {
        // Hitting the limit does not mean curl has finished writing to the pipe.
        if headers.limit() == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "En-têtes audio Emby trop volumineux.",
            ));
        }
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
    use std::time::Instant;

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
            let relay = scope.spawn(|| {
                forward(
                    stream,
                    "/audio",
                    &Request {
                        url: emby.base.clone(),
                        header: None,
                    },
                    &Mutex::new(None),
                )
            });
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
        let forwarded = response_headers(&mut response, false).unwrap();
        assert_eq!(forwarded, b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 8-11/12\r\nContent-Length: 4\r\nConnection: close\r\n\r\n");
        assert_eq!(response, b"\0Ogg");
    }

    #[test]
    fn audio_relay_distinguishes_incomplete_headers_from_an_oversized_response() {
        let mut incomplete = &b"HTTP/1.1 200 OK\r\nContent-Type: "[..];
        assert_eq!(
            response_headers(&mut incomplete, false).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        let oversized = vec![b'x'; 65_536];
        assert_eq!(
            response_headers(&mut oversized.as_slice(), false)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    #[ignore = "requires curl, FFmpeg and loopback TCP"]
    fn emby_audio_retries_before_headers_and_resumes_a_partial_body() {
        let samples: Vec<_> = (0..32_000i16).flat_map(i16::to_le_bytes).collect();
        let cut = 24_000;
        let total = samples.len();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let emby = Emby::new(
            format!("http://{}", server.local_addr().unwrap()),
            "fixture".into(),
        )
        .unwrap();
        let input = MediaInput::emby(emby, "test").unwrap();

        thread::scope(|scope| {
            let audio = samples.as_slice();
            let fixture = scope.spawn(move || {
                for attempt in 0..4 {
                    let deadline = Instant::now() + Duration::from_secs(10);
                    let mut stream = loop {
                        match server.accept() {
                            Ok((stream, _)) => break stream,
                            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                                assert!(Instant::now() < deadline, "missing request {attempt}");
                                thread::sleep(Duration::from_millis(10));
                            }
                            Err(err) => panic!("{err}"),
                        }
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut headers = BufReader::new(&stream);
                    let mut range = None;
                    loop {
                        let mut line = String::new();
                        assert_ne!(headers.read_line(&mut line).unwrap(), 0);
                        if line == "\r\n" {
                            break;
                        }
                        if let Some((name, value)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("Range")
                        {
                            range = Some(value.trim().to_owned());
                        }
                    }
                    match attempt {
                        0 => {} // Curl gets an empty reply instead of HTTP headers.
                        1 => stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
                        2 | 3 => {
                            let start = if attempt == 2 { 0 } else { cut };
                            assert_eq!(range, Some(format!("bytes={start}-")));
                            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", total - 1, total - start).unwrap();
                            if attempt == 2 {
                                stream.write_all(&audio[..8192]).unwrap();
                                // Longer than the former 45-second curl idle timeout.
                                thread::sleep(Duration::from_secs(50));
                                stream.write_all(&audio[8192..cut]).unwrap();
                            } else {
                                stream.write_all(&audio[start..]).unwrap();
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            });
            let mut command = crate::platform::command("ffmpeg");
            command.args([
                "-nostdin", "-v", "error", "-xerror", "-f", "s16le", "-ar", "8000", "-ac", "1",
            ]);
            input.add_input(&mut command);
            let output = command
                .args(["-c:a", "copy", "-f", "s16le", "pipe:1"])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            fixture.join().unwrap();
            assert_eq!(output.stdout.len(), samples.len());
            assert!(
                output.stdout == samples,
                "audio bytes changed during the retry"
            );
        });
    }
}
