#[cfg(unix)]
use std::env;
#[cfg(unix)]
use std::fs::{self, DirBuilder, File};
use std::future::Future;
#[cfg(unix)]
use std::io::BufReader;
use std::io::{self, BufRead, Read, Write};
#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Semaphore, oneshot};
use tokio::time::timeout;

use super::{Message, mcp_tools};
use crate::Result;

#[cfg(windows)]
mod windows;

const MODERN_VERSION: &str = "2026-07-28";
const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];
const INSTRUCTIONS: &str = "Catalogue Emby et commandes de lecture de l’instance Rumby ouverte. Utilisez library_search pour obtenir les identifiants des titres.";
const MAX_REQUEST: usize = 256 * 1024;
// A tool may need a remote lookup before it can return a result.
const TOOL_TIMEOUT: Duration = crate::source::READ_BUDGET.saturating_add(Duration::from_secs(30));

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
}

#[cfg(unix)]
fn socket_path() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let runtime = env::home_dir().ok_or("HOME")?.join("Library/Caches");
    #[cfg(not(target_os = "macos"))]
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", user_id())));
    #[cfg(target_os = "macos")]
    return Ok(runtime.join("rumby-mcp/mcp.sock"));
    #[cfg(not(target_os = "macos"))]
    Ok(runtime.join("rumby/mcp.sock"))
}

#[cfg(unix)]
fn user_id() -> u32 {
    // geteuid has no preconditions and identifies this desktop session's user.
    unsafe { libc::geteuid() }
}

#[cfg(unix)]
struct Endpoint {
    path: PathBuf,
    _lock: File,
}

#[cfg(unix)]
impl Endpoint {
    fn bind(path: PathBuf) -> Result<(UnixListener, Self)> {
        let directory = path.parent().ok_or("Dossier du serveur MCP introuvable.")?;
        match DirBuilder::new().mode(0o700).create(directory) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err.into()),
        }
        let metadata = fs::symlink_metadata(directory)?;
        if !metadata.is_dir() || metadata.uid() != user_id() || metadata.mode() & 0o077 != 0 {
            return Err("Le dossier du serveur MCP doit être privé.".into());
        }

        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(directory.join("mcp.lock"))?;
        // Hold the lock from before stale socket cleanup until after removing our socket.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::WouldBlock {
                return Err("Une autre fenêtre Rumby utilise déjà l’accès MCP.".into());
            }
            return Err(error.into());
        }
        match fs::symlink_metadata(&path) {
            Ok(info) if info.file_type().is_socket() => fs::remove_file(&path)?,
            Ok(_) => return Err("Le chemin du serveur MCP est occupé.".into()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        let listener = UnixListener::bind(&path)?;
        let endpoint = Self { path, _lock: lock };
        fs::set_permissions(&endpoint.path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok((listener, endpoint))
    }
}

#[cfg(unix)]
impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub struct Listener {
    active: Arc<AtomicBool>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Listener {
    pub fn start(send: Sender<Message>, ctx: Context) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        #[cfg(unix)]
        let (listener, _endpoint) = {
            let (socket, endpoint) = Endpoint::bind(socket_path()?)?;
            let _runtime = runtime.enter();
            (tokio::net::UnixListener::from_std(socket)?, endpoint)
        };
        #[cfg(windows)]
        let listener = {
            let _runtime = runtime.enter();
            windows::Endpoint::bind()?
        };
        let active = Arc::new(AtomicBool::new(true));
        let state = Arc::new(DesktopState {
            active: active.clone(),
            requests: Arc::new(Semaphore::new(8)),
            send,
            ctx,
        });
        let (stop, stopped) = oneshot::channel();
        let thread = thread::Builder::new()
            .name("rumby-mcp".into())
            .spawn(move || {
                #[cfg(unix)]
                let _endpoint = _endpoint;
                runtime.block_on(async move {
                    let result = tokio::select! {
                        _ = stopped => Ok(()),
                        result = accept_calls(listener, state) => result,
                    };
                    if let Err(error) = result {
                        eprintln!("MCP rumby · {error}");
                    }
                });
            })?;
        Ok(Self {
            active,
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct DesktopState {
    active: Arc<AtomicBool>,
    requests: Arc<Semaphore>,
    send: Sender<Message>,
    ctx: Context,
}

struct ToolRequest {
    name: String,
    arguments: Value,
}

pub struct Call {
    pub active: Arc<AtomicBool>,
    pub name: String,
    pub arguments: Value,
    pub reply: oneshot::Sender<ToolResult>,
}

pub type ToolResult = std::result::Result<ToolOutput, String>;

pub enum ToolOutput {
    Data(Value),
    Cover(Vec<u8>),
}

#[cfg(unix)]
async fn accept_calls(
    listener: tokio::net::UnixListener,
    state: Arc<DesktopState>,
) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        if !stream
            .peer_cred()
            .is_ok_and(|credentials| credentials.uid() == user_id())
        {
            continue;
        }
        serve_connection(stream, &state).await;
    }
}

#[cfg(windows)]
async fn accept_calls(mut listener: windows::Endpoint, state: Arc<DesktopState>) -> io::Result<()> {
    loop {
        serve_connection(listener.accept().await?, &state).await;
    }
}

async fn serve_connection<T>(mut stream: T, state: &Arc<DesktopState>)
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    if let Ok(permit) = state.requests.clone().acquire_owned().await {
        let state = state.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = serve_request(&mut stream, &state).await;
        });
    }
}

