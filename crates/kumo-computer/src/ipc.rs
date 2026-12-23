//! Local IPC transport (Windows Named Pipe / Unix Domain Socket) with NDJSON
//! framing and constant-time nonce handshake authentication.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{watch, Semaphore};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::engine::{ComputerEngineHandler, ComputerToolCall, ComputerToolResult};

/// Maximum allowed size of a single NDJSON frame (16 MiB).
pub const MAX_IPC_FRAME_BYTES: usize = 16 * 1024 * 1024;

const MAX_CONCURRENT_IPC_CONNECTIONS: usize = 32;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Returns the platform-appropriate local IPC endpoint for a given daemon PID.
pub fn pipe_name_for_pid(pid: u32) -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\kumod-computer-{pid}")
    }
    #[cfg(not(windows))]
    {
        std::env::temp_dir()
            .join(format!("kumod-computer-{pid}.sock"))
            .display()
            .to_string()
    }
}

/// Returns `<data_dir>/computer/ipc.nonce`.
pub fn nonce_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join("computer").join("ipc.nonce")
}

/// Generates a 64-character lowercase hex nonce from two UUIDv4s (244-bit effective entropy).
pub fn generate_nonce() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Writes `nonce` as UTF-8 (without BOM) to `path`, creating parent directories
/// as needed and restricting permissions to `0o600` on Unix.
pub fn write_nonce_file(path: &Path, nonce: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, nonce.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Reads and trims the nonce stored at `path`.
pub fn read_nonce_file(path: &Path) -> io::Result<String> {
    let raw = fs::read_to_string(path)?;
    Ok(raw.trim().to_string())
}

/// Constant-time comparison for IPC nonces. Rejects empty nonces.
pub fn verify_nonce(expected: &str, provided: &str) -> bool {
    let a = expected.as_bytes();
    let b = provided.as_bytes();
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Client-to-server IPC request envelope (NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PipeRequest {
    Handshake {
        nonce: String,
        bot_id: String,
    },
    ListTools {
        bot_id: String,
    },
    CallTool {
        bot_id: String,
        tool_name: String,
        arguments: serde_json::Value,
        action_id: Option<String>,
    },
    Ping,
}

/// Server-to-client IPC response envelope (NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PipeResponse {
    HandshakeOk,
    ToolsList {
        tools: serde_json::Value,
    },
    ToolResult {
        content: serde_json::Value,
        is_error: bool,
    },
    Pong,
    Error {
        code: String,
        message: String,
    },
}

async fn read_frame<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<Option<String>> {
    let mut line = String::new();
    // Allow up to MAX_IPC_FRAME_BYTES payload plus `\r\n`.
    let mut limited = reader.take((MAX_IPC_FRAME_BYTES + 2) as u64);
    let n = limited.read_line(&mut line).await?;
    if n == 0 {
        return Ok(None);
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    if line.len() > MAX_IPC_FRAME_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("IPC frame exceeds {MAX_IPC_FRAME_BYTES} byte limit"),
        ));
    }
    Ok(Some(line))
}

async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(
    writer: &mut W,
    msg: &T,
) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(msg)
        .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))?;
    if bytes.len() > MAX_IPC_FRAME_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("IPC frame exceeds {MAX_IPC_FRAME_BYTES} byte limit"),
        ));
    }
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

async fn handle_connection<S>(
    stream: S,
    expected_nonce: String,
    handler: Arc<dyn ComputerEngineHandler>,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    handle_connection_with_timeout(stream, expected_nonce, handler, HANDSHAKE_TIMEOUT).await;
}

