use alloc::{format, string::String};

#[derive(Debug)]
pub struct Error {
    msg: String,
    errno: Option<i32>,
}

impl Error {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into(),
            errno: None,
        }
    }

    pub fn from_errno(errno: i32) -> Self {
        Self {
            msg: errno_message(errno),
            errno: Some(errno),
        }
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into(),
            errno: Some(2),
        }
    }

    pub fn is_not_found(&self) -> bool {
        self.errno == Some(2)
    }

    pub fn errno(&self) -> Option<i32> {
        self.errno
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.msg)
    }
}

impl From<String> for Error {
    fn from(msg: String) -> Self {
        Self::new(msg)
    }
}

impl From<&str> for Error {
    fn from(msg: &str) -> Self {
        Self::new(msg)
    }
}

pub type Result<T> = core::result::Result<T, Error>;

fn errno_message(errno: i32) -> String {
    let text = match errno {
        1 => "Operation not permitted",
        2 => "No such file or directory",
        4 => "Interrupted system call",
        5 => "Input/output error",
        9 => "Bad file descriptor",
        11 => "Resource temporarily unavailable",
        12 => "Cannot allocate memory",
        13 => "Permission denied",
        14 => "Bad address",
        20 => "Not a directory",
        21 => "Is a directory",
        22 => "Invalid argument",
        24 => "Too many open files",
        28 => "No space left on device",
        32 => "Broken pipe",
        36 => "File name too long",
        40 => "Too many levels of symbolic links",
        _ => return format!("os error {errno}"),
    };
    format!("{text} (os error {errno})")
}