async fn serve_request(
    stream: &mut (impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin),
    state: &DesktopState,
) -> Result<()> {
    let mut frame = Vec::new();
    let mut input = tokio::io::BufReader::new(&mut *stream).take(MAX_REQUEST as u64 + 1);
    timeout(Duration::from_secs(5), input.read_until(b'\n', &mut frame)).await??;
    if frame.is_empty() {
        return Ok(());
    }
    let reply = if frame.len() > MAX_REQUEST {
        Some(rpc_error(
            Value::Null,
            -32700,
            "Message MCP trop volumineux.",
        ))
    } else {
        dispatch(&frame, |request| invoke_tool(state, request)).await
    };
    if let Some(reply) = reply {
        let mut output = serde_json::to_vec(&reply)?;
        output.push(b'\n');
        timeout(Duration::from_secs(5), stream.write_all(&output)).await??;
    }
    Ok(())
}

async fn invoke_tool(state: &DesktopState, request: ToolRequest) -> Value {
    let (reply, response) = oneshot::channel();
    let call = Call {
        active: state.active.clone(),
        name: request.name,
        arguments: request.arguments,
        reply,
    };
    if state.send.send(Message::Mcp(call)).is_err() {
        return tool_result(Err("Rumby est indisponible.".into()));
    }
    state.ctx.request_repaint();
    let result = match timeout(TOOL_TIMEOUT, response).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Rumby est indisponible.".into()),
        Err(_) => Err("Rumby n’a pas répondu dans le délai prévu.".into()),
    };
    tool_result(result)
}