async fn handle_connection_with_timeout<S>(
    stream: S,
    expected_nonce: String,
    handler: Arc<dyn ComputerEngineHandler>,
    handshake_timeout: Duration,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);

    // First frame MUST be a valid Handshake within the timeout; fail closed on anything else.
    let first_line = match tokio::time::timeout(handshake_timeout, read_frame(&mut reader)).await {
        Ok(Ok(Some(line))) => line,
        Ok(Ok(None)) => return,
        Ok(Err(err)) => {
            let _ = write_frame(
                &mut write_half,
                &PipeResponse::Error {
                    code: "framing_error".to_string(),
                    message: err.to_string(),
                },
            )
            .await;
            return;
        }
        Err(_) => {
            let _ = write_frame(
                &mut write_half,
                &PipeResponse::Error {
                    code: "handshake_timeout".to_string(),
                    message: "IPC handshake timed out".to_string(),
                },
            )
            .await;
            return;
        }
    };

    let first_req: PipeRequest = match serde_json::from_str(&first_line) {
        Ok(req) => req,
        Err(err) => {
            let _ = write_frame(
                &mut write_half,
                &PipeResponse::Error {
                    code: "invalid_request".to_string(),
                    message: err.to_string(),
                },
            )
            .await;
            return;
        }
    };

    let bound_bot_id = match first_req {
        PipeRequest::Handshake { nonce, bot_id } => {
            if !verify_nonce(&expected_nonce, &nonce) {
                let _ = write_frame(
                    &mut write_half,
                    &PipeResponse::Error {
                        code: "unauthorized".to_string(),
                        message: "invalid IPC nonce".to_string(),
                    },
                )
                .await;
                return;
            }
            if write_frame(&mut write_half, &PipeResponse::HandshakeOk)
                .await
                .is_err()
            {
                return;
            }
            bot_id
        }
        _ => {
            let _ = write_frame(
                &mut write_half,
                &PipeResponse::Error {
                    code: "handshake_required".to_string(),
                    message: "handshake must be the first IPC request".to_string(),
                },
            )
            .await;
            return;
        }
    };

    // Authenticated request loop (no 180s request timeout).
    loop {
        let line = match read_frame(&mut reader).await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(err) => {
                let _ = write_frame(
                    &mut write_half,
                    &PipeResponse::Error {
                        code: "framing_error".to_string(),
                        message: err.to_string(),
                    },
                )
                .await;
                break;
            }
        };

        let req: PipeRequest = match serde_json::from_str(&line) {
            Ok(req) => req,
            Err(err) => {
                let _ = write_frame(
                    &mut write_half,
                    &PipeResponse::Error {
                        code: "invalid_request".to_string(),
                        message: err.to_string(),
                    },
                )
                .await;
                continue;
            }
        };

        let resp = match req {
            PipeRequest::Ping => PipeResponse::Pong,
            PipeRequest::ListTools { bot_id } => {
                if !bound_bot_id.is_empty() && bot_id != bound_bot_id {
                    PipeResponse::Error {
                        code: "unauthorized".to_string(),
                        message: "bot_id does not match handshake".to_string(),
                    }
                } else {
                    match handler.list_tools(&bot_id).await {
                        Ok(tools) => PipeResponse::ToolsList { tools },
                        Err(message) => PipeResponse::Error {
                            code: "handler_error".to_string(),
                            message,
                        },
                    }
                }
            }
            PipeRequest::CallTool {
                bot_id,
                tool_name,
                arguments,
                action_id,
            } => {
                if !bound_bot_id.is_empty() && bot_id != bound_bot_id {
                    PipeResponse::Error {
                        code: "unauthorized".to_string(),
                        message: "bot_id does not match handshake".to_string(),
                    }
                } else {
                    let call = ComputerToolCall {
                        bot_id,
                        tool_name,
                        arguments,
                        action_id,
                    };
                    match handler.call_tool(call).await {
                        Ok(res) => PipeResponse::ToolResult {
                            content: res.content,
                            is_error: res.is_error,
                        },
                        Err(message) => PipeResponse::Error {
                            code: "handler_error".to_string(),
                            message,
                        },
                    }
                }
            }
            PipeRequest::Handshake { .. } => PipeResponse::Error {
                code: "already_authenticated".to_string(),
                message: "handshake already completed".to_string(),
            },
        };

        if write_frame(&mut write_half, &resp).await.is_err() {
            break;
        }
    }
}

