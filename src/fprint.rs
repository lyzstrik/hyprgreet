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
    Unavailable(String),
}

struct DbusGuard(*mut DBusConnection);

impl Drop for DbusGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                dbus_connection_close(self.0);
                dbus_connection_unref(self.0);
            }
        }
    }
}

unsafe fn init_error() -> DBusError {
    let mut err: DBusError = std::mem::zeroed();
    dbus_error_init(&mut err);
    err
}

unsafe fn err_to_string(err: &DBusError) -> String {
    if !err.message.is_null() {
        CStr::from_ptr(err.message).to_string_lossy().into_owned()
    } else if !err.name.is_null() {
        CStr::from_ptr(err.name).to_string_lossy().into_owned()
    } else {
        "D-Bus error".to_string()
    }
}

unsafe fn call_method(
    conn: *mut DBusConnection,
    path: &str,
    iface: &str,
    method: &str,
    str_arg: Option<&str>,
) -> Result<*mut DBusMessage, String> {
    let dest = CString::new("net.reactivated.Fprint").unwrap();
    let c_path = CString::new(path).map_err(|_| "bad path".to_string())?;
    let c_iface = CString::new(iface).map_err(|_| "bad iface".to_string())?;
    let c_method = CString::new(method).map_err(|_| "bad method".to_string())?;

    let msg = dbus_message_new_method_call(
        dest.as_ptr(),
        c_path.as_ptr(),
        c_iface.as_ptr(),
        c_method.as_ptr(),
    );
    if msg.is_null() {
        return Err("OOM creating D-Bus message".into());
    }

    if let Some(arg) = str_arg {
        let c_arg = CString::new(arg).map_err(|_| "bad arg".to_string())?;
        let mut iter: DBusMessageIter = std::mem::zeroed();
        dbus_message_iter_init_append(msg, &mut iter);
        let ptr = c_arg.as_ptr();
        dbus_message_iter_append_basic(&mut iter, DBUS_TYPE_STRING, &ptr as *const _ as *const c_void);
    }

    let mut err = init_error();
    let reply = dbus_connection_send_with_reply_and_block(conn, msg, 5000, &mut err);
    dbus_message_unref(msg);
    if dbus_error_is_set(&err) != 0 || reply.is_null() {
        let e = err_to_string(&err);
        dbus_error_free(&mut err);
        return Err(e);
    }
    dbus_error_free(&mut err);
    Ok(reply)
}

unsafe fn get_default_device(conn: *mut DBusConnection) -> Result<String, String> {
    let reply = call_method(
        conn,
        "/net/reactivated/Fprint/Manager",
        "net.reactivated.Fprint.Manager",
        "GetDefaultDevice",
        None,
    )?;
    let mut iter: DBusMessageIter = std::mem::zeroed();
    let mut out = None;
    if dbus_message_iter_init(reply, &mut iter) != 0
        && dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_OBJECT_PATH
    {
        let mut raw: *const c_char = ptr::null();
        dbus_message_iter_get_basic(&mut iter, &mut raw as *mut _ as *mut c_void);
        if !raw.is_null() {
            out = Some(CStr::from_ptr(raw).to_string_lossy().into_owned());
        }
    }
    dbus_message_unref(reply);
    out.ok_or_else(|| "No fingerprint device found".to_string())
}

unsafe fn list_enrolled_count(conn: *mut DBusConnection, dev: &str, user: &str) -> usize {
    let Ok(reply) = call_method(
        conn,
        dev,
        "net.reactivated.Fprint.Device",
        "ListEnrolledFingers",
        Some(user),
    ) else {
        return 0;
    };

    let mut count = 0;
    let mut iter: DBusMessageIter = std::mem::zeroed();
    if dbus_message_iter_init(reply, &mut iter) != 0
        && dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_ARRAY
    {
        let mut sub: DBusMessageIter = std::mem::zeroed();
        dbus_message_iter_recurse(&mut iter, &mut sub);
        while dbus_message_iter_get_arg_type(&mut sub) != DBUS_TYPE_INVALID {
            count += 1;
            dbus_message_iter_next(&mut sub);
        }
    }
    dbus_message_unref(reply);
    count
}

