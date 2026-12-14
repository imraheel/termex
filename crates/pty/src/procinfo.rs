//! Look up a process's working directory and name by pid.

#[cfg(target_os = "macos")]
mod imp {
    use std::mem;

    pub fn cwd(pid: u32) -> Option<String> {
        let pid = libc::c_int::try_from(pid).ok()?;
        // SAFETY: proc_vnodepathinfo is plain old data; all-zero is a valid value.
        let mut info: libc::proc_vnodepathinfo = unsafe { mem::zeroed() };
        let size = mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
        // SAFETY: the buffer pointer and size describe `info` exactly.
        let n = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                (&mut info as *mut libc::proc_vnodepathinfo).cast(),
                size,
            )
        };
        if n != size {
            return None;
        }
        // vip_path is a MAXPATHLEN (1024) byte buffer, declared as [[c_char; 32]; 32] by libc.
        let raw = &info.pvi_cdir.vip_path;
        // SAFETY: reinterpreting a fixed-size c_char array as bytes of the same length.
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), mem::size_of_val(raw)) };
        let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let path = std::str::from_utf8(&bytes[..len]).ok()?;
        (!path.is_empty()).then(|| path.to_owned())
    }

    pub fn name(pid: u32) -> Option<String> {
        let pid = libc::c_int::try_from(pid).ok()?;
        let mut buf = [0u8; 256];
        // SAFETY: proc_name writes at most `buf.len()` bytes into `buf`.
        let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if n <= 0 {
            return None;
        }
        let len = (n as usize).min(buf.len());
        Some(String::from_utf8_lossy(&buf[..len]).into_owned())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn cwd(pid: u32) -> Option<String> {
        std::fs::read_link(format!("/proc/{pid}/cwd"))
            .ok()?
            .to_str()
            .map(str::to_owned)
    }

    pub fn name(pid: u32) -> Option<String> {
        let s = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        Some(s.trim_end().to_owned())
    }
}

// Windows support comes later.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod imp {
    pub fn cwd(_pid: u32) -> Option<String> {
        None
    }

    pub fn name(_pid: u32) -> Option<String> {
        None
    }
}

pub use imp::{cwd, name};

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn reads_own_process() {
        let pid = std::process::id();
        let expected = std::env::current_dir().unwrap();
        let got = cwd(pid).expect("cwd of own process");
        assert_eq!(
            std::fs::canonicalize(got).unwrap(),
            std::fs::canonicalize(expected).unwrap()
        );
        assert!(name(pid).is_some_and(|n| !n.is_empty()));
    }

    #[test]
    fn missing_process() {
        assert_eq!(cwd(u32::MAX), None);
    }
}