/// Spawns the local IPC server on a Windows Named Pipe or Unix Domain Socket.
pub fn spawn_ipc_server(
    pipe_or_sock: String,
    expected_nonce: String,
    handler: Arc<dyn ComputerEngineHandler>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<JoinHandle<()>> {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_IPC_CONNECTIONS));

    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;

        let mut server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&pipe_or_sock)?;

        Ok(tokio::spawn(async move {
            loop {
                if *shutdown.borrow() {
                    break;
                }
                let permit = tokio::select! {
                    res = Arc::clone(&semaphore).acquire_owned() => match res {
                        Ok(permit) => permit,
                        Err(_) => break,
                    },
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                        continue;
                    }
                };
                tokio::select! {
                    res = server.connect() => {
                        match res {
                            Ok(()) => {
                                let connected = server;
                                let next_nonce = expected_nonce.clone();
                                let next_handler = Arc::clone(&handler);
                                tokio::spawn(async move {
                                    let _permit = permit;
                                    handle_connection(connected, next_nonce, next_handler).await;
                                });
                                match ServerOptions::new()
                                    .reject_remote_clients(true)
                                    .create(&pipe_or_sock)
                                {
                                    Ok(next_server) => server = next_server,
                                    Err(err) => {
                                        tracing::warn!(
                                            pipe = %pipe_or_sock,
                                            error = %err,
                                            "failed to create next named pipe instance"
                                        );
                                        break;
                                    }
                                }
                            }
                            Err(err) => {
                                tracing::warn!(
                                    pipe = %pipe_or_sock,
                                    error = %err,
                                    "named pipe accept error"
                                );
                                break;
                            }
                        }
                    }
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                    }
                }
            }
        }))
    }

    #[cfg(not(windows))]
    {
        use tokio::net::UnixListener;

        let _ = fs::remove_file(&pipe_or_sock);
        let listener = UnixListener::bind(&pipe_or_sock)?;

        Ok(tokio::spawn(async move {
            loop {
                if *shutdown.borrow() {
                    break;
                }
                let permit = tokio::select! {
                    res = Arc::clone(&semaphore).acquire_owned() => match res {
                        Ok(permit) => permit,
                        Err(_) => break,
                    },
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                        continue;
                    }
                };
                tokio::select! {
                    res = listener.accept() => {
                        match res {
                            Ok((stream, _addr)) => {
                                let next_nonce = expected_nonce.clone();
                                let next_handler = Arc::clone(&handler);
                                tokio::spawn(async move {
                                    let _permit = permit;
                                    handle_connection(stream, next_nonce, next_handler).await;
                                });
                            }
                            Err(err) => {
                                tracing::warn!(
                                    socket = %pipe_or_sock,
                                    error = %err,
                                    "unix socket accept error"
                                );
                                break;
                            }
                        }
                    }
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                    }
                }
            }
            let _ = fs::remove_file(&pipe_or_sock);
        }))
    }
}

#[cfg(windows)]
type PlatformStream = tokio::net::windows::named_pipe::NamedPipeClient;

#[cfg(not(windows))]
type PlatformStream = tokio::net::UnixStream;

/// Authenticated local IPC client for calling [`ComputerEngineHandler`] over
/// Named Pipe / Unix Domain Socket.
pub struct IpcClient {
    reader: BufReader<tokio::io::ReadHalf<PlatformStream>>,
    writer: tokio::io::WriteHalf<PlatformStream>,
    bot_id: String,
}

