use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_CONV_ERR: c_int = 19;
const PAM_MAX_NUM_MSG: c_int = 32;
const PAM_DISALLOW_NULL_AUTHTOK: c_int = 0x0001;

#[repr(C)]
struct PamHandle {
    _opaque: [u8; 0],
}

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type PamConvFn = unsafe extern "C" fn(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int;

#[repr(C)]
struct PamConv {
    conv: PamConvFn,
    appdata_ptr: *mut c_void,
}

extern "C" {
    fn pam_start(
        service_name: *const c_char,
        user: *const c_char,
        pam_conversation: *const PamConv,
        pamh: *mut *mut PamHandle,
    ) -> c_int;
    fn pam_authenticate(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_acct_mgmt(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_end(pamh: *mut PamHandle, pam_status: c_int) -> c_int;
    fn pam_strerror(pamh: *mut PamHandle, errnum: c_int) -> *const c_char;
}

/// PAM conversation callback owned by `verify_password`.
///
/// # Safety
/// Invoked strictly by `libpam` during `pam_authenticate` while `appdata_ptr` points to
/// a valid NUL-terminated password buffer on the caller's stack.
unsafe extern "C" fn password_conv(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int {
    if num_msg <= 0
        || num_msg > PAM_MAX_NUM_MSG
        || msg.is_null()
        || resp.is_null()
        || appdata_ptr.is_null()
    {
        return PAM_CONV_ERR;
    }
    let count = num_msg as usize;
    let responses = libc::calloc(count, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
    if responses.is_null() {
        return PAM_CONV_ERR;
    }

    let free_partial = |allocated: usize| {
        for j in 0..allocated {
            let prev = (*responses.add(j)).resp;
            if !prev.is_null() {
                libc::free(prev as *mut c_void);
            }
        }
        libc::free(responses as *mut c_void);
    };

    let password_cstr = appdata_ptr as *const c_char;
    for i in 0..count {
        let m = *msg.add(i);
        if m.is_null() {
            free_partial(i);
            return PAM_CONV_ERR;
        }
        match (*m).msg_style {
            PAM_PROMPT_ECHO_OFF => {
                // Only supply the secret to echo-off password prompts (never echo-on).
                let dup = libc::strdup(password_cstr);
                if dup.is_null() {
                    free_partial(i);
                    return PAM_CONV_ERR;
                }
                (*responses.add(i)).resp = dup;
            }
            PAM_TEXT_INFO | PAM_ERROR_MSG => {}
            _ => {
                free_partial(i);
                return PAM_CONV_ERR;
            }
        }
    }

    *resp = responses;
    PAM_SUCCESS
}

/// Verifies a user's Unix password via PAM (`hyprgreet-lock`, falling back to `system-auth`).
/// Enforces `PAM_DISALLOW_NULL_AUTHTOK` and zeroizes owned secret memory before returning.
pub fn verify_password(username: &str, mut password: String) -> Result<(), String> {
    let service = if std::path::Path::new("/etc/pam.d/hyprgreet-lock").exists() {
        "hyprgreet-lock"
    } else {
        "system-auth"
    };

    let c_service = CString::new(service).map_err(|_| "invalid PAM service".to_string())?;
    let c_user = CString::new(username).map_err(|_| "invalid username".to_string())?;
    let mut pass_bytes = password.as_bytes().to_vec();
    zeroize_string(&mut password);
    if pass_bytes.is_empty() || pass_bytes.contains(&0) {
        zeroize_bytes(&mut pass_bytes);
        return Err("invalid password".into());
    }
    pass_bytes.push(0);

    let conv = PamConv {
        conv: password_conv,
        appdata_ptr: pass_bytes.as_ptr() as *mut c_void,
    };

    let mut pamh: *mut PamHandle = ptr::null_mut();
    let result = {
        // SAFETY: `c_service`, `c_user`, `conv`, and `pass_bytes` remain alive on the stack
        // for the entire `pam_start` -> `pam_authenticate` -> `pam_acct_mgmt` -> `pam_end` lifecycle.
        unsafe {
            let rc = pam_start(c_service.as_ptr(), c_user.as_ptr(), &conv, &mut pamh);
            if rc != PAM_SUCCESS {
                Err(pam_err_string(pamh, rc))
            } else {
                let auth_rc = pam_authenticate(pamh, PAM_DISALLOW_NULL_AUTHTOK);
                if auth_rc != PAM_SUCCESS {
                    let msg = pam_err_string(pamh, auth_rc);
                    pam_end(pamh, auth_rc);
                    Err(msg)
                } else {
                    let acct_rc = pam_acct_mgmt(pamh, PAM_DISALLOW_NULL_AUTHTOK);
                    let msg = if acct_rc == PAM_SUCCESS {
                        Ok(())
                    } else {
                        Err(pam_err_string(pamh, acct_rc))
                    };
                    pam_end(pamh, acct_rc);
                    msg
                }
            }
        }
    };

    zeroize_bytes(&mut pass_bytes);
    result
}

pub fn zeroize_string(s: &mut String) {
    // SAFETY: Replacing all UTF-8 bytes with ASCII NUL (0x00) preserves valid UTF-8.
    let bytes = unsafe { s.as_bytes_mut() };
    zeroize_bytes(bytes);
    s.clear();
}

pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid mutable reference to an initialized byte inside `buf`.
        unsafe { ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

unsafe fn pam_err_string(pamh: *mut PamHandle, rc: c_int) -> String {
    let p = pam_strerror(pamh, rc);
    if p.is_null() {
        format!("PAM error ({rc})")
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
