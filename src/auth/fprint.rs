use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

const DBUS_BUS_SYSTEM: c_int = 1;
const DBUS_TYPE_STRING: c_int = b's' as c_int;
const DBUS_TYPE_BOOLEAN: c_int = b'b' as c_int;
const DBUS_TYPE_OBJECT_PATH: c_int = b'o' as c_int;
const DBUS_TYPE_ARRAY: c_int = b'a' as c_int;
const DBUS_TYPE_INVALID: c_int = 0;

#[repr(C)]
struct DBusConnection {
    _opaque: [u8; 0],
}

#[repr(C)]
struct DBusMessage {
    _opaque: [u8; 0],
}

#[repr(C)]
struct DBusError {
    name: *const c_char,
    message: *const c_char,
    dummy1: c_uint,
    padding1: *mut c_void,
}

#[repr(C)]
struct DBusMessageIter {
    dummy1: *mut c_void,
    dummy2: *mut c_void,
    dummy3: u32,
    dummy4: c_int,
    dummy5: c_int,
    dummy6: c_int,
    dummy7: c_int,
    dummy8: c_int,
    dummy9: c_int,
    dummy10: c_int,
    dummy11: c_int,
    pad1: c_int,
    pad2: *mut c_void,
    pad3: *mut c_void,
}

extern "C" {
    fn dbus_error_init(err: *mut DBusError);
    fn dbus_error_free(err: *mut DBusError);
    fn dbus_error_is_set(err: *const DBusError) -> c_int;
    fn dbus_bus_get_private(bus_type: c_int, err: *mut DBusError) -> *mut DBusConnection;
    fn dbus_connection_set_exit_on_disconnect(conn: *mut DBusConnection, exit: c_int);
    fn dbus_connection_close(conn: *mut DBusConnection);
    fn dbus_connection_unref(conn: *mut DBusConnection);
    fn dbus_connection_send_with_reply_and_block(
        conn: *mut DBusConnection,
        msg: *mut DBusMessage,
        timeout_ms: c_int,
        err: *mut DBusError,
    ) -> *mut DBusMessage;
    fn dbus_connection_read_write(conn: *mut DBusConnection, timeout_ms: c_int) -> c_int;
    fn dbus_connection_pop_message(conn: *mut DBusConnection) -> *mut DBusMessage;
    fn dbus_bus_add_match(conn: *mut DBusConnection, rule: *const c_char, err: *mut DBusError);
    fn dbus_message_new_method_call(
        bus_name: *const c_char,
        path: *const c_char,
        iface: *const c_char,
        method: *const c_char,
    ) -> *mut DBusMessage;
    fn dbus_message_unref(msg: *mut DBusMessage);
    fn dbus_message_is_signal(
        msg: *mut DBusMessage,
        iface: *const c_char,
        signal_name: *const c_char,
    ) -> c_int;
    fn dbus_message_get_sender(msg: *mut DBusMessage) -> *const c_char;
    fn dbus_message_get_path(msg: *mut DBusMessage) -> *const c_char;
    fn dbus_message_iter_init(msg: *mut DBusMessage, iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_init_append(msg: *mut DBusMessage, iter: *mut DBusMessageIter);
    fn dbus_message_iter_append_basic(
        iter: *mut DBusMessageIter,
        arg_type: c_int,
        value: *const c_void,
    ) -> c_int;
    fn dbus_message_iter_get_arg_type(iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_get_basic(iter: *mut DBusMessageIter, value: *mut c_void);
    fn dbus_message_iter_next(iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_recurse(iter: *mut DBusMessageIter, sub: *mut DBusMessageIter);
}

#[derive(Debug, Clone)]
pub enum FprintEvent {
    Ready,
    Match,
    Retry(String),
    NoMatch { remaining: u8 },
    Unavailable,
}

/// RAII guard for a private `DBusConnection` (always closed + unref'd on drop).
struct ConnGuard(*mut DBusConnection);
impl Drop for ConnGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Private connection owned exclusively by this guard.
            unsafe {
                dbus_connection_close(self.0);
                dbus_connection_unref(self.0);
            }
        }
    }
}

