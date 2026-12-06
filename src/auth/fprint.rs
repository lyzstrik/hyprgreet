use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use zbus::blocking::connection::Builder as ConnectionBuilder;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MessageType;
use zbus::names::OwnedUniqueName;
use zbus::zvariant::OwnedObjectPath;
use zbus::MatchRule;

const FPRINT_SERVICE: &str = "net.reactivated.Fprint";
const MANAGER_PATH: &str = "/net/reactivated/Fprint/Manager";
const MANAGER_IFACE: &str = "net.reactivated.Fprint.Manager";
const DEVICE_IFACE: &str = "net.reactivated.Fprint.Device";
const DBUS_SERVICE: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";

#[derive(Debug, Clone)]
pub enum FprintEvent {
    Ready,
    Match,
    Retry(String),
    NoMatch { remaining: u8 },
    Unavailable,
}

enum BusSignal {
    Verify(String, bool),
    OwnerLost,
}

/// RAII guard ensuring `Device.Release` is always called once claimed.
struct ClaimGuard<'a> {
    conn: &'a Connection,
    owner: &'a OwnedUniqueName,
    dev: &'a OwnedObjectPath,
}

impl Drop for ClaimGuard<'_> {
    fn drop(&mut self) {
        let _ = self.conn.call_method(
            Some(self.owner.as_str()),
            self.dev.as_str(),
            Some(DEVICE_IFACE),
            "Release",
            &(),
        );
    }
}

fn get_default_device(conn: &Connection) -> Option<OwnedObjectPath> {
    let reply = conn
        .call_method(
            Some(FPRINT_SERVICE),
            MANAGER_PATH,
            Some(MANAGER_IFACE),
            "GetDefaultDevice",
            &(),
        )
        .ok()?;
    reply.body().deserialize().ok()
}

fn get_fprintd_owner(conn: &Connection) -> Option<OwnedUniqueName> {
    let reply = conn
        .call_method(
            Some(DBUS_SERVICE),
            DBUS_PATH,
            Some(DBUS_SERVICE),
            "GetNameOwner",
            &(FPRINT_SERVICE,),
        )
        .ok()?;
    reply.body().deserialize().ok()
}

fn has_enrolled_fingers(
    conn: &Connection,
    owner: &OwnedUniqueName,
    dev: &OwnedObjectPath,
    user: &str,
) -> bool {
    conn.call_method(
        Some(owner.as_str()),
        dev.as_str(),
        Some(DEVICE_IFACE),
        "ListEnrolledFingers",
        &(user,),
    )
    .ok()
    .and_then(|r| r.body().deserialize::<Vec<String>>().ok())
    .is_some_and(|fingers| !fingers.is_empty())
}

fn call_device(
    conn: &Connection,
    owner: &OwnedUniqueName,
    dev: &OwnedObjectPath,
    method: &str,
    arg: Option<&str>,
) -> bool {
    match arg {
        Some(s) => conn
            .call_method(
                Some(owner.as_str()),
                dev.as_str(),
                Some(DEVICE_IFACE),
                method,
                &(s,),
            )
            .is_ok(),
        None => conn
            .call_method(
                Some(owner.as_str()),
                dev.as_str(),
                Some(DEVICE_IFACE),
                method,
                &(),
            )
            .is_ok(),
    }
}

