//! Raw Linux syscalls; the only OS layer in the no-std build.

use alloc::{
    ffi::CString,
    format,
    string::{String, ToString},
    vec::Vec,
};
#[cfg(any(aovr_nostd, test))]
use core::alloc::Layout;
#[cfg(any(aovr_nostd, test))]
use core::cell::UnsafeCell;
use core::{
    ffi::{c_char, c_ulong, c_void},
    ops::{Add, Sub},
    time::Duration,
};

use crate::error::{Error, Result};

#[cfg(not(all(
    any(target_os = "linux", target_os = "android"),
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
compile_error!("aovr's raw-syscall layer supports Linux/Android on aarch64/x86_64 only");

#[cfg(target_arch = "aarch64")]
const NR_READ: i64 = 63;
#[cfg(target_arch = "aarch64")]
const NR_WRITE: i64 = 64;
#[cfg(target_arch = "aarch64")]
const NR_OPENAT: i64 = 56;
#[cfg(target_arch = "aarch64")]
const NR_CLOSE: i64 = 57;
#[cfg(target_arch = "aarch64")]
const NR_PIPE2: i64 = 59;
#[cfg(target_arch = "aarch64")]
const NR_IOCTL: i64 = 29;
#[cfg(target_arch = "aarch64")]
const NR_PPOLL: i64 = 73;
#[cfg(target_arch = "aarch64")]
const NR_CLOCK_GETTIME: i64 = 113;
#[cfg(any(aovr_nostd, test))]
#[cfg(target_arch = "aarch64")]
const NR_MMAP: i64 = 222;
#[cfg(any(aovr_nostd, test))]
#[cfg(target_arch = "aarch64")]
const NR_MUNMAP: i64 = 215;
#[cfg(target_arch = "aarch64")]
const NR_CLONE: i64 = 220;
#[cfg(target_arch = "aarch64")]
const NR_EXECVE: i64 = 221;
#[cfg(target_arch = "aarch64")]
const NR_WAIT4: i64 = 260;
#[cfg(target_arch = "aarch64")]
const NR_DUP3: i64 = 24;
#[cfg(target_arch = "aarch64")]
const NR_EXIT_GROUP: i64 = 94;

#[cfg(target_arch = "x86_64")]
const NR_READ: i64 = 0;
#[cfg(target_arch = "x86_64")]
const NR_WRITE: i64 = 1;
#[cfg(target_arch = "x86_64")]
const NR_OPENAT: i64 = 257;
#[cfg(target_arch = "x86_64")]
const NR_CLOSE: i64 = 3;
#[cfg(target_arch = "x86_64")]
const NR_PIPE2: i64 = 293;
#[cfg(target_arch = "x86_64")]
const NR_IOCTL: i64 = 16;
#[cfg(target_arch = "x86_64")]
const NR_PPOLL: i64 = 271;
#[cfg(target_arch = "x86_64")]
const NR_CLOCK_GETTIME: i64 = 228;
#[cfg(any(aovr_nostd, test))]
#[cfg(target_arch = "x86_64")]
const NR_MMAP: i64 = 9;
#[cfg(any(aovr_nostd, test))]
#[cfg(target_arch = "x86_64")]
const NR_MUNMAP: i64 = 11;
#[cfg(target_arch = "x86_64")]
const NR_CLONE: i64 = 56;
#[cfg(target_arch = "x86_64")]
const NR_EXECVE: i64 = 59;
#[cfg(target_arch = "x86_64")]
const NR_WAIT4: i64 = 61;
#[cfg(target_arch = "x86_64")]
const NR_DUP3: i64 = 292;
#[cfg(target_arch = "x86_64")]
const NR_EXIT_GROUP: i64 = 231;

const EINTR: i32 = 4;
const AT_FDCWD: i64 = -100;
const O_RDONLY: i64 = 0;
const O_CLOEXEC: i64 = 0o2000000;
const TCGETS: c_ulong = 0x5401;
const TCSETS: c_ulong = 0x5402;
const TIOCGWINSZ: c_ulong = 0x5413;
const CLOCK_MONOTONIC: i64 = 1;

pub const POLLIN: i16 = 0x001;
const POLLHUP: i16 = 0x010;
const POLLERR: i16 = 0x008;