impl IpcClient {
    /// Connects to `pipe_or_sock` and completes the nonce handshake.
    pub async fn connect(pipe_or_sock: &str, nonce: &str, bot_id: &str) -> io::Result<Self> {
        let stream = connect_platform_stream(pipe_or_sock).await?;
        let (read_half, write_half) = tokio::io::split(stream);
        let mut client = Self {
            reader: BufReader::new(read_half),
            writer: write_half,
            bot_id: bot_id.to_string(),
        };

        let resp = client
            .round_trip(&PipeRequest::Handshake {
                nonce: nonce.to_string(),
                bot_id: bot_id.to_string(),
            })
            .await?;

        match resp {
            PipeResponse::HandshakeOk => Ok(client),
            PipeResponse::Error { code, message } => Err(io::Error::new(
                ErrorKind::PermissionDenied,
                format!("IPC handshake rejected ({code}): {message}"),
            )),
            other => Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("unexpected handshake response: {other:?}"),
            )),
        }
    }

    async fn round_trip(&mut self, req: &PipeRequest) -> io::Result<PipeResponse> {
        write_frame(&mut self.writer, req).await?;
        let line = read_frame(&mut self.reader).await?.ok_or_else(|| {
            io::Error::new(ErrorKind::UnexpectedEof, "IPC server closed connection")
        })?;
        serde_json::from_str(&line)
            .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))
    }

    pub async fn list_tools(&mut self) -> io::Result<serde_json::Value> {
        let resp = self
            .round_trip(&PipeRequest::ListTools {
                bot_id: self.bot_id.clone(),
            })
            .await?;
        match resp {
            PipeResponse::ToolsList { tools } => Ok(tools),
            PipeResponse::Error { code, message } => Err(io::Error::other(format!(
                "IPC list_tools error ({code}): {message}"
            ))),
            other => Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("unexpected list_tools response: {other:?}"),
            )),
        }
    }

    pub async fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: serde_json::Value,
        action_id: Option<String>,
    ) -> io::Result<ComputerToolResult> {
        let resp = self
            .round_trip(&PipeRequest::CallTool {
                bot_id: self.bot_id.clone(),
                tool_name: tool_name.to_string(),
                arguments,
                action_id,
            })
            .await?;
        match resp {
            PipeResponse::ToolResult { content, is_error } => {
                Ok(ComputerToolResult { content, is_error })
            }
            PipeResponse::Error { code, message } => Err(io::Error::other(format!(
                "IPC call_tool error ({code}): {message}"
            ))),
            other => Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("unexpected call_tool response: {other:?}"),
            )),
        }
    }

    pub async fn ping(&mut self) -> io::Result<()> {
        let resp = self.round_trip(&PipeRequest::Ping).await?;
        match resp {
            PipeResponse::Pong => Ok(()),
            PipeResponse::Error { code, message } => Err(io::Error::other(format!(
                "IPC ping error ({code}): {message}"
            ))),
            other => Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("unexpected ping response: {other:?}"),
            )),
        }
    }
}

