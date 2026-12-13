use std::sync::atomic::{compiler_fence, Ordering};

pub fn harden_process() {
    #[cfg(target_os = "linux")]
    // SAFETY: PR_SET_DUMPABLE takes an integer flag and no pointers.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        eprintln!(
            "hyprgreet: cannot disable dumps: {}",
            std::io::Error::last_os_error()
        );
    }
}

pub fn wipe_string(s: &mut String) {
    let ptr = s.as_mut_ptr();
    for i in 0..s.capacity() {
        // SAFETY: the entire allocation is writable, including spare capacity.
        // On completion the initialized prefix is valid UTF-8 (all NUL).
        unsafe { ptr.add(i).write_volatile(0) };
    }
    compiler_fence(Ordering::SeqCst);
    s.clear();
}

pub fn apply_greeter_landlock() {
    #[cfg(target_os = "linux")]
    if let Err(err) = confine() {
        eprintln!("hyprgreet: Landlock unavailable: {err}");
    }
}

#[cfg(target_os = "linux")]
fn confine() -> std::io::Result<()> {
    use std::fs::OpenOptions;
    use std::io::{Error, ErrorKind};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    // Linux UAPI: v1 handles bits 0..12, v2 adds REFER, v3 adds TRUNCATE.
    const VERSION: u32 = 1;
    const PATH_BENEATH: u32 = 1;
    const READ: u64 = (1 << 2) | (1 << 3);
    const EXECUTE: u64 = 1;
    #[repr(C, packed)]
    struct PathRule {
        allowed_access: u64,
        parent_fd: i32,
    }

    // SAFETY: VERSION queries the ABI with a null attribute and zero size.
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<u64>(),
            0usize,
            VERSION,
        )
    };
    if abi < 1 {
        return Ok(());
    }
    let handled = (1u64 << (12 + abi.min(3))) - 1;
    // SAFETY: ABI v1-v3 ruleset_attr contains a single u64 handled_access_fs.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &handled,
            size_of::<u64>(),
            0,
        )
    };
    if fd < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: successful creation returns a fresh descriptor.
    let rules = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let allow = |path: &Path, allowed_access| {
        let dir = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY)
            .open(path)
        {
            Ok(dir) => dir,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let rule = PathRule {
            allowed_access,
            parent_fd: dir.as_raw_fd(),
        };
        // SAFETY: both descriptors and the packed rule are live for the call.
        if unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                rules.as_raw_fd(),
                PATH_BENEATH,
                &rule,
                0,
            )
        } < 0
        {
            return Err(Error::last_os_error());
        }
        Ok(())
    };
    for path in ["/usr", "/lib", "/lib64"] {
        allow(Path::new(path), READ | EXECUTE)?;
    }
    for path in ["/etc", "/var/cache/hyprgreet", "/proc", "/sys", "/dev"] {
        allow(Path::new(path), READ)?;
    }
    let writable = handled & !EXECUTE;
    for path in ["/var/lib/hyprgreet", "/run/hyprgreet", "/tmp"] {
        allow(Path::new(path), writable)?;
    }
    for key in ["GREETD_SOCK", "XDG_RUNTIME_DIR"] {
        if let Some(value) = std::env::var_os(key) {
            if let Some(parent) = Path::new(&value)
                .parent()
                .and_then(|p| p.canonicalize().ok())
            {
                if parent != Path::new("/") && Path::new(&value).is_absolute() {
                    allow(&parent, writable)?;
                }
            }
        }
    }
    // SAFETY: the ruleset is complete and live. Both operations affect this
    // thread and descendants, so install before GTK starts worker threads.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0) < 0
        {
            return Err(Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn wipes_spare_capacity_and_multibyte_text() {
        let mut s = "ésecret".to_owned();
        s.truncate(2);
        super::wipe_string(&mut s);
        assert!(s.is_empty());
        // SAFETY: wipe_string initialized the entire allocation.
        let bytes = unsafe { std::slice::from_raw_parts(s.as_ptr(), s.capacity()) };
        assert!(bytes.iter().all(|&b| b == 0));
        super::wipe_string(&mut String::new());
    }
}
