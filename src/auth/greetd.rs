use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::auth::pam::{extract_lockout_message, zeroize_bytes};
use crate::platform::sessions::{save_last_session_id, SessionEntry};

const PASSWORD_ONLY_FLAG: &str = "/run/hyprgreet/password-only";

#[derive(Serialize)]
#[serde(transparent)]
struct Password(String);

impl Drop for Password {
    fn drop(&mut self) {
        crate::security::wipe_string(&mut self.0);
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Request {
    CreateSession {
        username: String,
    },
    PostAuthMessageResponse {
        #[serde(skip_serializing_if = "Option::is_none")]
        response: Option<Password>,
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

enum WorkerCmd {
    StartFingerprint { username: String },
    StartPassword { username: String },
    SubmitPassword { password: Password },
    Launch { session: SessionEntry },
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

pub struct GreetdClient {
    cmd_tx: Sender<WorkerCmd>,
    sock_path: String,
    in_fp_wait: Arc<AtomicBool>,
    want_password_mode: Arc<AtomicBool>,
    pending_password: Arc<Mutex<Option<Password>>>,
}

impl GreetdClient {
    pub fn spawn(event_tx: Sender<GreetdEvent>) -> Self {
        Self::spawn_with_socket(std::env::var("GREETD_SOCK").unwrap_or_default(), event_tx)
    }

    pub fn spawn_with_socket(sock_path: String, event_tx: Sender<GreetdEvent>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let in_fp_wait = Arc::new(AtomicBool::new(false));
        let want_password_mode = Arc::new(AtomicBool::new(false));
        let pending_password: Arc<Mutex<Option<Password>>> = Arc::new(Mutex::new(None));

        let (in_fp_bg, want_pw_bg, pending_pw_bg, sock_bg) = (
            Arc::clone(&in_fp_wait),
            Arc::clone(&want_password_mode),
            Arc::clone(&pending_password),
            sock_path.clone(),
        );
        clear_password_only_flag();

        thread::spawn(move || {
            let mut stream: Option<UnixStream> = None;
            let mut state = SessionState::Idle;
            let mut active_user: Option<String> = None;

            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    WorkerCmd::StartFingerprint { username } => {
                        want_pw_bg.store(false, Ordering::SeqCst);
                        clear_pending_pw(&pending_pw_bg);
                        cancel_active(&mut stream, &sock_bg, &mut state);
                        clear_password_only_flag();

                        in_fp_bg.store(true, Ordering::SeqCst);
                        state = drive_create(
                            &mut stream,
                            &sock_bg,
                            &username,
                            true,
                            &event_tx,
                            &want_pw_bg,
                            &pending_pw_bg,
                        );
                        in_fp_bg.store(false, Ordering::SeqCst);
                        active_user = (state != SessionState::Idle).then(|| username.clone());

                        if state == SessionState::Idle && want_pw_bg.load(Ordering::SeqCst) {
                            set_password_only_flag();
                            state = drive_create(
                                &mut stream,
                                &sock_bg,
                                &username,
                                false,
                                &event_tx,
                                &want_pw_bg,
                                &pending_pw_bg,
                            );
                            active_user = (state != SessionState::Idle).then_some(username);
                        }
                    }
                    WorkerCmd::StartPassword { username } => {
                        want_pw_bg.store(true, Ordering::SeqCst);
                        if state == SessionState::WaitingSecret
                            && stream.is_some()
                            && active_user.as_deref() == Some(username.as_str())
                        {
                            let queued = pending_pw_bg.lock().unwrap().take();
                            if let Some(pw) = queued {
                                state = submit_secret(&mut stream, pw, &event_tx, &pending_pw_bg);
                                if state == SessionState::Idle {
                                    active_user = None;
                                }
                            }
                            continue;
                        }
                        cancel_active(&mut stream, &sock_bg, &mut state);
                        set_password_only_flag();
                        state = drive_create(
                            &mut stream,
                            &sock_bg,
                            &username,
                            false,
                            &event_tx,
                            &want_pw_bg,
                            &pending_pw_bg,
                        );
                        active_user = (state != SessionState::Idle).then_some(username);
                    }
                    WorkerCmd::SubmitPassword { password } => {
                        if state != SessionState::WaitingSecret || stream.is_none() {
                            replace_pending_pw(&pending_pw_bg, Some(password));
                            continue;
                        }
                        state = submit_secret(&mut stream, password, &event_tx, &pending_pw_bg);
                        if state == SessionState::Idle {
                            active_user = None;
                        }
                    }
                    WorkerCmd::Launch { session } => {
                        if launch(&mut stream, &sock_bg, &mut state, session, &event_tx) {
                            break;
                        }
                        if state == SessionState::Idle {
                            active_user = None;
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
        clear_pending_pw(&self.pending_password);
        let _ = self.cmd_tx.send(WorkerCmd::StartFingerprint {
            username: username.into(),
        });
    }

    pub fn start_password(&self, username: &str) {
        self.want_password_mode.store(true, Ordering::SeqCst);
        set_password_only_flag();
        if self.in_fp_wait.load(Ordering::SeqCst) && !self.sock_path.is_empty() {
            let sock = self.sock_path.clone();
            thread::spawn(move || {
                if let Ok(mut conn) = UnixStream::connect(&sock) {
                    let _ = conn.set_read_timeout(Some(Duration::from_millis(400)));
                    let _ = conn.set_write_timeout(Some(Duration::from_millis(400)));
                    let _ = roundtrip(&mut conn, Request::CancelSession);
                }
            });
        }
        let _ = self.cmd_tx.send(WorkerCmd::StartPassword {
            username: username.into(),
        });
    }

    pub fn submit_password(&self, password: String) {
        let password = Password(password);
        if self.in_fp_wait.load(Ordering::SeqCst) {
            replace_pending_pw(&self.pending_password, Some(password));
        } else {
            let _ = self.cmd_tx.send(WorkerCmd::SubmitPassword { password });
        }
    }

    pub fn launch_session(&self, session: SessionEntry) {
        let _ = self.cmd_tx.send(WorkerCmd::Launch { session });
    }
}

fn cancel_active(stream: &mut Option<UnixStream>, sock: &str, state: &mut SessionState) {
    if *state == SessionState::Idle {
        return;
    }
    if let Some(ref mut conn) = stream {
        let _ = roundtrip(conn, Request::CancelSession);
    } else if !sock.is_empty() {
        if let Ok(mut conn) = UnixStream::connect(sock) {
            let _ = roundtrip(&mut conn, Request::CancelSession);
        }
    }
    *state = SessionState::Idle;
}

fn launch(
    stream: &mut Option<UnixStream>,
    sock: &str,
    state: &mut SessionState,
    session: SessionEntry,
    tx: &Sender<GreetdEvent>,
) -> bool {
    if *state != SessionState::Authenticated {
        let _ = tx.send(GreetdEvent::Error("Session not authenticated".into()));
        return false;
    }
    clear_password_only_flag();
    save_last_session_id(&session.id);
    let Some(ref mut conn) = stream else {
        let _ = tx.send(GreetdEvent::Error("Session lost before start".into()));
        *state = SessionState::Idle;
        return false;
    };
    let req = Request::StartSession {
        cmd: session.command_args(),
        env: session.session_env(),
    };
    match roundtrip(conn, req) {
        Ok(Response::Success) => {
            let _ = tx.send(GreetdEvent::SessionStarted);
            true
        }
        Ok(Response::Error { description, .. }) => {
            cancel_active(stream, sock, state);
            let _ = tx.send(GreetdEvent::Error(description));
            false
        }
        Ok(_) => {
            cancel_active(stream, sock, state);
            let _ = tx.send(GreetdEvent::Error("Unexpected greetd reply".into()));
            false
        }
        Err(e) => {
            *stream = None;
            *state = SessionState::Idle;
            let _ = tx.send(GreetdEvent::Error(e));
            false
        }
    }
}

fn drive_create(
    stream: &mut Option<UnixStream>,
    sock: &str,
    username: &str,
    fp_mode: bool,
    tx: &Sender<GreetdEvent>,
    want_pw: &Arc<AtomicBool>,
    pending_pw: &Arc<Mutex<Option<Password>>>,
) -> SessionState {
    let mut sent_fp_ready = false;
    for attempt in 0..64 {
        if stream.is_none() {
            if sock.is_empty() {
                let _ = tx.send(GreetdEvent::Error("GREETD_SOCK is not set".into()));
                return SessionState::Idle;
            }
            match UnixStream::connect(sock) {
                Ok(c) => *stream = Some(c),
                Err(e) => {
                    let _ = tx.send(GreetdEvent::Error(format!("greetd connect failed: {e}")));
                    return SessionState::Idle;
                }
            }
        }
        let conn = stream.as_mut().unwrap();
        match drive_auth_loop(
            conn,
            Request::CreateSession {
                username: username.into(),
            },
            fp_mode,
            &mut sent_fp_ready,
            tx,
        ) {
            AuthOutcome::Authenticated => return SessionState::Authenticated,
            AuthOutcome::WaitingSecret {
                prompt,
                had_fp_mismatch,
            } => {
                let queued = pending_pw.lock().unwrap().take();
                if let Some(pw) = queued {
                    return submit_secret(stream, pw, tx, pending_pw);
                }
                if fp_mode && !had_fp_mismatch && !want_pw.load(Ordering::SeqCst) {
                    let _ = roundtrip(conn, Request::CancelSession);
                    continue;
                }
                let _ = tx.send(GreetdEvent::NeedPassword(prompt));
                return SessionState::WaitingSecret;
            }
            AuthOutcome::SessionAlreadyActive if attempt < 63 => {
                let _ = roundtrip(conn, Request::CancelSession);
            }
            AuthOutcome::Cancelled => {
                *stream = None;
                return SessionState::Idle;
            }
            AuthOutcome::Failed(msg) => {
                let _ = roundtrip(conn, Request::CancelSession);
                if !(fp_mode && want_pw.load(Ordering::SeqCst)) {
                    let _ = tx.send(GreetdEvent::Error(msg));
                }
                return SessionState::Idle;
            }
            AuthOutcome::IoBroken(msg) => {
                *stream = None;
                if !(fp_mode && want_pw.load(Ordering::SeqCst)) {
                    let _ = tx.send(GreetdEvent::Error(msg));
                }
                return SessionState::Idle;
            }
            AuthOutcome::SessionAlreadyActive => {
                let _ = roundtrip(conn, Request::CancelSession);
                let _ = tx.send(GreetdEvent::Error("Session busy — try again".into()));
                return SessionState::Idle;
            }
        }
    }
    SessionState::Idle
}

fn submit_secret(
    stream: &mut Option<UnixStream>,
    password: Password,
    tx: &Sender<GreetdEvent>,
    pending_pw: &Arc<Mutex<Option<Password>>>,
) -> SessionState {
    let Some(conn) = stream.as_mut() else {
        drop(password);
        let _ = tx.send(GreetdEvent::Error("Connection lost".into()));
        return SessionState::Idle;
    };
    let mut dummy = true;
    match drive_auth_loop(
        conn,
        Request::PostAuthMessageResponse {
            response: Some(password),
        },
        false,
        &mut dummy,
        tx,
    ) {
        AuthOutcome::Authenticated => SessionState::Authenticated,
        AuthOutcome::WaitingSecret { prompt, .. } => {
            let queued = pending_pw.lock().unwrap().take();
            if let Some(pw) = queued {
                return submit_secret(stream, pw, tx, pending_pw);
            }
            let _ = tx.send(GreetdEvent::NeedPassword(prompt));
            SessionState::WaitingSecret
        }
        AuthOutcome::Cancelled => {
            *stream = None;
            SessionState::Idle
        }
        AuthOutcome::Failed(msg) => {
            let _ = roundtrip(conn, Request::CancelSession);
            let _ = tx.send(GreetdEvent::Error(msg));
            SessionState::Idle
        }
        AuthOutcome::IoBroken(msg) => {
            *stream = None;
            let _ = tx.send(GreetdEvent::Error(msg));
            SessionState::Idle
        }
        AuthOutcome::SessionAlreadyActive => {
            let _ = roundtrip(conn, Request::CancelSession);
            let _ = tx.send(GreetdEvent::Error("Session reset — try again".into()));
            SessionState::Idle
        }
    }
}

fn drive_auth_loop(
    conn: &mut UnixStream,
    initial_req: Request,
    fp_mode: bool,
    sent_fp_ready: &mut bool,
    tx: &Sender<GreetdEvent>,
) -> AuthOutcome {
    let mut next_req = Some(initial_req);
    let mut had_fp_mismatch = false;
    let mut pam_notices: Vec<String> = Vec::new();

    while let Some(req) = next_req.take() {
        match roundtrip(conn, req) {
            Ok(Response::Success) => {
                let _ = tx.send(GreetdEvent::Authenticated);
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
                if let Some(lockout) = extract_lockout_message(&pam_notices) {
                    return AuthOutcome::Failed(lockout);
                }
                let msg = if error_type == "auth_error" {
                    "Incorrect password".into()
                } else if description.is_empty() {
                    "Login error".into()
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
                    return AuthOutcome::WaitingSecret {
                        prompt: auth_message.trim().into(),
                        had_fp_mismatch,
                    };
                }
                "info" | "error" => {
                    let raw = auth_message.trim();
                    if !raw.is_empty() && pam_notices.len() < 8 {
                        pam_notices.push(raw.into());
                    }
                    let lower = raw.to_lowercase();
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
                        let msg = if cleaned.is_empty() {
                            "Touch the sensor".into()
                        } else {
                            cleaned
                        };
                        let _ = tx.send(GreetdEvent::FingerprintReady(msg));
                    } else if !cleaned.is_empty() {
                        let _ = tx.send(GreetdEvent::Info(cleaned));
                    }
                    next_req = Some(Request::PostAuthMessageResponse { response: None });
                }
                _ => next_req = Some(Request::PostAuthMessageResponse { response: None }),
            },
            Err(e) => return AuthOutcome::IoBroken(e),
        }
    }
    AuthOutcome::Failed("Authentication interrupted".into())
}

fn simplify_pam_msg(msg: &str) -> String {
    let lower = msg.to_lowercase();
    if lower.contains("place your") && lower.contains("finger") {
        "Touch the sensor".into()
    } else if lower.contains("failed to match") || lower.contains("not match") {
        "Didn't match — try again".into()
    } else if lower.contains("too short") {
        "Hold slightly longer".into()
    } else if lower.contains("center") {
        "Center your finger".into()
    } else {
        msg.into()
    }
}

fn roundtrip(stream: &mut UnixStream, req: Request) -> Result<Response, String> {
    // Reserve room for worst-case JSON escaping to avoid reallocating secrets.
    let capacity = match &req {
        Request::PostAuthMessageResponse { response: Some(pw) } => 128 + 6 * pw.0.len(),
        _ => 128,
    };
    let mut payload = Vec::with_capacity(capacity);
    let encoded = serde_json::to_writer(&mut payload, &req);
    drop(req);
    if let Err(e) = encoded {
        zeroize_bytes(&mut payload);
        return Err(format!("JSON encode error: {e}"));
    }
    let write_res = stream
        .write_all(&(payload.len() as u32).to_ne_bytes())
        .and_then(|_| stream.write_all(&payload))
        .and_then(|_| stream.flush());
    zeroize_bytes(&mut payload);
    write_res.map_err(|e| format!("greetd write error: {e}"))?;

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

fn replace_pending_pw(slot: &Arc<Mutex<Option<Password>>>, next: Option<Password>) {
    *slot.lock().unwrap() = next;
}

fn clear_pending_pw(slot: &Arc<Mutex<Option<Password>>>) {
    replace_pending_pw(slot, None);
}

fn set_password_only_flag() {
    let path = Path::new(PASSWORD_ONLY_FLAG);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        let _ = file.write_all(b"1\n");
    }
}

pub fn clear_password_only_flag() {
    let _ = fs::remove_file(PASSWORD_ONLY_FLAG);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn read_req(s: &mut UnixStream) -> serde_json::Value {
        let mut lb = [0u8; 4];
        s.read_exact(&mut lb).unwrap();
        let mut buf = vec![0u8; u32::from_ne_bytes(lb) as usize];
        s.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    fn write_resp(s: &mut UnixStream, v: serde_json::Value) {
        let b = serde_json::to_vec(&v).unwrap();
        s.write_all(&(b.len() as u32).to_ne_bytes()).unwrap();
        s.write_all(&b).unwrap();
        s.flush().unwrap();
    }

    #[test]
    fn silently_recycles_idle_fp_timeout() {
        let sock = format!("/tmp/hyprgreet-test-idle-{}.sock", std::process::id());
        let _ = fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            assert_eq!(read_req(&mut conn)["type"], "create_session");
            write_resp(
                &mut conn,
                serde_json::json!({"type":"auth_message","auth_message_type":"info","auth_message":"Place your finger"}),
            );
            assert_eq!(read_req(&mut conn)["type"], "post_auth_message_response");
            write_resp(
                &mut conn,
                serde_json::json!({"type":"auth_message","auth_message_type":"error","auth_message":"Verification timed out"}),
            );
            assert_eq!(read_req(&mut conn)["type"], "post_auth_message_response");
            write_resp(
                &mut conn,
                serde_json::json!({"type":"auth_message","auth_message_type":"secret","auth_message":"Password:"}),
            );
            assert_eq!(read_req(&mut conn)["type"], "cancel_session");
            write_resp(&mut conn, serde_json::json!({"type":"success"}));
            assert_eq!(read_req(&mut conn)["type"], "create_session");
            write_resp(&mut conn, serde_json::json!({"type":"success"}));
        });

        let (tx, rx) = mpsc::channel();
        let client = GreetdClient::spawn_with_socket(sock.clone(), tx);
        client.start_fingerprint("user");
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::FingerprintReady("Touch the sensor".into())
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::Authenticated
        );
        server.join().unwrap();
        let _ = fs::remove_file(&sock);
    }

    #[test]
    fn recovers_from_stale_session_error() {
        let sock = format!("/tmp/hyprgreet-test-stale-{}.sock", std::process::id());
        let _ = fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            assert_eq!(read_req(&mut conn)["type"], "create_session");
            write_resp(
                &mut conn,
                serde_json::json!({"type":"error","error_type":"error","description":"a session is already being configured"}),
            );
            assert_eq!(read_req(&mut conn)["type"], "cancel_session");
            write_resp(&mut conn, serde_json::json!({"type":"success"}));
            assert_eq!(read_req(&mut conn)["type"], "create_session");
            write_resp(
                &mut conn,
                serde_json::json!({"type":"auth_message","auth_message_type":"secret","auth_message":"Password:"}),
            );
            let r = read_req(&mut conn);
            assert_eq!(r["response"], "secret");
            write_resp(&mut conn, serde_json::json!({"type":"success"}));
        });

        let (tx, rx) = mpsc::channel();
        let client = GreetdClient::spawn_with_socket(sock.clone(), tx);
        client.start_password("user");
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::NeedPassword("Password:".into())
        );
        client.submit_password("secret".into());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            GreetdEvent::Authenticated
        );
        server.join().unwrap();
        let _ = fs::remove_file(&sock);
    }
}