/// Runs asynchronous fingerprint verification for `--lock` mode until match, max retries, or cancel.
pub fn run_verify_loop(user: String, cancel: Arc<AtomicBool>, tx: Sender<FprintEvent>) {
    const MAX_TRIES: u8 = 3;

    unsafe {
        let mut err = init_error();
        let conn = dbus_bus_get_private(DBUS_BUS_SYSTEM, &mut err);
        if dbus_error_is_set(&err) != 0 || conn.is_null() {
            let msg = err_to_string(&err);
            dbus_error_free(&mut err);
            let _ = tx.send(FprintEvent::Unavailable(msg));
            return;
        }
        dbus_error_free(&mut err);
        dbus_connection_set_exit_on_disconnect(conn, 0);
        let _guard = DbusGuard(conn);

        let dev = match get_default_device(conn) {
            Ok(d) => d,
            Err(e) => {
                let _ = tx.send(FprintEvent::Unavailable(e));
                return;
            }
        };

        if list_enrolled_count(conn, &dev, &user) == 0 {
            let _ = tx.send(FprintEvent::Unavailable("No enrolled fingerprints".into()));
            return;
        }

        let rule = CString::new(format!(
            "type='signal',interface='net.reactivated.Fprint.Device',member='VerifyStatus',path='{dev}'"
        ))
        .unwrap();
        let mut match_err = init_error();
        dbus_bus_add_match(conn, rule.as_ptr(), &mut match_err);
        dbus_error_free(&mut match_err);

        if let Err(e) = call_method(
            conn,
            &dev,
            "net.reactivated.Fprint.Device",
            "Claim",
            Some(&user),
        )
        .map(|r| dbus_message_unref(r))
        {
            let _ = tx.send(FprintEvent::Unavailable(e));
            return;
        }

        let iface_c = CString::new("net.reactivated.Fprint.Device").unwrap();
        let sig_c = CString::new("VerifyStatus").unwrap();

        let mut remaining = MAX_TRIES;
        let mut matched = false;

        'outer: while remaining > 0 && !cancel.load(Ordering::Relaxed) {
            if let Err(e) = call_method(
                conn,
                &dev,
                "net.reactivated.Fprint.Device",
                "VerifyStart",
                Some("any"),
            )
            .map(|r| dbus_message_unref(r))
            {
                let _ = tx.send(FprintEvent::Unavailable(e));
                break;
            }

            if remaining == MAX_TRIES {
                let _ = tx.send(FprintEvent::Ready);
            }

            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = call_method(
                        conn,
                        &dev,
                        "net.reactivated.Fprint.Device",
                        "VerifyStop",
                        None,
                    )
                    .map(|r| dbus_message_unref(r));
                    break 'outer;
                }

                if dbus_connection_read_write(conn, 50) == 0 {
                    let _ = tx.send(FprintEvent::Unavailable("D-Bus disconnected".into()));
                    break 'outer;
                }

                while let Some(msg) = {
                    let p = dbus_connection_pop_message(conn);
                    if p.is_null() { None } else { Some(p) }
                } {
                    let is_verify = dbus_message_is_signal(msg, iface_c.as_ptr(), sig_c.as_ptr()) != 0;
                    if !is_verify {
                        dbus_message_unref(msg);
                        continue;
                    }

                    let mut iter: DBusMessageIter = std::mem::zeroed();
                    let mut status_str = String::new();
                    let mut done_bool: c_uint = 0;

                    if dbus_message_iter_init(msg, &mut iter) != 0 {
                        if dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_STRING {
                            let mut raw: *const c_char = ptr::null();
                            dbus_message_iter_get_basic(&mut iter, &mut raw as *mut _ as *mut c_void);
                            if !raw.is_null() {
                                status_str = CStr::from_ptr(raw).to_string_lossy().into_owned();
                            }
                        }
                        if dbus_message_iter_next(&mut iter) != 0
                            && dbus_message_iter_get_arg_type(&mut iter) == DBUS_TYPE_BOOLEAN
                        {
                            dbus_message_iter_get_basic(&mut iter, &mut done_bool as *mut _ as *mut c_void);
                        }
                    }
                    dbus_message_unref(msg);

                    let done = done_bool != 0;
                    match status_str.as_str() {
                        "verify-match" => {
                            matched = true;
                            let _ = call_method(
                                conn,
                                &dev,
                                "net.reactivated.Fprint.Device",
                                "VerifyStop",
                                None,
                            )
                            .map(|r| dbus_message_unref(r));
                            let _ = tx.send(FprintEvent::Match);
                            break 'outer;
                        }
                        "verify-no-match" => {
                            remaining = remaining.saturating_sub(1);
                            let _ = call_method(
                                conn,
                                &dev,
                                "net.reactivated.Fprint.Device",
                                "VerifyStop",
                                None,
                            )
                            .map(|r| dbus_message_unref(r));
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
                            let hint = match status_str.as_str() {
                                "verify-swipe-too-short" => "Hold slightly longer",
                                "verify-finger-not-centered" => "Center your finger",
                                "verify-remove-and-retry" => "Lift and touch again",
                                _ => "Try again",
                            };
                            let _ = tx.send(FprintEvent::Retry(hint.to_string()));
                            if done {
                                let _ = call_method(
                                    conn,
                                    &dev,
                                    "net.reactivated.Fprint.Device",
                                    "VerifyStop",
                                    None,
                                )
                                .map(|r| dbus_message_unref(r));
                                continue 'outer;
                            }
                        }
                        _ => {
                            let _ = call_method(
                                conn,
                                &dev,
                                "net.reactivated.Fprint.Device",
                                "VerifyStop",
                                None,
                            )
                            .map(|r| dbus_message_unref(r));
                            let _ = tx.send(FprintEvent::Unavailable(
                                "Sensor unavailable — use password".into(),
                            ));
                            break 'outer;
                        }
                    }
                }
            }
        }

        let _ = matched;
        let _ = call_method(conn, &dev, "net.reactivated.Fprint.Device", "Release", None)
            .map(|r| dbus_message_unref(r));
    }
}