fn tool_result(result: ToolResult) -> Value {
    match result {
        Ok(ToolOutput::Data(value)) => json!({
            "content": [{"type":"text","text":value.to_string()}],
            "structuredContent": value,
        }),
        Ok(ToolOutput::Cover(bytes)) => {
            let mime = if bytes.starts_with(b"\x89PNG") {
                "image/png"
            } else {
                "image/jpeg"
            };
            json!({"content":[{"type":"image","data":STANDARD.encode(bytes),"mimeType":mime}]})
        }
        Err(error) => json!({"isError":true,"content":[{"type":"text","text":error}]}),
    }
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

async fn dispatch<F: Future<Output = Value>>(
    frame: &[u8],
    call: impl FnOnce(ToolRequest) -> F,
) -> Option<Value> {
    let Ok(message) = serde_json::from_slice::<Value>(frame) else {
        return Some(rpc_error(Value::Null, -32700, "JSON invalide."));
    };
    let id = message.get("id");
    let method = message["method"].as_str();
    if message["jsonrpc"] != "2.0"
        || id.is_some_and(|id| !id.is_string() && !id.is_i64() && !id.is_u64())
        || method.is_none()
    {
        return Some(rpc_error(Value::Null, -32600, "Requête JSON-RPC invalide."));
    }
    let id = id?.clone();
    let method = method.unwrap_or_default();
    let params = &message["params"];
    let version = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(version) = version.filter(|v| *v != MODERN_VERSION) {
        return Some(json!({"jsonrpc":"2.0","id":id,"error":{
            "code":-32022,"message":"Unsupported protocol version",
            "data":{"supported":[MODERN_VERSION],"requested":version},
        }}));
    }

    let modern = version.is_some();
    let server_info = json!({"name":"rumby","version":env!("CARGO_PKG_VERSION")});
    let mut result = match method {
        "server/discover" if modern => json!({
            "supportedVersions":[MODERN_VERSION],
            "capabilities":{"tools":{}},
            "_meta":{"io.modelcontextprotocol/serverInfo":server_info},
            "instructions":INSTRUCTIONS,
        }),
        "initialize" if !modern => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| LEGACY_VERSIONS.contains(v));
            json!({
                "protocolVersion":version.unwrap_or(LEGACY_VERSIONS[0]),
                "capabilities":{"tools":{}},
                "serverInfo":server_info,
                "instructions":INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":mcp_tools::descriptions()}),
        "tools/call" => {
            let Some(name) = params["name"]
                .as_str()
                .filter(|name| mcp_tools::known(name))
            else {
                return Some(rpc_error(id, -32602, "Outil inconnu."));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !arguments.is_object() {
                return Some(rpc_error(
                    id,
                    -32602,
                    "Les arguments doivent être un objet.",
                ));
            }
            call(ToolRequest {
                name: name.into(),
                arguments,
            })
            .await
        }
        _ => return Some(rpc_error(id, -32601, "Méthode inconnue.")),
    };
    if modern {
        result["resultType"] = json!("complete");
    }
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub fn run_stdio() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut frame = Vec::new();
    let mut reply = Vec::new();
    #[cfg(windows)]
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;

    loop {
        frame.clear();
        if Read::by_ref(&mut input)
            .take(MAX_REQUEST as u64 + 1)
            .read_until(b'\n', &mut frame)?
            == 0
        {
            return Ok(());
        }
        if frame.len() > MAX_REQUEST && !frame.ends_with(b"\n") {
            input.skip_until(b'\n')?;
        }
        if !frame.ends_with(b"\n") && frame.len() <= MAX_REQUEST {
            frame.push(b'\n');
        }

        reply.clear();
        #[cfg(unix)]
        relay(&frame, &mut reply)?;
        #[cfg(windows)]
        runtime.block_on(windows::relay(&frame, &mut reply))?;
        if reply.is_empty() {
            if serde_json::from_slice::<Value>(&frame)
                .is_ok_and(|request| request.get("method").is_some() && request.get("id").is_none())
            {
                continue;
            }
            return Err("Le serveur MCP rumby a interrompu la connexion.".into());
        }
        if !reply.ends_with(b"\n") {
            return Err("Réponse de Rumby interrompue ou trop volumineuse.".into());
        }
        output.write_all(&reply)?;
        output.flush()?;
    }
}

#[cfg(unix)]
fn relay(frame: &[u8], reply: &mut Vec<u8>) -> Result<()> {
    let mut stream = UnixStream::connect(socket_path()?).map_err(connection_error)?;
    stream.set_read_timeout(Some(TOOL_TIMEOUT + Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(frame)?;
    BufReader::new(stream)
        .take(16 * 1024 * 1024)
        .read_until(b'\n', reply)?;
    Ok(())
}

fn connection_error(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
            "Le serveur MCP rumby est arrêté. Ouvre Rumby avec le serveur MCP activé.".into()
        }
        _ => format!("Connexion au serveur MCP rumby impossible · {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn both_protocol_versions_identify_the_server_as_rumby() {
        let respond = async |request: Value| {
            dispatch(request.to_string().as_bytes(), |_| async { unreachable!() })
                .await
                .unwrap()
        };
        let legacy = respond(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
        ).await;
        assert_eq!(legacy["result"]["serverInfo"]["name"], "rumby");
        let modern = respond(
            json!({"jsonrpc":"2.0","id":2,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":MODERN_VERSION}}}),
        ).await;
        assert_eq!(
            modern["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "rumby"
        );
        assert_eq!(modern["result"]["resultType"], "complete");
        assert!(
            dispatch(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                |_| async { unreachable!() }
            )
            .await
            .is_none()
        );
    }
}