/// RAII guard for an owned `DBusMessage`.
struct MsgGuard(*mut DBusMessage);
impl Drop for MsgGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Message pointer owned exclusively by this guard.
            unsafe { dbus_message_unref(self.0) };
        }
    }
}

/// RAII guard for a stack `DBusError` (always freed on drop).
struct ErrGuard(DBusError);
impl ErrGuard {
    fn new() -> Self {
        // SAFETY: `DBusError` is a plain C struct initialized by `dbus_error_init`.
        unsafe {
            let mut err: DBusError = std::mem::zeroed();
            dbus_error_init(&mut err);
            Self(err)
        }
    }
    fn is_set(&self) -> bool {
        // SAFETY: `self.0` was initialized by `dbus_error_init`.
        unsafe { dbus_error_is_set(&self.0) != 0 }
    }
}
impl Drop for ErrGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` is initialized and freed at most once on Drop.
        unsafe { dbus_error_free(&mut self.0) };
    }
}

fn call_dest_method(
    conn: *mut DBusConnection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    str_arg: Option<&str>,
) -> Result<MsgGuard, ()> {
    let c_dest = CString::new(dest).map_err(|_| ())?;
    let c_path = CString::new(path).map_err(|_| ())?;
    let c_iface = CString::new(iface).map_err(|_| ())?;
    let c_method = CString::new(method).map_err(|_| ())?;

    // SAFETY: All CStrings are valid NUL-terminated pointers; `MsgGuard` ensures `msg` is freed.
    unsafe {
        let raw = dbus_message_new_method_call(
            c_dest.as_ptr(),
            c_path.as_ptr(),
            c_iface.as_ptr(),
            c_method.as_ptr(),
        );
        if raw.is_null() {
            return Err(());
        }
        let msg = MsgGuard(raw);

        if let Some(arg) = str_arg {
            let c_arg = CString::new(arg).map_err(|_| ())?;
            let mut iter: DBusMessageIter = std::mem::zeroed();
            dbus_message_iter_init_append(msg.0, &mut iter);
            let p = c_arg.as_ptr();
            if dbus_message_iter_append_basic(
                &mut iter,
                DBUS_TYPE_STRING,
                &p as *const _ as *const c_void,
            ) == 0
            {
                return Err(());
            }
        }

        let mut err = ErrGuard::new();
        let reply = dbus_connection_send_with_reply_and_block(conn, msg.0, 5000, &mut err.0);
        if err.is_set() || reply.is_null() {
            return Err(());
        }
        Ok(MsgGuard(reply))
    }
}

fn call_method(
    conn: *mut DBusConnection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    str_arg: Option<&str>,
) -> Result<MsgGuard, ()> {
    call_dest_method(conn, dest, path, iface, method, str_arg)
}

fn get_fprintd_owner(conn: *mut DBusConnection) -> Option<String> {
    let reply = call_dest_method(
        conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetNameOwner",
        Some("net.reactivated.Fprint"),
    )
    .ok()?;

    // SAFETY: `reply.0` is a valid non-null `DBusMessage` owned by `reply`.
    unsafe {
        let mut iter: DBusMessageIter = std::mem::zeroed();
        if dbus_message_iter_init(reply.0, &mut iter) != 0
            && dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_STRING
        {
            let mut raw: *const c_char = ptr::null();
            dbus_message_iter_get_basic(&mut iter, &mut raw as *mut _ as *mut c_void);
            if !raw.is_null() {
                let owner = CStr::from_ptr(raw).to_string_lossy().into_owned();
                if owner.starts_with(':') && !owner.contains(['\'', ',']) {
                    return Some(owner);
                }
            }
        }
    }
    None
}

fn get_default_device(conn: *mut DBusConnection) -> Option<String> {
    let reply = call_method(
        conn,
        "net.reactivated.Fprint",
        "/net/reactivated/Fprint/Manager",
        "net.reactivated.Fprint.Manager",
        "GetDefaultDevice",
        None,
    )
    .ok()?;

    // SAFETY: `reply.0` is a valid non-null `DBusMessage` whose string pointer stays valid
    // until `reply` is dropped at the end of this function.
    unsafe {
        let mut iter: DBusMessageIter = std::mem::zeroed();
        if dbus_message_iter_init(reply.0, &mut iter) != 0
            && dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_OBJECT_PATH
        {
            let mut raw: *const c_char = ptr::null();
            dbus_message_iter_get_basic(&mut iter, &mut raw as *mut _ as *mut c_void);
            if !raw.is_null() {
                let path = CStr::from_ptr(raw).to_string_lossy().into_owned();
                if path.starts_with('/') && !path.contains(['\'', ',']) {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn has_enrolled_fingers(conn: *mut DBusConnection, owner: &str, dev: &str, user: &str) -> bool {
    let Ok(reply) = call_method(
        conn,
        owner,
        dev,
        "net.reactivated.Fprint.Device",
        "ListEnrolledFingers",
        Some(user),
    ) else {
        return false;
    };

    // SAFETY: `reply.0` is a valid `DBusMessage` owned by `reply`.
    unsafe {
        let mut iter: DBusMessageIter = std::mem::zeroed();
        if dbus_message_iter_init(reply.0, &mut iter) != 0
            && dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_ARRAY
        {
            let mut sub: DBusMessageIter = std::mem::zeroed();
            dbus_message_iter_recurse(&mut iter, &mut sub);
            return dbus_message_iter_get_arg_type(&mut sub) != DBUS_TYPE_INVALID;
        }
    }
    false
}

/// Runs asynchronous D-Bus `fprintd` verification for `--lock` until match, `max_tries`, or cancel.
/// Pins the unique bus owner of `net.reactivated.Fprint` and verifies both signal sender and path
/// so unprivileged peers on the system bus cannot spoof `VerifyStatus` signals.
pub fn run_verify_loop(
    user: String,
    max_tries: u8,
    cancel: Arc<AtomicBool>,
    tx: Sender<FprintEvent>,
) {
    if max_tries == 0 {
        return;
    }
    const IFACE: &str = "net.reactivated.Fprint.Device";

    let conn = {
        let mut err = ErrGuard::new();
        // SAFETY: Opens a private system bus connection dedicated to this worker thread.
        let raw = unsafe { dbus_bus_get_private(DBUS_BUS_SYSTEM, &mut err.0) };
        if err.is_set() || raw.is_null() {
            let _ = tx.send(FprintEvent::Unavailable);
            return;
        }
        // SAFETY: `raw` is non-null and exclusively owned by `ConnGuard`.
        unsafe { dbus_connection_set_exit_on_disconnect(raw, 0) };
        ConnGuard(raw)
    };

    // Calling GetDefaultDevice first activates `fprintd` on demand if it is not yet running.
    let Some(dev) = get_default_device(conn.0) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };
    let Some(owner) = get_fprintd_owner(conn.0) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };
    if !has_enrolled_fingers(conn.0, &owner, &dev, &user) {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    }

    let Ok(rule) = CString::new(format!(
        "type='signal',sender='{owner}',interface='{IFACE}',member='VerifyStatus',path='{dev}'"
    )) else {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    };
    {
        let mut err = ErrGuard::new();
        // SAFETY: `conn.0` and `rule` are valid for the duration of `dbus_bus_add_match`.
        unsafe { dbus_bus_add_match(conn.0, rule.as_ptr(), &mut err.0) };
        if err.is_set() {
            let _ = tx.send(FprintEvent::Unavailable);
            return;
        }
    }

    if call_method(conn.0, &owner, &dev, IFACE, "Claim", Some(&user)).is_err() {
        let _ = tx.send(FprintEvent::Unavailable);
        return;
    }

    let iface_c = CString::new(IFACE).unwrap();
    let sig_c = CString::new("VerifyStatus").unwrap();
    let mut remaining = max_tries;

    'outer: while remaining > 0 && !cancel.load(Ordering::Relaxed) {
        if call_method(conn.0, &owner, &dev, IFACE, "VerifyStart", Some("any")).is_err() {
            let _ = tx.send(FprintEvent::Unavailable);
            break;
        }
        if remaining == max_tries {
            let _ = tx.send(FprintEvent::Ready);
        }

        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = call_method(conn.0, &owner, &dev, IFACE, "VerifyStop", None);
                break 'outer;
            }
            // SAFETY: `conn.0` is live and exclusively used by this thread.
            if unsafe { dbus_connection_read_write(conn.0, 50) } == 0 {
                let _ = tx.send(FprintEvent::Unavailable);
                break 'outer;
            }

            loop {
                // SAFETY: Pops the next queued owned `DBusMessage`, or NULL if empty.
                let raw_msg = unsafe { dbus_connection_pop_message(conn.0) };
                if raw_msg.is_null() {
                    break;
                }
                let msg = MsgGuard(raw_msg);
                let Some((status, done)) =
                    parse_verify_signal(msg.0, &iface_c, &sig_c, &owner, &dev)
                else {
                    continue;
                };

                match status.as_str() {
                    "verify-match" if done => {
                        let _ = call_method(conn.0, &owner, &dev, IFACE, "VerifyStop", None);
                        let _ = tx.send(FprintEvent::Match);
                        break 'outer;
                    }
                    "verify-no-match" => {
                        remaining = remaining.saturating_sub(1);
                        let _ = call_method(conn.0, &owner, &dev, IFACE, "VerifyStop", None);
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
                            let _ = call_method(conn.0, &owner, &dev, IFACE, "VerifyStop", None);
                            continue 'outer;
                        }
                    }
                    _ => {
                        let _ = call_method(conn.0, &owner, &dev, IFACE, "VerifyStop", None);
                        let _ = tx.send(FprintEvent::Unavailable);
                        break 'outer;
                    }
                }
            }
        }
    }

    let _ = call_method(conn.0, &owner, &dev, IFACE, "Release", None);
}

fn parse_verify_signal(
    msg: *mut DBusMessage,
    iface_c: &CStr,
    sig_c: &CStr,
    expected_sender: &str,
    expected_path: &str,
) -> Option<(String, bool)> {
    // SAFETY: `msg` is a valid non-null `DBusMessage` owned by the caller's `MsgGuard`.
    unsafe {
        if dbus_message_is_signal(msg, iface_c.as_ptr(), sig_c.as_ptr()) == 0 {
            return None;
        }
        let sender_raw = dbus_message_get_sender(msg);
        if sender_raw.is_null() || CStr::from_ptr(sender_raw).to_str().ok()? != expected_sender {
            return None;
        }
        let path_raw = dbus_message_get_path(msg);
        if path_raw.is_null() || CStr::from_ptr(path_raw).to_str().ok()? != expected_path {
            return None;
        }
        let mut iter: DBusMessageIter = std::mem::zeroed();
        if dbus_message_iter_init(msg, &mut iter) == 0
            || dbus_message_iter_get_arg_type(&mut iter) != DBUS_TYPE_STRING
        {
            return None;
        }
        let mut raw: *const c_char = ptr::null();
        dbus_message_iter_get_basic(&mut iter, &mut raw as *mut _ as *mut c_void);
        if raw.is_null() {
            return None;
        }
        let status = CStr::from_ptr(raw).to_string_lossy().into_owned();

        if dbus_message_iter_next(&mut iter) == 0
            || dbus_message_iter_get_arg_type(&mut iter) != DBUS_TYPE_BOOLEAN
        {
            return None;
        }
        let mut done: c_uint = 0;
        dbus_message_iter_get_basic(&mut iter, &mut done as *mut _ as *mut c_void);
        if dbus_message_iter_next(&mut iter) != 0 {
            return None;
        }
        Some((status, done != 0))
    }
}
