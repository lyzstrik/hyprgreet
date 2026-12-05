use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_CONV_ERR: c_int = 19;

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

unsafe extern "C" fn password_conv(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int {
    if num_msg <= 0 || resp.is_null() || appdata_ptr.is_null() {
        return PAM_CONV_ERR;
    }
    let count = num_msg as usize;
    let responses = libc::calloc(count, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
    if responses.is_null() {
        return PAM_CONV_ERR;
    }

    let password_cstr = appdata_ptr as *const c_char;
    for i in 0..count {
        let m = *msg.add(i);
        if m.is_null() {
            continue;
        }
        if (*m).msg_style == PAM_PROMPT_ECHO_OFF || (*m).msg_style == PAM_PROMPT_ECHO_ON {
            let dup = libc::strdup(password_cstr);
            if dup.is_null() {
                libc::free(responses as *mut c_void);
                return PAM_CONV_ERR;
            }
            (*responses.add(i)).resp = dup;
        }
    }

    *resp = responses;
    PAM_SUCCESS
}

/// Verifies a user's Unix password via PAM (`hyprgreet-lock` if present, else `system-auth`).
pub fn verify_password(username: &str, password: &str) -> Result<(), String> {
    let service = if std::path::Path::new("/etc/pam.d/hyprgreet-lock").exists() {
        "hyprgreet-lock"
    } else {
        "system-auth"
    };

    let c_service = CString::new(service).map_err(|_| "invalid PAM service".to_string())?;
    let c_user = CString::new(username).map_err(|_| "invalid username".to_string())?;
    let c_pass = CString::new(password).map_err(|_| "invalid password".to_string())?;

    let conv = PamConv {
        conv: password_conv,
        appdata_ptr: c_pass.as_ptr() as *mut c_void,
    };

    let mut pamh: *mut PamHandle = ptr::null_mut();
    unsafe {
        let rc = pam_start(c_service.as_ptr(), c_user.as_ptr(), &conv, &mut pamh);
        if rc != PAM_SUCCESS {
            return Err(pam_err_string(pamh, rc));
        }

        let auth_rc = pam_authenticate(pamh, 0);
        if auth_rc != PAM_SUCCESS {
            let msg = pam_err_string(pamh, auth_rc);
            pam_end(pamh, auth_rc);
            return Err(msg);
        }

        let acct_rc = pam_acct_mgmt(pamh, 0);
        pam_end(pamh, acct_rc);
        if acct_rc != PAM_SUCCESS {
            return Err(pam_err_string(ptr::null_mut(), acct_rc));
        }
    }

    Ok(())
}

unsafe fn pam_err_string(pamh: *mut PamHandle, rc: c_int) -> String {
    let p = pam_strerror(pamh, rc);
    if p.is_null() {
        format!("PAM error ({rc})")
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