#[cfg(target_arch = "aarch64")]
unsafe fn syscall6(nr: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64, a6: i64) -> i64 {
    let out: i64;
    unsafe {
        core::arch::asm!(
            "svc 0",
            inlateout("x0") a1 => out,
            in("x1") a2,
            in("x2") a3,
            in("x3") a4,
            in("x4") a5,
            in("x5") a6,
            in("x8") nr,
            options(nostack),
        );
    }
    out
}

#[cfg(target_arch = "x86_64")]
unsafe fn syscall6(nr: i64, a1: i64, a2: i64, a3: i64, a4: i64, a5: i64, a6: i64) -> i64 {
    let out: i64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") nr => out,
            in("rdi") a1,
            in("rsi") a2,
            in("rdx") a3,
            in("r10") a4,
            in("r8") a5,
            in("r9") a6,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    out
}

fn ok(value: i64) -> Result<i64> {
    if (-4095..=-1).contains(&value) {
        Err(Error::from_errno((-value) as i32))
    } else {
        Ok(value)
    }
}

fn is_eintr(error: &Error) -> bool {
    error.errno() == Some(EINTR)
}

pub fn exit_group(code: i32) -> ! {
    unsafe {
        syscall6(NR_EXIT_GROUP, code as i64, 0, 0, 0, 0, 0);
    }
    loop {
        core::hint::spin_loop();
    }
}

