use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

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

#[derive(Debug, Clone)]
pub enum GreetdEvent {
    FingerprintReady(String),
    NeedPassword(String),
    Info(String),
    Error(String),
    Authenticated,
    SessionStarted,
}

#[derive(Debug)]
enum WorkerCmd {
    StartFingerprint { username: String, gen: u64 },
    StartPassword { username: String, gen: u64 },
    SubmitPassword { password: String, gen: u64 },
    Launch { session: SessionEntry, gen: u64 },
}

pub struct GreetdClient {
    cmd_tx: Sender<WorkerCmd>,
    active_stream: Arc<Mutex<Option<UnixStream>>>,
    gen: Arc<Mutex<u64>>,
}

impl GreetdClient {
    pub fn spawn(event_tx: Sender<GreetdEvent>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let active_stream: Arc<Mutex<Option<UnixStream>>> = Arc::new(Mutex::new(None));
        let active_stream_bg = Arc::clone(&active_stream);
        let gen = Arc::new(Mutex::new(0u64));
        let gen_bg = Arc::clone(&gen);

        // Clear any stale password-only flag on greeter startup
        clear_password_only_flag();

        thread::spawn(move || {
            let mut stream: Option<UnixStream> = None;

            let is_stale = |cmd_gen: u64| -> bool {
                *gen_bg.lock().unwrap() != cmd_gen
            };

            let close_stream = |s: &mut Option<UnixStream>| {
                if let Some(conn) = s.take() {
                    let _ = conn.shutdown(Shutdown::Both);
                }
                *active_stream_bg.lock().unwrap() = None;
            };

            let connect_fresh = |s: &mut Option<UnixStream>| -> Result<(), String> {
                close_stream(s);
                let sock = std::env::var("GREETD_SOCK")
                    .map_err(|_| "GREETD_SOCK is not set".to_string())?;
                let conn = UnixStream::connect(&sock)
                    .map_err(|e| format!("Failed to connect to greetd: {e}"))?;
                let clone = conn.try_clone().ok();
                *active_stream_bg.lock().unwrap() = clone;
                *s = Some(conn);
                Ok(())
            };

            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    WorkerCmd::StartFingerprint { username, gen: g } => {
                        if is_stale(g) {
                            continue;
                        }
                        clear_password_only_flag();
                        if let Err(e) = connect_fresh(&mut stream) {
                            let _ = event_tx.send(GreetdEvent::Error(e));
                            continue;
                        }
                        let conn = stream.as_mut().unwrap();
                        drive_auth(conn, Request::CreateSession { username }, true, &event_tx, &gen_bg, g);
                    }
                    WorkerCmd::StartPassword { username, gen: g } => {
                        if is_stale(g) {
                            continue;
                        }
                        set_password_only_flag();
                        if let Err(e) = connect_fresh(&mut stream) {
                            let _ = event_tx.send(GreetdEvent::Error(e));
                            continue;
                        }
                        let conn = stream.as_mut().unwrap();
                        drive_auth(conn, Request::CreateSession { username }, false, &event_tx, &gen_bg, g);
                    }
                    WorkerCmd::SubmitPassword { password, gen: g } => {
                        if is_stale(g) {
                            continue;
                        }
                        let Some(conn) = stream.as_mut() else {
                            let _ = event_tx.send(GreetdEvent::Error("No active login session".into()));
                            continue;
                        };
                        drive_auth(
                            conn,
                            Request::PostAuthMessageResponse {
                                response: Some(password),
                            },
                            false,
                            &event_tx,
                            &gen_bg,
                            g,
                        );
                    }
                    WorkerCmd::Launch { session, gen: g } => {
                        if is_stale(g) {
                            continue;
                        }
                        clear_password_only_flag();
                        save_last_session_id(&session.id);
                        let Some(conn) = stream.as_mut() else {
                            let _ = event_tx.send(GreetdEvent::Error("Session lost before start".into()));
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
                                let _ = event_tx.send(GreetdEvent::Error(description));
                            }
                            Ok(_) => {
                                let _ = event_tx.send(GreetdEvent::Error("Unexpected greetd reply".into()));
                            }
                            Err(e) => {
                                let _ = event_tx.send(GreetdEvent::Error(e));
                            }
                        }
                    }
                }
            }
        });

        Self {
            cmd_tx,
            active_stream,
            gen,
        }
    }

    fn bump_and_abort(&self) -> u64 {
        let mut g = self.gen.lock().unwrap();
        *g += 1;
        let next = *g;
        drop(g);
        if let Some(stream) = self.active_stream.lock().unwrap().as_ref() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        next
    }

    pub fn start_fingerprint(&self, username: &str) {
        let g = self.bump_and_abort();
        let _ = self.cmd_tx.send(WorkerCmd::StartFingerprint {
            username: username.to_string(),
            gen: g,
        });
    }

    pub fn start_password(&self, username: &str) {
        let g = self.bump_and_abort();
        let _ = self.cmd_tx.send(WorkerCmd::StartPassword {
            username: username.to_string(),
            gen: g,
        });
    }

    pub fn submit_password(&self, password: String) {
        let g = *self.gen.lock().unwrap();
        let _ = self.cmd_tx.send(WorkerCmd::SubmitPassword { password, gen: g });
    }

    pub fn launch_session(&self, session: SessionEntry) {
        let g = *self.gen.lock().unwrap();
        let _ = self.cmd_tx.send(WorkerCmd::Launch { session, gen: g });
    }
}