async fn connect_platform_stream(pipe_or_sock: &str) -> io::Result<PlatformStream> {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;

        const ERROR_PIPE_BUSY: i32 = 231;
        let mut attempts = 0u32;
        loop {
            match ClientOptions::new().open(pipe_or_sock) {
                Ok(client) => return Ok(client),
                Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 200 => {
                    attempts += 1;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(err) => return Err(err),
            }
        }
    }

    #[cfg(not(windows))]
    {
        tokio::net::UnixStream::connect(pipe_or_sock).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use serde_json::json;

    struct EchoHandler;

    #[async_trait]
    impl ComputerEngineHandler for EchoHandler {
        async fn list_tools(&self, bot_id: &str) -> Result<serde_json::Value, String> {
            Ok(json!({ "bot_id": bot_id, "tools": ["click", "scroll"] }))
        }

        async fn call_tool(&self, req: ComputerToolCall) -> Result<ComputerToolResult, String> {
            Ok(ComputerToolResult {
                content: json!({
                    "bot_id": req.bot_id,
                    "tool": req.tool_name,
                    "args": req.arguments,
                    "action_id": req.action_id,
                }),
                is_error: false,
            })
        }
    }

    fn test_endpoint() -> String {
        let id = Uuid::new_v4().simple();
        #[cfg(windows)]
        {
            format!(r"\\.\pipe\kumod-computer-test-{id}")
        }
        #[cfg(not(windows))]
        {
            std::env::temp_dir()
                .join(format!("kumod-computer-test-{id}.sock"))
                .display()
                .to_string()
        }
    }

    #[test]
    fn nonce_generation_file_roundtrip_and_verification() {
        let nonce = generate_nonce();
        assert_eq!(nonce.len(), 64);
        assert!(verify_nonce(&nonce, &nonce));
        assert!(!verify_nonce(&nonce, "wrong"));
        assert!(!verify_nonce("", ""));

        let dir = std::env::temp_dir().join(format!("kumo-ipc-nonce-{}", Uuid::new_v4()));
        let path = nonce_file_path(&dir);
        write_nonce_file(&path, &nonce).expect("write nonce");
        let read_back = read_nonce_file(&path).expect("read nonce");
        assert_eq!(read_back, nonce);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn handshake_and_rpc_roundtrip() {
        let endpoint = test_endpoint();
        let nonce = generate_nonce();
        let (tx, rx) = watch::channel(false);

        let server = spawn_ipc_server(
            endpoint.clone(),
            nonce.clone(),
            Arc::new(EchoHandler),
            rx,
        )
        .expect("spawn server");

        let mut client = IpcClient::connect(&endpoint, &nonce, "bot_alpha")
            .await
            .expect("connect ok");

        client.ping().await.expect("ping ok");

        let tools = client.list_tools().await.expect("list_tools ok");
        assert_eq!(tools["bot_id"], "bot_alpha");
        assert_eq!(tools["tools"], json!(["click", "scroll"]));

        let result = client
            .call_tool(
                "click",
                json!({ "x": 10, "y": 20 }),
                Some("act_99".to_string()),
            )
            .await
            .expect("call_tool ok");
        assert!(!result.is_error);
        assert_eq!(result.content["tool"], "click");
        assert_eq!(result.content["action_id"], "act_99");

        let _ = tx.send(true);
        let _ = server.await;
    }

    #[tokio::test]
    async fn wrong_nonce_fails_closed() {
        let endpoint = test_endpoint();
        let nonce = generate_nonce();
        let (tx, rx) = watch::channel(false);

        let server = spawn_ipc_server(
            endpoint.clone(),
            nonce,
            Arc::new(EchoHandler),
            rx,
        )
        .expect("spawn server");

        let err = IpcClient::connect(&endpoint, "bad-nonce", "bot_alpha")
            .await
            .err()
            .expect("wrong nonce must fail");
        assert_eq!(err.kind(), ErrorKind::PermissionDenied);

        // Raw client skipping handshake must also be rejected fail-closed.
        let stream = connect_platform_stream(&endpoint)
            .await
            .expect("raw connect");
        let (r, mut w) = tokio::io::split(stream);
        let mut reader = BufReader::new(r);
        write_frame(
            &mut w,
            &PipeRequest::ListTools {
                bot_id: "bot_alpha".to_string(),
            },
        )
        .await
        .expect("write list_tools");
        let raw_resp = read_frame(&mut reader)
            .await
            .expect("read response")
            .expect("response frame");
        let parsed: PipeResponse = serde_json::from_str(&raw_resp).expect("parse response");
        assert!(matches!(
            parsed,
            PipeResponse::Error { ref code, .. } if code == "handshake_required"
        ));
        // Server closes connection immediately after rejecting unauthenticated request.
        assert!(read_frame(&mut reader).await.expect("eof").is_none());

        let _ = tx.send(true);
        let _ = server.await;
    }

    #[tokio::test]
    async fn read_frame_accepts_exact_limit_and_rejects_oversized() {
        let exact_lf = vec![b'a'; MAX_IPC_FRAME_BYTES];
        let mut buf_lf = exact_lf.clone();
        buf_lf.push(b'\n');
        let mut reader_lf = BufReader::new(std::io::Cursor::new(buf_lf));
        let parsed_lf = read_frame(&mut reader_lf)
            .await
            .expect("exact LF frame succeeds")
            .expect("frame present");
        assert_eq!(parsed_lf.len(), MAX_IPC_FRAME_BYTES);

        let mut buf_crlf = exact_lf;
        buf_crlf.extend_from_slice(b"\r\n");
        let mut reader_crlf = BufReader::new(std::io::Cursor::new(buf_crlf));
        let parsed_crlf = read_frame(&mut reader_crlf)
            .await
            .expect("exact CRLF frame succeeds")
            .expect("frame present");
        assert_eq!(parsed_crlf.len(), MAX_IPC_FRAME_BYTES);

        let mut oversized = vec![b'a'; MAX_IPC_FRAME_BYTES + 1];
        oversized.push(b'\n');
        let mut reader_over = BufReader::new(std::io::Cursor::new(oversized));
        let err = read_frame(&mut reader_over)
            .await
            .expect_err("oversized frame must fail");
        assert_eq!(err.kind(), ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn bound_bot_id_rejects_mismatched_requests() {
        let (server_stream, client_stream) = tokio::io::duplex(4096);
        let nonce = generate_nonce();
        let expected_nonce = nonce.clone();
        let server_task = tokio::spawn(async move {
            handle_connection(server_stream, expected_nonce, Arc::new(EchoHandler)).await;
        });

        let (r, mut w) = tokio::io::split(client_stream);
        let mut reader = BufReader::new(r);

        write_frame(
            &mut w,
            &PipeRequest::Handshake {
                nonce,
                bot_id: "bot_alpha".to_string(),
            },
        )
        .await
        .unwrap();
        let hs: PipeResponse =
            serde_json::from_str(&read_frame(&mut reader).await.unwrap().unwrap()).unwrap();
        assert_eq!(hs, PipeResponse::HandshakeOk);

        // Mismatched ListTools must be rejected with unauthorized.
        write_frame(
            &mut w,
            &PipeRequest::ListTools {
                bot_id: "bot_beta".to_string(),
            },
        )
        .await
        .unwrap();
        let list_resp: PipeResponse =
            serde_json::from_str(&read_frame(&mut reader).await.unwrap().unwrap()).unwrap();
        assert!(matches!(
            list_resp,
            PipeResponse::Error { ref code, .. } if code == "unauthorized"
        ));

        // Mismatched CallTool must also be rejected with unauthorized.
        write_frame(
            &mut w,
            &PipeRequest::CallTool {
                bot_id: "bot_beta".to_string(),
                tool_name: "click".to_string(),
                arguments: json!({}),
                action_id: None,
            },
        )
        .await
        .unwrap();
        let call_resp: PipeResponse =
            serde_json::from_str(&read_frame(&mut reader).await.unwrap().unwrap()).unwrap();
        assert!(matches!(
            call_resp,
            PipeResponse::Error { ref code, .. } if code == "unauthorized"
        ));

        // Matching bot_id continues to succeed on the same connection.
        write_frame(
            &mut w,
            &PipeRequest::ListTools {
                bot_id: "bot_alpha".to_string(),
            },
        )
        .await
        .unwrap();
        let ok_resp: PipeResponse =
            serde_json::from_str(&read_frame(&mut reader).await.unwrap().unwrap()).unwrap();
        assert!(matches!(ok_resp, PipeResponse::ToolsList { .. }));

        drop(w);
        drop(reader);
        tokio::time::timeout(Duration::from_secs(2), server_task)
            .await
            .expect("server task closes promptly after client disconnects")
            .expect("server task join");
    }

    #[tokio::test]
    async fn handshake_timeout_rejects_idle_client() {
        let (server_stream, client_stream) = tokio::io::duplex(1024);
        let nonce = generate_nonce();
        let server_task = tokio::spawn(async move {
            handle_connection_with_timeout(
                server_stream,
                nonce,
                Arc::new(EchoHandler),
                Duration::from_millis(30),
            )
            .await;
        });

        let (r, _w) = tokio::io::split(client_stream);
        let mut reader = BufReader::new(r);
        let raw = read_frame(&mut reader)
            .await
            .expect("read timeout error frame")
            .expect("error frame present");
        let resp: PipeResponse = serde_json::from_str(&raw).unwrap();
        assert!(matches!(
            resp,
            PipeResponse::Error { ref code, .. } if code == "handshake_timeout"
        ));
        assert!(read_frame(&mut reader).await.unwrap().is_none());
        let _ = server_task.await;
    }
}
