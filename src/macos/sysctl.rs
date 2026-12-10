use std::ffi::CString;

fn raw(name: &str) -> Option<Vec<u8>> {
    let c = CString::new(name).ok()?;
    let mut len = 0usize;
    unsafe {
        if libc::sysctlbyname(
            c.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        let mut buf = vec![0u8; len];
        if libc::sysctlbyname(
            c.as_ptr(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        buf.truncate(len);
        Some(buf)
    }
}

pub fn string(name: &str) -> Option<String> {
    let b = raw(name)?;
    let s = String::from_utf8_lossy(&b)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!s.is_empty()).then_some(s)
}

pub fn int(name: &str) -> Option<i64> {
    let b = raw(name)?;
    match b.len() {
        4 => Some(i32::from_ne_bytes(b[..4].try_into().ok()?) as i64),
        8 => Some(i64::from_ne_bytes(b[..8].try_into().ok()?)),
        _ => None,
    }
}

pub fn timeval(name: &str) -> Option<i64> {
    let b = raw(name)?;
    (b.len() >= 8).then(|| i64::from_ne_bytes(b[..8].try_into().unwrap()))
}

pub struct Swap {
    pub total: u64,
    pub used: u64,
    pub encrypted: bool,
}

pub fn swap() -> Option<Swap> {
    let b = raw("vm.swapusage")?;
    if b.len() < 32 {
        return None;
    }
    let u = |o: usize| u64::from_ne_bytes(b[o..o + 8].try_into().unwrap());
    Some(Swap {
        total: u(0),
        used: u(16),
        encrypted: b[28] != 0,
    })
}
