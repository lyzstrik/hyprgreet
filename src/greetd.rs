use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::sessions::{save_last_session_id, SessionEntry};

const PASSWORD_ONLY_FLAG: &str = "/run/hyprgreet/password-only";

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Request {
    CreateSession {
        username: String,
    },
    PostAuthMessageResponse {
        #[serde(skip_serializing_if = "Option::is_none")]
        response: Option<String>,
    },
    StartSession {
        cmd: Vec<String>,
        env: Vec<String>,
    },
    CancelSession,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Response {
    Success,
    Error {
        error_type: String,
        description: String,
    },
    AuthMessage {
        auth_message_type: String,
        auth_message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GreetdEvent {
    FingerprintReady(String),
    NeedPassword(String),
    Info(String),
    Error(String),
    Authenticated,
    SessionStarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionState {
    Idle,
    WaitingSecret,
    Authenticated,
}

#[derive(Debug)]
enum WorkerCmd {
    StartFingerprint { username: String },
    StartPassword { username: String },
    SubmitPassword { password: String },
    Launch { session: SessionEntry },
}

pub struct GreetdClient {
    cmd_tx: Sender<WorkerCmd>,
    sock_path: String,
    in_fp_wait: Arc<AtomicBool>,
    want_password_mode: Arc<AtomicBool>,
    pending_password: Arc<Mutex<Option<String>>>,
}

impl GreetdClient {
    pub fn spawn(event_tx: Sender<GreetdEvent>) -> Self {
        let sock_path = std::env::var("GREETD_SOCK").unwrap_or_default();
        Self::spawn_with_socket(sock_path, event_tx)
    }

    pub fn spawn_with_socket(sock_path: String, event_tx: Sender<GreetdEvent>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let in_fp_wait = Arc::new(AtomicBool::new(false));
        let want_password_mode = Arc::new(AtomicBool::new(false));
        let pending_password: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let in_fp_bg = Arc::clone(&in_fp_wait);
        let want_pw_bg = Arc::clone(&want_password_mode);
        let pending_pw_bg = Arc::clone(&pending_password);
        let sock_bg = sock_path.clone();

        clear_password_only_flag();

        thread::spawn(move || {
            let mut stream: Option<UnixStream> = None;
            let mut state = SessionState::Idle;

            let ensure_conn = |s: &mut Option<UnixStream>| -> Result<(), String> {
                if s.is_some() {
                    return Ok(());
                }
                if sock_bg.is_empty() {
                    return Err("GREETD_SOCK is not set".to_string());
                }
                let conn = UnixStream::connect(&sock_bg)
                    .map_err(|e| format!("Failed to connect to greetd: {e}"))?;
                *s = Some(conn);
                Ok(())
            };

            let cancel_active = |s: &mut Option<UnixStream>, st: &mut SessionState| {
                if *st == SessionState::Idle {
                    return;
                }
                if let Some(ref mut conn) = s {
                    let _ = roundtrip(conn, &Request::CancelSession);
                } else if !sock_bg.is_empty() {
                    if let Ok(mut conn) = UnixStream::connect(&sock_bg) {
                        let _ = roundtrip(&mut conn, &Request::CancelSession);
                    }
                }
                *st = SessionState::Idle;
            };

            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    WorkerCmd::StartFingerprint { username } => {
                        want_pw_bg.store(false, Ordering::SeqCst);
                        *pending_pw_bg.lock().unwrap() = None;
                        cancel_active(&mut stream, &mut state);
                        clear_password_only_flag();

                        if let Err(e) = ensure_conn(&mut stream) {
                            let _ = event_tx.send(GreetdEvent::Error(e));
                            continue;
                        }

                        in_fp_bg.store(true, Ordering::SeqCst);
                        state = drive_create_session(
                            &mut stream,
                            &sock_bg,
                            &username,
                            true,
                            &event_tx,
                            &want_pw_bg,
                            &pending_pw_bg,
                        );
                        in_fp_bg.store(false, Ordering::SeqCst);

                        // If user switched to Password while pam_fprintd was cancelled cleanly:
                        if state == SessionState::Idle && want_pw_bg.load(Ordering::SeqCst) {
                            set_password_only_flag();
                            if ensure_conn(&mut stream).is_ok() {
                                state = drive_create_session(
                                    &mut stream,
                                    &sock_bg,
                                    &username,
                                    false,
                                    &event_tx,
                                    &want_pw_bg,
                                    &pending_pw_bg,
                                );
                            }
                        }
                    }

                    WorkerCmd::StartPassword { username } => {
                        want_pw_bg.store(true, Ordering::SeqCst);
                        // If greetd already transitioned into WaitingSecret (e.g. after pam_fprintd
                        // timed out), reuse the live session instead of creating a duplicate!
                        if state == SessionState::WaitingSecret && stream.is_some() {
                            if let Some(pw) = pending_pw_bg.lock().unwrap().take() {
                                state = submit_secret(
                                    &mut stream,
                                    pw,
                                    &event_tx,
                                    &pending_pw_bg,
                                );
                            }
                            continue;
                        }

                        cancel_active(&mut stream, &mut state);
                        set_password_only_flag();

                        if let Err(e) = ensure_conn(&mut stream) {
                            let _ = event_tx.send(GreetdEvent::Error(e));
                            continue;
                        }

                        state = drive_create_session(
                            &mut stream,
                            &sock_bg,
                            &username,
                            false,
                            &event_tx,
                            &want_pw_bg,
                            &pending_pw_bg,
                        );
                    }

                    WorkerCmd::SubmitPassword { password } => {
                        if state != SessionState::WaitingSecret || stream.is_none() {
                            *pending_pw_bg.lock().unwrap() = Some(password);
                            continue;
                        }
                        state = submit_secret(&mut stream, password, &event_tx, &pending_pw_bg);
                    }

                    WorkerCmd::Launch { session } => {
                        if state != SessionState::Authenticated {
                            let _ = event_tx.send(GreetdEvent::Error("Session not authenticated".into()));
                            continue;
                        }
                        clear_password_only_flag();
                        save_last_session_id(&session.id);
                        let Some(ref mut conn) = stream else {
                            let _ = event_tx.send(GreetdEvent::Error("Session lost before start".into()));
                            state = SessionState::Idle;
                            continue;
                        };
                        let req = Request::StartSession {
                            cmd: session.command_args(),
                            env: session.session_env(),
                        };
                        match roundtrip(conn, &req) {
                            Ok(Response::Success) => {
                                let _ = event_tx.send(GreetdEvent::SessionStarted);
                                break;
                            }
                            Ok(Response::Error { description, .. }) => {
                                cancel_active(&mut stream, &mut state);
                                let _ = event_tx.send(GreetdEvent::Error(description));
                            }
                            Ok(_) => {
                                cancel_active(&mut stream, &mut state);
                                let _ = event_tx.send(GreetdEvent::Error("Unexpected greetd reply".into()));
                            }
                            Err(e) => {
                                stream = None;
                                state = SessionState::Idle;
                                let _ = event_tx.send(GreetdEvent::Error(e));
                            }
                        }
                    }
                }
            }
        });

        Self {
            cmd_tx,
            sock_path,
            in_fp_wait,
            want_password_mode,
            pending_password,
        }
    }

    pub fn start_fingerprint(&self, username: &str) {
        self.want_password_mode.store(false, Ordering::SeqCst);
        *self.pending_password.lock().unwrap() = None;
        let _ = self.cmd_tx.send(WorkerCmd::StartFingerprint {
            username: username.to_string(),
        });
    }

    pub fn start_password(&self, username: &str) {
        self.want_password_mode.store(true, Ordering::SeqCst);
        set_password_only_flag();

        // If the worker is currently blocked inside pam_fprintd, try an out-of-band
        // CancelSession with a short timeout. If greetd cancels immediately, the worker
        // wakes up and starts a clean password-only session. If greetd waits for
        // pam_fprintd to finish, the existing session transitions directly to pam_unix
        // without ever leaking a stale session.
        if self.in_fp_wait.load(Ordering::SeqCst) && !self.sock_path.is_empty() {
            let sock = self.sock_path.clone();
            thread::spawn(move || {
                if let Ok(mut conn) = UnixStream::connect(&sock) {
                    let _ = conn.set_read_timeout(Some(Duration::from_millis(400)));
                    let _ = conn.set_write_timeout(Some(Duration::from_millis(400)));
                    let _ = roundtrip(&mut conn, &Request::CancelSession);
                }
            });
        }

        let _ = self.cmd_tx.send(WorkerCmd::StartPassword {
            username: username.to_string(),
        });
    }

    pub fn submit_password(&self, password: String) {
        if self.in_fp_wait.load(Ordering::SeqCst) {
            *self.pending_password.lock().unwrap() = Some(password);
            return;
        }
        let _ = self.cmd_tx.send(WorkerCmd::SubmitPassword { password });
    }

    pub fn launch_session(&self, session: SessionEntry) {
        let _ = self.cmd_tx.send(WorkerCmd::Launch { session });
    }
}

fn drive_create_session(
    stream: &mut Option<UnixStream>,
    sock_path: &str,
    username: &str,
    fp_mode: bool,
    event_tx: &Sender<GreetdEvent>,
    want_pw: &Arc<AtomicBool>,
    pending_pw: &Arc<Mutex<Option<String>>>,
) -> SessionState {
    let mut sent_fp_ready = false;
    for attempt in 0..64 {
        if stream.is_none() {
            match UnixStream::connect(sock_path) {
                Ok(c) => *stream = Some(c),
                Err(e) => {
                    let _ = event_tx.send(GreetdEvent::Error(format!(
                        "Failed to connect to greetd: {e}"
                    )));
                    return SessionState::Idle;
                }
            }
        }
        let conn = stream.as_mut().unwrap();
        let outcome = drive_auth_loop(
            conn,
            Request::CreateSession {
                username: username.to_string(),
            },
            fp_mode,
            &mut sent_fp_ready,
            event_tx,
        );

        match outcome {
            AuthOutcome::Authenticated => return SessionState::Authenticated,
            AuthOutcome::WaitingSecret {
                prompt,
                had_fp_mismatch,
            } => {
                if let Some(pw) = pending_pw.lock().unwrap().take() {
                    return submit_secret(stream, pw, event_tx, pending_pw);
                }
                // Idle fingerprint timeout with zero finger mismatches and user still in
                // Fingerprint mode: silently recycle the PAM session so the sensor stays
                // ready forever without showing any timeout warning!
                if fp_mode && !had_fp_mismatch && !want_pw.load(Ordering::SeqCst) {
                    let _ = roundtrip(conn, &Request::CancelSession);
                    continue;
                }
                let _ = event_tx.send(GreetdEvent::NeedPassword(prompt));
                return SessionState::WaitingSecret;
            }
            AuthOutcome::SessionAlreadyActive if attempt < 63 => {
                // Defensive recovery: explicitly cancel stale session on greetd and retry
                let _ = roundtrip(conn, &Request::CancelSession);
                continue;
            }
            AuthOutcome::Cancelled => {
                *stream = None;
                return SessionState::Idle;
            }
            AuthOutcome::Failed(msg) => {
                let _ = roundtrip(conn, &Request::CancelSession);
                // If user already switched to password while fp failed, don't flash fp error
                if !(fp_mode && want_pw.load(Ordering::SeqCst)) {
                    let _ = event_tx.send(GreetdEvent::Error(msg));
                }
                return SessionState::Idle;
            }
            AuthOutcome::IoBroken(msg) => {
                *stream = None;
                if !(fp_mode && want_pw.load(Ordering::SeqCst)) {
                    let _ = event_tx.send(GreetdEvent::Error(msg));
                }
                return SessionState::Idle;
            }
            AuthOutcome::SessionAlreadyActive => {
                let _ = roundtrip(conn, &Request::CancelSession);
                let _ = event_tx.send(GreetdEvent::Error("Session busy — try again".into()));
                return SessionState::Idle;
            }
        }
    }
    SessionState::Idle
}

fn submit_secret(
    stream: &mut Option<UnixStream>,
    password: String,
    event_tx: &Sender<GreetdEvent>,
    pending_pw: &Arc<Mutex<Option<String>>>,
) -> SessionState {
    let Some(conn) = stream.as_mut() else {
        let _ = event_tx.send(GreetdEvent::Error("Connection lost".into()));
        return SessionState::Idle;
    };

    let mut dummy_ready = true;
    match drive_auth_loop(
        conn,
        Request::PostAuthMessageResponse {
            response: Some(password),
        },
        false,
        &mut dummy_ready,
        event_tx,
    ) {
        AuthOutcome::Authenticated => SessionState::Authenticated,
        AuthOutcome::WaitingSecret { prompt, .. } => {
            if let Some(pw) = pending_pw.lock().unwrap().take() {
                return submit_secret(stream, pw, event_tx, pending_pw);
            }
            let _ = event_tx.send(GreetdEvent::NeedPassword(prompt));
            SessionState::WaitingSecret
        }
        AuthOutcome::Cancelled => {
            *stream = None;
            SessionState::Idle
        }
        AuthOutcome::Failed(msg) => {
            let _ = roundtrip(conn, &Request::CancelSession);
            let _ = event_tx.send(GreetdEvent::Error(msg));
            SessionState::Idle
        }
        AuthOutcome::IoBroken(msg) => {
            *stream = None;
            let _ = event_tx.send(GreetdEvent::Error(msg));
            SessionState::Idle
        }
        AuthOutcome::SessionAlreadyActive => {
            let _ = roundtrip(conn, &Request::CancelSession);
            let _ = event_tx.send(GreetdEvent::Error("Session reset — try again".into()));
            SessionState::Idle
        }
    }
}

enum AuthOutcome {
    Authenticated,
    WaitingSecret {
        prompt: String,
        had_fp_mismatch: bool,
    },
    SessionAlreadyActive,
    Cancelled,
    Failed(String),
    IoBroken(String),
}

fn drive_auth_loop(
    conn: &mut UnixStream,
    initial_req: Request,
    fp_mode: bool,
    sent_fp_ready: &mut bool,
    event_tx: &Sender<GreetdEvent>,
) -> AuthOutcome {
    let mut next_req = Some(initial_req);
    let mut had_fp_mismatch = false;

    while let Some(req) = next_req.take() {
        match roundtrip(conn, &req) {
            Ok(Response::Success) => {
                let _ = event_tx.send(GreetdEvent::Authenticated);
                return AuthOutcome::Authenticated;
            }
            Ok(Response::Error {
                error_type,
                description,
            }) => {
                let lower = description.to_lowercase();
                if lower.contains("already") {
                    return AuthOutcome::SessionAlreadyActive;
                }
                if lower.contains("cancel") {
                    return AuthOutcome::Cancelled;
                }
                let msg = if error_type == "auth_error" {
                    "Incorrect password".to_string()
                } else if description.is_empty() {
                    "Login error".to_string()
                } else {
                    description
                };
                return AuthOutcome::Failed(msg);
            }
            Ok(Response::AuthMessage {
                auth_message_type,
                auth_message,
            }) => match auth_message_type.as_str() {
                "secret" | "visible" => {
                    let prompt = auth_message.trim().to_string();
                    return AuthOutcome::WaitingSecret {
                        prompt,
                        had_fp_mismatch,
                    };
                }
                "info" | "error" => {
                    let raw = auth_message.trim();
                    let lower = raw.to_lowercase();
                    // Quietly ignore idle fingerprint timeout message; drive_create_session
                    // will silently re-arm the sensor unless the user had failed finger scans.
                    if fp_mode && lower.contains("timed out") {
                        next_req = Some(Request::PostAuthMessageResponse { response: None });
                        continue;
                    }
                    if lower.contains("failed to match")
                        || lower.contains("not match")
                        || lower.contains("too short")
                        || lower.contains("center")
                        || lower.contains("retry")
                    {
                        had_fp_mismatch = true;
                    }
                    let cleaned = simplify_pam_msg(raw);
                    if fp_mode && !*sent_fp_ready && auth_message_type == "info" {
                        *sent_fp_ready = true;
                        let _ = event_tx.send(GreetdEvent::FingerprintReady(
                            if cleaned.is_empty() {
                                "Touch the sensor".to_string()
                            } else {
                                cleaned
                            },
                        ));
                    } else if !cleaned.is_empty() {
                        let _ = event_tx.send(GreetdEvent::Info(cleaned));
                    }
                    next_req = Some(Request::PostAuthMessageResponse { response: None });
                }
                _ => {
                    next_req = Some(Request::PostAuthMessageResponse { response: None });
                }
            },
            Err(e) => return AuthOutcome::IoBroken(e),
        }
    }

    AuthOutcome::Failed("Authentication interrupted".into())
}

fn simplify_pam_msg(msg: &str) -> String {
    let lower = msg.to_lowercase();
    if lower.contains("place your") && lower.contains("finger") {
        "Touch the sensor".to_string()
    } else if lower.contains("failed to match") || lower.contains("not match") {
        "Didn't match — try again".to_string()
    } else if lower.contains("too short") {
        "Hold slightly longer".to_string()
    } else if lower.contains("center") {
        "Center your finger".to_string()
    } else if lower.contains("timed out") {
        "Timed out — use password".to_string()
    } else {
        msg.to_string()
    }
}

fn roundtrip(stream: &mut UnixStream, req: &Request) -> Result<Response, String> {
    let payload = serde_json::to_vec(req).map_err(|e| format!("JSON encode error: {e}"))?;
    let len = (payload.len() as u32).to_ne_bytes();
    stream
        .write_all(&len)
        .and_then(|_| stream.write_all(&payload))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("greetd write error: {e}"))?;

    let mut len_buf = [0u8; 4];
    stream
        .read_exact(&mut len_buf)
        .map_err(|e| format!("greetd read error: {e}"))?;
    let resp_len = u32::from_ne_bytes(len_buf) as usize;
    if resp_len > 1024 * 1024 {
        return Err("greetd response too large".into());
    }
    let mut body = vec![0u8; resp_len];
    stream
        .read_exact(&mut body)
        .map_err(|e| format!("greetd body read error: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| format!("greetd JSON decode error: {e}"))
}

fn set_password_only_flag() {
    let path = Path::new(PASSWORD_ONLY_FLAG);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, b"1\n");
}

pub fn clear_password_only_flag() {
    let _ = fs::remove_file(PASSWORD_ONLY_FLAG);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn read_req(stream: &mut UnixStream) -> serde_json::Value {
        let mut lb = [0u8; 4];
        stream.read_exact(&mut lb).unwrap();
        let n = u32::from_ne_bytes(lb) as usize;
        let mut buf = vec![0u8; n];
        stream.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    fn write_resp(stream: &mut UnixStream, v: serde_json::Value) {
        let b = serde_json::to_vec(&v).unwrap();
        stream.write_all(&(b.len() as u32).to_ne_bytes()).unwrap();
        stream.write_all(&b).unwrap();
        stream.flush().unwrap();
    }

    #[test]
    fn recovers_after_fp_timeout_and_allows_switching_back() {
        let sock = format!("/tmp/hyprgreet-test-{}.sock", std::process::id());
        let _ = fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();

            // 1. Idle fingerprint session times out (no mismatch) -> client MUST silently
            // send cancel_session and re-arm create_session without emitting NeedPassword!
            let req = read_req(&mut conn);
            assert_eq!(req["type"], "create_session");
            write_resp(
                &mut conn,
                serde_json::json!({
                    "type": "auth_message",
                    "auth_message_type": "info",
                    "auth_message": "Place your right index finger on the fingerprint reader"
                }),
            );
            let req = read_req(&mut conn);
            assert_eq!(req["type"], "post_auth_message_response");
            write_resp(
                &mut conn,
                serde_json::json!({
                    "type": "auth_message",
                    "auth_message_type": "error",
                    "auth_message": "Verification timed out"
                }),
            );
            let req = read_req(&mut conn);
            assert_eq!(req["type"], "post_auth_message_response");
            write_resp(
                &mut conn,
                serde_json::json!({
                    "type": "auth_message",
                    "auth_message_type": "secret",
                    "auth_message": "Password:"
                }),
            );

            // Client silently recycles via cancel_session -> create_session -> finger succeeds!
            let req = read_req(&mut conn);
            assert_eq!(req["type"], "cancel_session");
            write_resp(&mut conn, serde_json::json!({ "type": "success" }));

            let req = read_req(&mut conn);
            assert_eq!(req["type"], "create_session");
            write_resp(&mut conn, serde_json::json!({ "type": "success" }));
        });

        let (tx, rx) = mpsc::channel();
        let client = GreetdClient::spawn_with_socket(sock.clone(), tx);
        client.start_fingerprint("lyzi");

        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::FingerprintReady("Touch the sensor".into())
        );
        // Next event is Authenticated directly — NO spurious NeedPassword or timeout error!
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::Authenticated
        );

        server.join().unwrap();
        let _ = fs::remove_file(&sock);
    }

    #[test]
    fn auto_recovers_from_session_already_being_configured() {
        let sock = format!("/tmp/hyprgreet-test-recover-{}.sock", std::process::id());
        let _ = fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();

            // Simulate stale session error on first CreateSession
            let req = read_req(&mut conn);
            assert_eq!(req["type"], "create_session");
            write_resp(
                &mut conn,
                serde_json::json!({
                    "type": "error",
                    "error_type": "error",
                    "description": "a session is already being configured"
                }),
            );

            // Client must send cancel_session and retry create_session!
            let req = read_req(&mut conn);
            assert_eq!(req["type"], "cancel_session");
            write_resp(&mut conn, serde_json::json!({ "type": "success" }));

            let req = read_req(&mut conn);
            assert_eq!(req["type"], "create_session");
            write_resp(
                &mut conn,
                serde_json::json!({
                    "type": "auth_message",
                    "auth_message_type": "secret",
                    "auth_message": "Password:"
                }),
            );

            let req = read_req(&mut conn);
            assert_eq!(req["type"], "post_auth_message_response");
            assert_eq!(req["response"], "hunter2");
            write_resp(&mut conn, serde_json::json!({ "type": "success" }));
        });

        let (tx, rx) = mpsc::channel();
        let client = GreetdClient::spawn_with_socket(sock.clone(), tx);
        client.start_password("lyzi");

        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::NeedPassword("Password:".into())
        );

        client.submit_password("hunter2".into());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::Authenticated
        );

        server.join().unwrap();
        let _ = fs::remove_file(&sock);
    }
}