/// Runs pure-Rust `zbus` D-Bus `fprintd` verification for `--lock` until match, `max_tries`, or cancel.
/// Pins the unique bus owner of `net.reactivated.Fprint`, bounds method calls with a 5s timeout,
/// watches `NameOwnerChanged` for daemon loss, and verifies signal sender and object path.
pub fn run_verify_loop(
    user: String,
    max_tries: u8,
    cancel: Arc<AtomicBool>,
    tx: Sender<FprintEvent>,
) {
    if max_tries == 0 {
        return;
    }

    let Ok(conn) = ConnectionBuilder::system()
        .map(|b| b.method_timeout(Duration::from_secs(5)))
        .and_then(|b| b.build())
    else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };

    // Calling GetDefaultDevice first triggers D-Bus auto-activation if fprintd is idle.
    let Some(dev) = get_default_device(&conn) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };
    let Some(owner) = get_fprintd_owner(&conn) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };
    if !has_enrolled_fingers(&conn, &owner, &dev, &user) {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    }

    let Ok(verify_rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(owner.as_str())
        .and_then(|b| b.interface(DEVICE_IFACE))
        .and_then(|b| b.member("VerifyStatus"))
        .and_then(|b| b.path(dev.as_str()))
        .map(|b| b.build())
    else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };

    let Ok(owner_rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(DBUS_SERVICE)
        .and_then(|b| b.interface(DBUS_SERVICE))
        .and_then(|b| b.member("NameOwnerChanged"))
        .and_then(|b| b.path(DBUS_PATH))
        .and_then(|b| b.arg(0, FPRINT_SERVICE))
        .map(|b| b.build())
    else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };

    let Ok(verify_iter) = MessageIterator::for_match_rule(verify_rule, &conn, Some(16)) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };
    let Ok(owner_iter) = MessageIterator::for_match_rule(owner_rule, &conn, Some(4)) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };

    if !call_device(&conn, &owner, &dev, "Claim", Some(&user)) {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    }

    // Forward signals onto one channel so the main worker reacts to `cancel` within 50ms
    // and exits cleanly if `fprintd` crashes or loses ownership.
    let (sig_tx, sig_rx) = mpsc::channel::<BusSignal>();

    let (sig_tx_v, owner_v, dev_v) = (sig_tx.clone(), owner.clone(), dev.clone());
    let verify_reader = thread::spawn(move || {
        for msg in verify_iter.flatten() {
            if let Some((status, done)) = parse_verify_signal(&msg, &owner_v, &dev_v) {
                if sig_tx_v.send(BusSignal::Verify(status, done)).is_err() {
                    break;
                }
            }
        }
    });

    let owner_w = owner.clone();
    let owner_reader = thread::spawn(move || {
        for msg in owner_iter.flatten() {
            if let Ok((name, old_owner, new_owner)) =
                msg.body().deserialize::<(String, String, String)>()
            {
                if name == FPRINT_SERVICE
                    && old_owner == owner_w.as_str()
                    && new_owner != owner_w.as_str()
                {
                    let _ = sig_tx.send(BusSignal::OwnerLost);
                    break;
                }
            }
        }
    });

    {
        let _claim_guard = ClaimGuard {
            conn: &conn,
            owner: &owner,
            dev: &dev,
        };
        let mut remaining = max_tries;

        'outer: while remaining > 0 && !cancel.load(Ordering::Relaxed) {
            if !call_device(&conn, &owner, &dev, "VerifyStart", Some("any")) {
                let _ = tx.send(FprintEvent::Unavailable);
                break;
            }
            if remaining == max_tries {
                let _ = tx.send(FprintEvent::Ready);
            }

            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = call_device(&conn, &owner, &dev, "VerifyStop", None);
                    break 'outer;
                }

                let (status, done) = match sig_rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(BusSignal::Verify(s, d)) => (s, d),
                    Ok(BusSignal::OwnerLost) | Err(RecvTimeoutError::Disconnected) => {
                        let _ = tx.send(FprintEvent::Unavailable);
                        break 'outer;
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                };

                match status.as_str() {
                    "verify-match" if done => {
                        let _ = call_device(&conn, &owner, &dev, "VerifyStop", None);
                        let _ = tx.send(FprintEvent::Match);
                        break 'outer;
                    }
                    "verify-no-match" => {
                        remaining = remaining.saturating_sub(1);
                        let _ = call_device(&conn, &owner, &dev, "VerifyStop", None);
                        let _ = tx.send(FprintEvent::NoMatch { remaining });
                        if remaining == 0 {
                            break 'outer;
                        }
                        continue 'outer;
                    }
                    "verify-retry-scan"
                    | "verify-swipe-too-short"
                    | "verify-finger-not-centered"
                    | "verify-remove-and-retry" => {
                        let hint = match status.as_str() {
                            "verify-swipe-too-short" => "Hold slightly longer",
                            "verify-finger-not-centered" => "Center your finger",
                            "verify-remove-and-retry" => "Lift and touch again",
                            _ => "Try again",
                        };
                        let _ = tx.send(FprintEvent::Retry(hint.into()));
                        if done {
                            let _ = call_device(&conn, &owner, &dev, "VerifyStop", None);
                            continue 'outer;
                        }
                    }
                    _ => {
                        let _ = call_device(&conn, &owner, &dev, "VerifyStop", None);
                        let _ = tx.send(FprintEvent::Unavailable);
                        break 'outer;
                    }
                }
            }
        }
    }

    drop(sig_rx);
    let _ = conn.close();
    let _ = verify_reader.join();
    let _ = owner_reader.join();
}

fn parse_verify_signal(
    msg: &zbus::Message,
    expected_sender: &OwnedUniqueName,
    expected_path: &OwnedObjectPath,
) -> Option<(String, bool)> {
    let hdr = msg.header();
    if hdr.message_type() != MessageType::Signal {
        return None;
    }
    if hdr.sender().map(|s| s.as_str()) != Some(expected_sender.as_str()) {
        return None;
    }
    if hdr.path().map(|p| p.as_str()) != Some(expected_path.as_str()) {
        return None;
    }
    if hdr.interface().map(|i| i.as_str()) != Some(DEVICE_IFACE) {
        return None;
    }
    if hdr.member().map(|m| m.as_str()) != Some("VerifyStatus") {
        return None;
    }
    msg.body().deserialize::<(String, bool)>().ok()
}
