use crate::Exit;
use std::io::Read;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use zeroize::{Zeroize, Zeroizing};

const MAX_PASSWORD: usize = 1024;

/// Reads a password to a line break or end of file.
pub fn read_password_fd(fd: i32) -> Result<Zeroizing<String>, Exit> {
    // SAFETY: fcntl with F_GETFD only checks that the descriptor is open.
    if fd < 0 || unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
        return Err(Exit::Usage);
    }
    // SAFETY: the descriptor is open. ManuallyDrop leaves its owner in
    // charge of closing it.
    let mut file =
        ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) });
    let mut buffer = Zeroizing::new(Vec::with_capacity(MAX_PASSWORD + 1));
    let mut byte = [0u8; 1];
    while buffer.len() <= MAX_PASSWORD {
        match file.read(&mut byte) {
            Ok(0) => break,
            Ok(_) if byte[0] == b'\n' => break,
            Ok(_) => buffer.push(byte[0]),
            Err(_) => return Err(Exit::Usage),
        }
    }
    byte.zeroize();
    if buffer.is_empty() || buffer.len() > MAX_PASSWORD {
        return Err(Exit::Usage);
    }
    let text = std::str::from_utf8(&buffer).map_err(|_| Exit::Usage)?;
    Ok(Zeroizing::new(text.to_owned()))
}