fn drive_auth(
    conn: &mut UnixStream,
    initial_req: Request,
    fp_mode: bool,
    event_tx: &Sender<GreetdEvent>,
    gen_lock: &Arc<Mutex<u64>>,
    expected_gen: u64,
) {
    let mut next_req = Some(initial_req);
    let mut sent_fp_ready = false;

    while let Some(req) = next_req.take() {
        if *gen_lock.lock().unwrap() != expected_gen {
            return;
        }
        match roundtrip(conn, &req) {
            Ok(Response::Success) => {
                if *gen_lock.lock().unwrap() == expected_gen {
                    let _ = event_tx.send(GreetdEvent::Authenticated);
                }
                return;
            }
            Ok(Response::Error {
                error_type,
                description,
            }) => {
                if *gen_lock.lock().unwrap() == expected_gen {
                    let msg = if error_type == "auth_error" {
                        "Authentication failed".to_string()
                    } else if description.is_empty() {
                        "Login error".to_string()
                    } else {
                        description
                    };
                    let _ = event_tx.send(GreetdEvent::Error(msg));
                }
                return;
            }
            Ok(Response::AuthMessage {
                auth_message_type,
                auth_message,
            }) => {
                if *gen_lock.lock().unwrap() != expected_gen {
                    return;
                }
                match auth_message_type.as_str() {
                    "secret" | "visible" => {
                        let prompt = auth_message.trim().to_string();
                        let _ = event_tx.send(GreetdEvent::NeedPassword(prompt));
                        return;
                    }
                    "info" => {
                        let cleaned = auth_message.trim().to_string();
                        if fp_mode && !sent_fp_ready {
                            sent_fp_ready = true;
                            let _ = event_tx.send(GreetdEvent::FingerprintReady(
                                if cleaned.is_empty() {
                                    "Touch the sensor".to_string()
                                } else {
                                    simplify_pam_msg(&cleaned)
                                },
                            ));
                        } else if !cleaned.is_empty() {
                            let _ = event_tx.send(GreetdEvent::Info(simplify_pam_msg(&cleaned)));
                        }
                        next_req = Some(Request::PostAuthMessageResponse { response: None });
                    }
                    "error" => {
                        let cleaned = simplify_pam_msg(auth_message.trim());
                        if !cleaned.is_empty() {
                            let _ = event_tx.send(GreetdEvent::Info(cleaned));
                        }
                        next_req = Some(Request::PostAuthMessageResponse { response: None });
                    }
                    _ => {
                        next_req = Some(Request::PostAuthMessageResponse { response: None });
                    }
                }
            }
            Err(e) => {
                // If aborted intentionally due to mode switch, stay quiet
                if *gen_lock.lock().unwrap() == expected_gen {
                    let _ = event_tx.send(GreetdEvent::Error(e));
                }
                return;
            }
        }
    }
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