pub fn write_all(fd: i32, mut data: &[u8]) -> Result<()> {
    while !data.is_empty() {
        let ret = unsafe {
            syscall6(
                NR_WRITE,
                fd as i64,
                data.as_ptr() as i64,
                data.len() as i64,
                0,
                0,
                0,
            )
        };
        match ok(ret) {
            Ok(0) => return Err(Error::new("write returned 0")),
            Ok(n) => data = &data[(n as usize).min(data.len())..],
            Err(e) if is_eintr(&e) => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub fn read_once(fd: i32, buf: &mut [u8]) -> Result<usize> {
    loop {
        let ret = unsafe {
            syscall6(
                NR_READ,
                fd as i64,
                buf.as_mut_ptr() as i64,
                buf.len() as i64,
                0,
                0,
                0,
            )
        };
        match ok(ret) {
            Ok(n) => return Ok(n as usize),
            Err(e) if is_eintr(&e) => continue,
            Err(e) => return Err(e),
        }
    }
}

fn close_fd(fd: i32) {
    unsafe {
        syscall6(NR_CLOSE, fd as i64, 0, 0, 0, 0, 0);
    }
}

#[cfg(any(feature = "virtual", test))]
pub fn read_file(path: &str) -> Result<Vec<u8>> {
    let c_path = CString::new(path).map_err(|_| Error::new("path contains a NUL byte"))?;
    let ret = unsafe {
        syscall6(
            NR_OPENAT,
            AT_FDCWD,
            c_path.as_ptr() as i64,
            O_RDONLY | O_CLOEXEC,
            0,
            0,
            0,
        )
    };
    let fd = ok(ret)? as i32;
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match read_once(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) => {
                close_fd(fd);
                return Err(e);
            }
        }
    }
    close_fd(fd);
    Ok(out)
}

#[repr(C)]
pub struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

impl Timespec {
    fn from_duration(duration: Duration) -> Self {
        Self {
            sec: duration.as_secs() as i64,
            nsec: duration.subsec_nanos() as i64,
        }
    }
}

pub fn ppoll(fds: &mut [PollFd], timeout: Option<Duration>) -> Result<i32> {
    let ts = timeout.map(Timespec::from_duration);
    let ts_ptr = ts
        .as_ref()
        .map_or(core::ptr::null::<Timespec>(), |t| t as *const Timespec);
    let ret = unsafe {
        syscall6(
            NR_PPOLL,
            fds.as_mut_ptr() as i64,
            fds.len() as i64,
            ts_ptr as i64,
            0,
            0,
            0,
        )
    };
    Ok(ok(ret)? as i32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Monotonic(u64);

impl Monotonic {
    pub fn now() -> Self {
        let mut ts = Timespec { sec: 0, nsec: 0 };
        loop {
            let ret = unsafe {
                syscall6(
                    NR_CLOCK_GETTIME,
                    CLOCK_MONOTONIC,
                    &mut ts as *mut Timespec as i64,
                    0,
                    0,
                    0,
                    0,
                )
            };
            if ok(ret).is_err() {
                continue;
            }
            break;
        }
        let nanos = (ts.sec.max(0) as u64).saturating_mul(1_000_000_000) + ts.nsec as u64;
        Self(nanos)
    }

    pub fn saturating_duration_since(self, earlier: Self) -> Duration {
        Duration::from_nanos(self.0.saturating_sub(earlier.0))
    }
}

fn duration_nanos(duration: Duration) -> u64 {
    let nanos = duration.as_nanos();
    if nanos > u64::MAX as u128 {
        u64::MAX
    } else {
        nanos as u64
    }
}

impl Add<Duration> for Monotonic {
    type Output = Self;

    fn add(self, rhs: Duration) -> Self {
        Self(self.0.saturating_add(duration_nanos(rhs)))
    }
}

impl Sub<Duration> for Monotonic {
    type Output = Self;

    fn sub(self, rhs: Duration) -> Self {
        Self(self.0.saturating_sub(duration_nanos(rhs)))
    }
}

#[cfg(aovr_nostd)]
static mut ENVIRON: *const *const c_char = core::ptr::null();

/// Capture `envp` from the initial process stack (called by `_start`).
#[cfg(aovr_nostd)]
pub fn init_environ(sp: *const usize) {
    unsafe {
        let argc = *sp;
        ENVIRON = sp.add(1 + argc + 1) as *const *const c_char;
    }
}

pub fn getenv(name: &str) -> Option<String> {
    #[cfg(aovr_nostd)]
    {
        let prefix = format!("{name}=");
        let mut slot = unsafe { ENVIRON };
        while !slot.is_null() {
            let entry = unsafe { *slot };
            if entry.is_null() {
                break;
            }
            let mut len = 0usize;
            while unsafe { *entry.add(len) } != 0 {
                len += 1;
            }
            let bytes = unsafe { core::slice::from_raw_parts(entry as *const u8, len) };
            if bytes.starts_with(prefix.as_bytes()) {
                return Some(String::from_utf8_lossy(&bytes[prefix.len()..]).into_owned());
            }
            slot = unsafe { slot.add(1) };
        }
        None
    }
    #[cfg(not(aovr_nostd))]
    {
        std::env::var(name).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitStatus {
    raw: i32,
}

impl ExitStatus {
    pub fn from_raw(raw: i32) -> Self {
        Self { raw }
    }

    pub fn code(&self) -> Option<i32> {
        if self.raw & 0x7f == 0 {
            Some((self.raw >> 8) & 0xff)
        } else {
            None
        }
    }

    pub fn success(&self) -> bool {
        self.code() == Some(0)
    }
}

#[derive(Debug)]
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn file_exists(path: &str) -> bool {
    let Ok(c_path) = CString::new(path) else {
        return false;
    };
    let ret = unsafe {
        syscall6(
            NR_OPENAT,
            AT_FDCWD,
            c_path.as_ptr() as i64,
            O_RDONLY | O_CLOEXEC,
            0,
            0,
            0,
        )
    };
    match ok(ret) {
        Ok(fd) => {
            close_fd(fd as i32);
            true
        }
        Err(_) => false,
    }
}

fn resolve_program(program: &str) -> Option<String> {
    if program.contains('/') {
        return Some(program.to_string());
    }
    let path = getenv("PATH").unwrap_or_else(|| "/usr/bin:/bin".to_string());
    for dir in path.split(':') {
        let dir = if dir.is_empty() { "." } else { dir };
        let candidate = format!("{dir}/{program}");
        if file_exists(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn dup3(oldfd: i32, newfd: i32) {
    unsafe {
        syscall6(NR_DUP3, oldfd as i64, newfd as i64, 0, 0, 0, 0);
    }
}

/// Run `program` capturing stdout/stderr. A missing program is NotFound;
/// anything else surfaces via exit status/output.
pub fn run_command(program: &str, args: &[&str]) -> Result<Output> {
    let resolved = resolve_program(program).ok_or_else(|| {
        Error::not_found(format!("{program}: No such file or directory (os error 2)"))
    })?;

    let c_argv: Vec<CString> = core::iter::once(resolved.clone())
        .chain(args.iter().map(|a| (*a).to_string()))
        .map(|s| CString::new(s).map_err(|_| Error::new("argument contains a NUL byte")))
        .collect::<Result<Vec<CString>>>()?;
    let mut argv_ptrs: Vec<*const c_char> = c_argv.iter().map(|s| s.as_ptr()).collect();
    argv_ptrs.push(core::ptr::null());

    // Prepared before fork: the child must not allocate.
    #[cfg(aovr_nostd)]
    let (env_owned, env_ptrs): (Vec<CString>, Vec<*const c_char>) = {
        let mut ptrs = Vec::new();
        let mut slot = unsafe { ENVIRON };
        while !slot.is_null() && !unsafe { *slot }.is_null() {
            ptrs.push(unsafe { *slot });
            slot = unsafe { slot.add(1) };
        }
        ptrs.push(core::ptr::null());
        (Vec::new(), ptrs)
    };
    #[cfg(not(aovr_nostd))]
    let (env_owned, env_ptrs): (Vec<CString>, Vec<*const c_char>) = {
        let owned: Vec<CString> = std::env::vars_os()
            .filter_map(|(k, v)| {
                CString::new(format!("{}={}", k.to_string_lossy(), v.to_string_lossy())).ok()
            })
            .collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(core::ptr::null());
        (owned, ptrs)
    };
    let _ = &env_owned; // kept alive until after fork/exec

    // Two pipes (pipe2 makes one pipe per call): stdout and stderr.
    let mut pipe_fds = [0i32; 4];
    for offset in [0usize, 2] {
        let ret = unsafe {
            syscall6(
                NR_PIPE2,
                pipe_fds.as_mut_ptr().add(offset) as i64,
                O_CLOEXEC,
                0,
                0,
                0,
                0,
            )
        };
        ok(ret)?;
    }
    let (out_r, out_w, err_r, err_w) = (pipe_fds[0], pipe_fds[1], pipe_fds[2], pipe_fds[3]);

    // Fork semantics: SIGCHLD only, child continues here with result 0.
    let pid = unsafe { syscall6(NR_CLONE, 17, 0, 0, 0, 0, 0) };
    let pid = match ok(pid) {
        Ok(pid) => pid as i32,
        Err(e) => {
            close_fd(out_r);
            close_fd(out_w);
            close_fd(err_r);
            close_fd(err_w);
            return Err(e);
        }
    };

    if pid == 0 {
        // Child after clone: syscalls only, no allocation.
        dup3(out_w, 1);
        dup3(err_w, 2);
        close_fd(out_r);
        close_fd(out_w);
        close_fd(err_r);
        close_fd(err_w);
        unsafe {
            syscall6(
                NR_EXECVE,
                c_argv[0].as_ptr() as i64,
                argv_ptrs.as_ptr() as i64,
                env_ptrs.as_ptr() as i64,
                0,
                0,
                0,
            );
        }
        exit_group(127);
    }

    close_fd(out_w);
    close_fd(err_w);

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut fds = [
        PollFd {
            fd: out_r,
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: err_r,
            events: POLLIN,
            revents: 0,
        },
    ];
    let mut open = [true, true];
    let mut scratch = [0u8; 8192];
    while open[0] || open[1] {
        match ppoll(&mut fds, None) {
            Ok(_) => {}
            Err(e) if is_eintr(&e) => continue,
            Err(e) => {
                close_fd(out_r);
                close_fd(err_r);
                return Err(e);
            }
        }
        for i in 0..2 {
            if !open[i] || fds[i].revents & (POLLIN | POLLHUP | POLLERR) == 0 {
                continue;
            }
            fds[i].revents = 0;
            match read_once(fds[i].fd, &mut scratch) {
                Ok(0) => {
                    open[i] = false;
                    close_fd(fds[i].fd);
                    fds[i].fd = -1; // ppoll ignores negative fds
                }
                Ok(n) => {
                    if i == 0 {
                        stdout.extend_from_slice(&scratch[..n]);
                    } else {
                        stderr.extend_from_slice(&scratch[..n]);
                    }
                }
                Err(e) if is_eintr(&e) => {}
                Err(_) => {
                    open[i] = false;
                    close_fd(fds[i].fd);
                    fds[i].fd = -1;
                }
            }
        }
    }

    let mut status_word: i32 = 0;
    loop {
        let ret = unsafe {
            syscall6(
                NR_WAIT4,
                pid as i64,
                &mut status_word as *mut i32 as i64,
                0,
                0,
                0,
                0,
            )
        };
        match ok(ret) {
            Ok(_) => break,
            Err(e) if is_eintr(&e) => continue,
            Err(e) => return Err(e),
        }
    }

    Ok(Output {
        status: ExitStatus::from_raw(status_word),
        stdout,
        stderr,
    })
}

/// Kernel `struct termios` for the asm-generic architectures
/// (aarch64 and x86-64 Linux share this 36-byte layout). Only the flag
/// words and `cc` are touched; baud rates are inherited unchanged.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Termios {
    pub iflag: u32,
    pub oflag: u32,
    pub cflag: u32,
    pub lflag: u32,
    pub line: u8,
    pub cc: [u8; 19],
}

impl Termios {
    fn zeroed() -> Self {
        Self {
            iflag: 0,
            oflag: 0,
            cflag: 0,
            lflag: 0,
            line: 0,
            cc: [0; 19],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Winsize {
    pub row: u16,
    pub col: u16,
    pub xpixel: u16,
    pub ypixel: u16,
}

fn ioctl(fd: i32, request: c_ulong, arg: *mut c_void) -> Result<()> {
    let ret = unsafe { syscall6(NR_IOCTL, fd as i64, request as i64, arg as i64, 0, 0, 0) };
    ok(ret)?;
    Ok(())
}

pub fn tc_getattr(fd: i32) -> Result<Termios> {
    let mut termios = Termios::zeroed();
    ioctl(fd, TCGETS, &mut termios as *mut Termios as *mut c_void)?;
    Ok(termios)
}

pub fn tc_setattr(fd: i32, termios: &Termios) -> Result<()> {
    ioctl(fd, TCSETS, termios as *const Termios as *mut c_void)
}

pub fn winsize(fd: i32) -> Result<Winsize> {
    let mut ws = Winsize::default();
    ioctl(fd, TIOCGWINSZ, &mut ws as *mut Winsize as *mut c_void)?;
    Ok(ws)
}

/// (columns, rows), falling back to 80x24 off-terminal.
pub fn terminal_size() -> (u16, u16) {
    for fd in [0, 1, 2] {
        if let Ok(ws) = winsize(fd)
            && ws.col > 0
            && ws.row > 0
        {
            return (ws.col, ws.row);
        }
    }
    (80, 24)
}

static mut SAVED_TERMIOS: Option<Termios> = None;

pub fn save_termios(termios: Termios) {
    unsafe {
        SAVED_TERMIOS = Some(termios);
    }
}

/// Restore saved termios and leave the alternate screen (panic-safe).
pub fn restore_terminal_best_effort() {
    unsafe {
        if let Some(termios) = SAVED_TERMIOS {
            let _ = tc_setattr(0, &termios);
        }
    }
    let _ = write_all(
        1,
        b"\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1049l\x1b[?25h",
    );
}

//
#[cfg(any(aovr_nostd, test))]
const CLASS_SIZES: [usize; 27] = [
    16, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536, 2048, 3072, 4096, 6144, 8192,
    12288, 16384, 24576, 32768, 49152, 65536, 98304, 131072, 262144,
];
#[cfg(any(aovr_nostd, test))]
const MAX_CLASS: usize = 262144;
#[cfg(any(aovr_nostd, test))]
const PAGE: usize = 4096;

#[cfg(any(aovr_nostd, test))]
struct AllocState {
    free: [*mut u8; CLASS_SIZES.len()],
}

#[cfg(any(aovr_nostd, test))]
pub struct MmapAllocator {
    state: UnsafeCell<AllocState>,
}

// SAFETY: the app is single-threaded; the allocator is only ever
// driven from the one thread the process starts with.
#[cfg(any(aovr_nostd, test))]
unsafe impl Sync for MmapAllocator {}

#[cfg(any(aovr_nostd, test))]
impl MmapAllocator {
    pub const fn new() -> Self {
        Self {
            state: UnsafeCell::new(AllocState {
                free: [core::ptr::null_mut(); CLASS_SIZES.len()],
            }),
        }
    }

    fn class_index(size: usize) -> Option<usize> {
        CLASS_SIZES.iter().position(|&class| size <= class)
    }

    fn is_dedicated(layout: Layout) -> bool {
        layout.align() > 16 || layout.size() > MAX_CLASS
    }

    fn mmap_anon(len: usize) -> *mut u8 {
        // PROT_READ|PROT_WRITE = 3, MAP_PRIVATE|MAP_ANONYMOUS = 0x22
        let ret = unsafe { syscall6(NR_MMAP, 0, len as i64, 3, 0x22, -1, 0) };
        if (-4095..=-1).contains(&ret) {
            core::ptr::null_mut()
        } else {
            ret as *mut u8
        }
    }

    fn munmap(ptr: *mut u8, len: usize) {
        unsafe {
            syscall6(NR_MUNMAP, ptr as i64, len as i64, 0, 0, 0, 0);
        }
    }

    fn dedicated_alloc(layout: Layout) -> *mut u8 {
        if layout.align() > PAGE {
            return core::ptr::null_mut();
        }
        let total = (layout.size() + PAGE + PAGE - 1) & !(PAGE - 1);
        let base = Self::mmap_anon(total);
        if base.is_null() {
            return base;
        }
        // Header in the last word of the first page: total length.
        unsafe {
            (base.add(PAGE - 8) as *mut usize).write(total);
        }
        unsafe { base.add(PAGE) }
    }

    fn dedicated_dealloc(ptr: *mut u8) {
        unsafe {
            let base = ptr.sub(PAGE);
            let total = (base.add(PAGE - 8) as *const usize).read();
            Self::munmap(base, total);
        }
    }

    fn slab_block(&self, state: &mut AllocState, idx: usize) -> *mut u8 {
        let size = CLASS_SIZES[idx];
        let mut chunk = (size * 128).max(64 * 1024);
        chunk = chunk.div_ceil(PAGE) * PAGE;
        let base = Self::mmap_anon(chunk);
        if base.is_null() {
            return core::ptr::null_mut();
        }
        let mut offset = 0usize;
        while offset + size <= chunk {
            let block = unsafe { base.add(offset) };
            unsafe {
                (block as *mut *mut u8).write(state.free[idx]);
            }
            state.free[idx] = block;
            offset += size;
        }
        self.pop_block(state, idx)
    }

    fn pop_block(&self, state: &mut AllocState, idx: usize) -> *mut u8 {
        let head = state.free[idx];
        if !head.is_null() {
            state.free[idx] = unsafe { (head as *const *mut u8).read() };
        }
        head
    }
}

#[cfg(any(aovr_nostd, test))]
unsafe impl core::alloc::GlobalAlloc for MmapAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == 0 {
            return core::ptr::without_provenance_mut(layout.align());
        }
        if Self::is_dedicated(layout) {
            return Self::dedicated_alloc(layout);
        }
        let Some(idx) = Self::class_index(layout.size()) else {
            return Self::dedicated_alloc(layout);
        };
        let state = unsafe { &mut *self.state.get() };
        let block = self.pop_block(state, idx);
        if block.is_null() {
            self.slab_block(state, idx)
        } else {
            block
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if layout.size() == 0 || ptr.is_null() {
            return;
        }
        if Self::is_dedicated(layout) {
            Self::dedicated_dealloc(ptr);
            return;
        }
        let Some(idx) = Self::class_index(layout.size()) else {
            Self::dedicated_dealloc(ptr);
            return;
        };
        let state = unsafe { &mut *self.state.get() };
        unsafe {
            (ptr as *mut *mut u8).write(state.free[idx]);
        }
        state.free[idx] = ptr;
    }
}

// Word-at-a-time loops so LLVM does not lower them to calls to these symbols.

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    let dst = dst as *mut u8;
    let src = src as *const u8;
    let mut i = 0usize;
    while i + 8 <= n {
        unsafe {
            (dst.add(i) as *mut usize)
                .write_unaligned((src.add(i) as *const usize).read_unaligned());
        }
        i += 8;
    }
    while i < n {
        unsafe {
            *dst.add(i) = *src.add(i);
        }
        i += 1;
    }
    dst as *mut c_void
}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    let dst = dst as *mut u8;
    let src = src as *const u8;
    if (dst as usize) < (src as usize) {
        return unsafe { memcpy(dst as *mut c_void, src as *const c_void, n) };
    }
    let mut i = n;
    while i >= 8 {
        i -= 8;
        unsafe {
            (dst.add(i) as *mut usize)
                .write_unaligned((src.add(i) as *const usize).read_unaligned());
        }
    }
    while i > 0 {
        i -= 1;
        unsafe {
            *dst.add(i) = *src.add(i);
        }
    }
    dst as *mut c_void
}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut c_void, value: i32, n: usize) -> *mut c_void {
    let dst = dst as *mut u8;
    let byte = value as u8;
    let pattern = usize::from_ne_bytes([byte; 8]);
    let mut i = 0usize;
    while i + 8 <= n {
        unsafe {
            (dst.add(i) as *mut usize).write_unaligned(pattern);
        }
        i += 8;
    }
    while i < n {
        unsafe {
            *dst.add(i) = byte;
        }
        i += 1;
    }
    dst as *mut c_void
}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
    let a = a as *const u8;
    let b = b as *const u8;
    let mut i = 0usize;
    while i < n {
        let (x, y) = unsafe { (*a.add(i), *b.add(i)) };
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
    unsafe { memcmp(a, b, n) }
}

#[cfg(aovr_nostd)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strlen(s: *const c_char) -> usize {
    // Volatile reads keep LLVM from replacing this loop with a strlen call.
    let mut n = 0usize;
    while unsafe { core::ptr::read_volatile(s.add(n)) } != 0 {
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::alloc::GlobalAlloc;

    #[test]
    fn monotonic_clock_advances() {
        let first = Monotonic::now();
        let second = Monotonic::now();
        assert!(second >= first);
        assert_eq!(
            (first + Duration::from_secs(2)).saturating_duration_since(first),
            Duration::from_secs(2)
        );
        assert!((first - Duration::from_secs(1)) < first);
    }

    #[test]
    fn allocator_reuses_freed_blocks() {
        let allocator = MmapAllocator::new();
        let layout = Layout::from_size_align(32, 8).unwrap();
        let first = unsafe { allocator.alloc(layout) };
        assert!(!first.is_null());
        unsafe {
            first.write(0xAB);
            allocator.dealloc(first, layout);
        }
        let second = unsafe { allocator.alloc(layout) };
        assert_eq!(first, second, "same size class must reuse the block");
        unsafe { allocator.dealloc(second, layout) };
    }

    #[test]
    fn allocator_serves_many_live_blocks() {
        let allocator = MmapAllocator::new();
        let layout = Layout::from_size_align(100, 8).unwrap();
        let mut ptrs = Vec::new();
        for i in 0..200u8 {
            let ptr = unsafe { allocator.alloc(layout) };
            assert!(!ptr.is_null());
            unsafe { ptr.write(i) };
            ptrs.push(ptr);
        }
        for (i, ptr) in ptrs.iter().enumerate() {
            assert_eq!(unsafe { ptr.read() }, i as u8);
        }
        for ptr in ptrs {
            unsafe { allocator.dealloc(ptr, layout) };
        }
    }

    #[test]
    fn allocator_handles_oversized_requests() {
        let allocator = MmapAllocator::new();
        let layout = Layout::from_size_align(300_000, 8).unwrap();
        let ptr = unsafe { allocator.alloc(layout) };
        assert!(!ptr.is_null());
        unsafe {
            ptr.write(0xCD);
            ptr.add(299_999).write(0xEF);
            assert_eq!(ptr.read(), 0xCD);
            assert_eq!(ptr.add(299_999).read(), 0xEF);
            allocator.dealloc(ptr, layout);
        }
    }

    #[test]
    fn run_command_captures_output() {
        let output = run_command("true", &[]).expect("true must run");
        assert!(output.status.success());

        let output =
            run_command("sh", &["-c", "echo out; echo err >&2; exit 3"]).expect("sh must run");
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stdout, b"out\n");
        assert_eq!(output.stderr, b"err\n");

        let err = run_command("aovr-no-such-program-xyz", &[]).unwrap_err();
        assert!(err.is_not_found(), "got: {err}");
    }

    #[test]
    fn read_file_round_trips_and_errors() {
        let bytes = read_file("/proc/self/status").expect("proc status readable");
        assert!(!bytes.is_empty());
        let err = read_file("/nonexistent/aovr-test-file").unwrap_err();
        assert!(err.is_not_found(), "got: {err}");
    }
}
