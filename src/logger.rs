use std::io::Write;
use std::path::{PathBuf};
use std::sync::RwLock;

static CURRENT_LOG_PATH: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Renvoie le chemin du fichier journal situé au même niveau que l'exécutable
pub fn get_log_file_path() -> PathBuf {
    if let Ok(guard) = CURRENT_LOG_PATH.read() {
        if let Some(ref path) = *guard {
            return path.clone();
        }
    }
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            return dir.join("libertide.log");
        }
    }
    std::env::temp_dir().join("libertide.log")
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    pub const STD_OUTPUT_HANDLE: u32 = 0xFFFFFFF5; // -11i32 as u32
    pub const STD_ERROR_HANDLE: u32 = 0xFFFFFFF4;  // -12i32 as u32
    pub const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;
    pub const DUPLICATE_SAME_ACCESS: u32 = 0x00000002;
    pub const CP_UTF8: u32 = 65001;

    pub const O_WRONLY: i32 = 0x0001;
    pub const O_BINARY: i32 = 0x8000;
    pub const _IONBF: i32 = 0x0004;

    extern "system" {
        pub fn CreatePipe(
            hReadPipe: *mut *mut c_void,
            hWritePipe: *mut *mut c_void,
            lpPipeAttributes: *mut c_void,
            nSize: u32,
        ) -> i32;
        pub fn SetConsoleOutputCP(wCodePageID: u32) -> i32;
        pub fn SetConsoleCP(wCodePageID: u32) -> i32;
        pub fn SetStdHandle(nStdHandle: u32, hHandle: *mut c_void) -> i32;
        pub fn GetStdHandle(nStdHandle: u32) -> *mut c_void;
        pub fn ReadFile(
            hFile: *mut c_void,
            lpBuffer: *mut u8,
            nNumberOfBytesToRead: u32,
            lpNumberOfBytesRead: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        pub fn WriteFile(
            hFile: *mut c_void,
            lpBuffer: *const u8,
            nNumberOfBytesToWrite: u32,
            lpNumberOfBytesWritten: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        pub fn CloseHandle(hObject: *mut c_void) -> i32;
        pub fn DuplicateHandle(
            hSourceProcessHandle: *mut c_void,
            hSourceHandle: *mut c_void,
            hTargetProcessHandle: *mut c_void,
            lpTargetHandle: *mut *mut c_void,
            dwDesiredAccess: u32,
            bInheritHandle: i32,
            dwOptions: u32,
        ) -> i32;
        pub fn GetCurrentProcess() -> *mut c_void;
    }

    extern "C" {
        pub fn _open_osfhandle(osfhandle: isize, flags: i32) -> i32;
        pub fn _dup2(fd1: i32, fd2: i32) -> i32;
        pub fn _close(fd: i32) -> i32;
        pub fn __acrt_iob_func(index: u32) -> *mut c_void;
        pub fn setvbuf(stream: *mut c_void, buffer: *mut u8, mode: i32, size: usize) -> i32;
        pub fn setlocale(category: i32, locale: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    }
}

#[cfg(not(windows))]
extern "C" {
    #[link_name = "pipe"]
    fn libc_pipe(pipefd: *mut i32) -> i32;
    #[link_name = "dup"]
    fn libc_dup(fd: i32) -> i32;
    #[link_name = "dup2"]
    fn libc_dup2(oldfd: i32, newfd: i32) -> i32;
    #[link_name = "close"]
    fn libc_close(fd: i32) -> i32;
    #[link_name = "read"]
    fn libc_read(fd: i32, buf: *mut u8, count: usize) -> isize;
    #[link_name = "write"]
    fn libc_write(fd: i32, buf: *const u8, count: usize) -> isize;
}

/// Transcode un octet isolé non-UTF8 (provenant de commandes OEM CP850 ou ANSI Windows-1252) vers son caractère Unicode
fn decode_legacy_byte(b: u8) -> char {
    match b {
        // Table de correspondance CP850 (console DOS / commandes Windows françaises)
        0x82 => 'é',
        0x85 => 'à',
        0x88 => 'ê',
        0x8A => 'è',
        0x87 => 'ç',
        0x83 => 'â',
        0x84 => 'ä',
        0x89 => 'ë',
        0x8B => 'ï',
        0x8C => 'î',
        0x93 => 'ô',
        0x94 => 'ö',
        0x96 => 'û',
        0x97 => 'ù',
        0x80 => 'Ç',
        0x90 => 'É',
        // Table ANSI Windows-1252
        0xC0 => 'À',
        0xC2 => 'Â',
        0xC8 => 'È',
        0xC9 => 'É',
        0xCA => 'Ê',
        0xE0 => 'à',
        0xE2 => 'â',
        0xE7 => 'ç',
        0xE8 => 'è',
        0xE9 => 'é',
        0xEA => 'ê',
        0xEE => 'î',
        0xEF => 'ï',
        0xF4 => 'ô',
        0xF9 => 'ù',
        0xFB => 'û',
        _ => b as char,
    }
}

/// Écrit les octets reçus dans le fichier journal en garantissant un flux UTF-8 valide
fn write_sanitized_utf8<W: Write>(writer: &mut W, leftover: &mut Vec<u8>, incoming: &[u8]) {
    leftover.extend_from_slice(incoming);
    let mut data = &leftover[..];
    let mut out_bytes = Vec::with_capacity(data.len() + 16);

    while !data.is_empty() {
        match std::str::from_utf8(data) {
            Ok(valid) => {
                out_bytes.extend_from_slice(valid.as_bytes());
                data = &[];
                break;
            }
            Err(err) => {
                let valid_len = err.valid_up_to();
                if valid_len > 0 {
                    out_bytes.extend_from_slice(&data[..valid_len]);
                    data = &data[valid_len..];
                }
                match err.error_len() {
                    Some(len) => {
                        // Octet non-UTF8 (OEM / ANSI) : transcodage explicite vers le bon caractère accentué
                        for &b in &data[..len] {
                            let mut ch_buf = [0u8; 4];
                            let ch = decode_legacy_byte(b);
                            let encoded = ch.encode_utf8(&mut ch_buf);
                            out_bytes.extend_from_slice(encoded.as_bytes());
                        }
                        data = &data[len..];
                    }
                    None => {
                        // Séquence multi-octets incomplète en fin de tampon : conservée pour le prochain bloc
                        break;
                    }
                }
            }
        }
    }

    let _ = writer.write_all(&out_bytes);
    let _ = writer.flush();
    *leftover = data.to_vec();
}

fn flush_leftover_utf8<W: Write>(writer: &mut W, leftover: &[u8]) {
    if leftover.is_empty() {
        return;
    }
    let mut out_bytes = Vec::with_capacity(leftover.len() * 2);
    for &b in leftover {
        let mut ch_buf = [0u8; 4];
        let ch = decode_legacy_byte(b);
        let encoded = ch.encode_utf8(&mut ch_buf);
        out_bytes.extend_from_slice(encoded.as_bytes());
    }
    let _ = writer.write_all(&out_bytes);
    let _ = writer.flush();
}

fn setup_panic_hook() {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        eprintln!("[Panique] Une erreur critique est survenue : {info}");
        prev_hook(info);
    }));
}

/// Initialise la capture des sorties pour tracer le dernier run de l'application
pub fn init_file_logger() {
    let pid = std::process::id();
    let mut candidates = Vec::new();

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            candidates.push(dir.join("libertide.log"));
            candidates.push(dir.join(format!("libertide_{pid}.log")));
        }
    }
    candidates.push(std::env::temp_dir().join("libertide.log"));
    candidates.push(std::env::temp_dir().join(format!("libertide_{pid}.log")));

    let mut opened = None;
    for candidate in candidates {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(&candidate) {
            opened = Some((f, candidate));
            break;
        }
        if let Ok(f) = std::fs::OpenOptions::new().write(true).create(true).append(true).open(&candidate) {
            opened = Some((f, candidate));
            break;
        }
    }

    let (mut file, log_path) = match opened {
        Some(pair) => pair,
        None => {
            eprintln!("[Journal] Impossible de créer un fichier journal accessible.");
            return;
        }
    };

    if let Ok(mut guard) = CURRENT_LOG_PATH.write() {
        *guard = Some(log_path.clone());
    }

    let _ = writeln!(file, "--- Démarrage de Libertide (v{}) ---", env!("CARGO_PKG_VERSION"));
    let _ = file.flush();

    #[cfg(windows)]
    unsafe {
        // Configure la locale C CRT en UTF-8 pour éviter les conversions ANSI/OEM
        const LC_ALL: i32 = 0;
        let _ = sys::setlocale(LC_ALL, b".UTF-8\0".as_ptr() as *const std::ffi::c_char);

        // Bascule la console Windows (entrée et sortie) en UTF-8 natif
        let _ = sys::SetConsoleOutputCP(sys::CP_UTF8);
        let _ = sys::SetConsoleCP(sys::CP_UTF8);

        let orig_stdout = sys::GetStdHandle(sys::STD_OUTPUT_HANDLE);
        let orig_stderr = sys::GetStdHandle(sys::STD_ERROR_HANDLE);
        let cur_proc = sys::GetCurrentProcess();

        let mut dup_orig_stdout = std::ptr::null_mut();
        let mut dup_orig_stderr = std::ptr::null_mut();

        if !orig_stdout.is_null() && orig_stdout != sys::INVALID_HANDLE_VALUE {
            let _ = sys::DuplicateHandle(
                cur_proc,
                orig_stdout,
                cur_proc,
                &mut dup_orig_stdout,
                0,
                0,
                sys::DUPLICATE_SAME_ACCESS,
            );
        }
        if !orig_stderr.is_null() && orig_stderr != sys::INVALID_HANDLE_VALUE {
            let _ = sys::DuplicateHandle(
                cur_proc,
                orig_stderr,
                cur_proc,
                &mut dup_orig_stderr,
                0,
                0,
                sys::DUPLICATE_SAME_ACCESS,
            );
        }

        let mut read_pipe = std::ptr::null_mut();
        let mut write_pipe = std::ptr::null_mut();

        if sys::CreatePipe(&mut read_pipe, &mut write_pipe, std::ptr::null_mut(), 65536) != 0 {
            let mut write_pipe_err = std::ptr::null_mut();
            let mut write_pipe_crt_out = std::ptr::null_mut();
            let mut write_pipe_crt_err = std::ptr::null_mut();

            let _ = sys::DuplicateHandle(cur_proc, write_pipe, cur_proc, &mut write_pipe_err, 0, 1, sys::DUPLICATE_SAME_ACCESS);
            let _ = sys::DuplicateHandle(cur_proc, write_pipe, cur_proc, &mut write_pipe_crt_out, 0, 1, sys::DUPLICATE_SAME_ACCESS);
            let _ = sys::DuplicateHandle(cur_proc, write_pipe, cur_proc, &mut write_pipe_crt_err, 0, 1, sys::DUPLICATE_SAME_ACCESS);

            // Redirection des flux Win32 (println! et eprintln!)
            let _ = sys::SetStdHandle(sys::STD_OUTPUT_HANDLE, write_pipe);
            let _ = sys::SetStdHandle(sys::STD_ERROR_HANDLE, write_pipe_err);

            // Redirection des flux C CRT (stdout: 1, stderr: 2) en mode écriture binaire
            let crt_fd_out = sys::_open_osfhandle(write_pipe_crt_out as isize, sys::O_WRONLY | sys::O_BINARY);
            if crt_fd_out >= 0 {
                let _ = sys::_dup2(crt_fd_out, 1);
                let _ = sys::_close(crt_fd_out);
            }

            let crt_fd_err = sys::_open_osfhandle(write_pipe_crt_err as isize, sys::O_WRONLY | sys::O_BINARY);
            if crt_fd_err >= 0 {
                let _ = sys::_dup2(crt_fd_err, 2);
                let _ = sys::_close(crt_fd_err);
            }

            // Désactivation du tampon CRT pour capturer immédiatement printf/fprintf/puts
            let c_stdout = sys::__acrt_iob_func(1);
            if !c_stdout.is_null() {
                let _ = sys::setvbuf(c_stdout, std::ptr::null_mut(), sys::_IONBF, 0);
            }
            let c_stderr = sys::__acrt_iob_func(2);
            if !c_stderr.is_null() {
                let _ = sys::setvbuf(c_stderr, std::ptr::null_mut(), sys::_IONBF, 0);
            }

            let fallback_out = if !dup_orig_stdout.is_null() && dup_orig_stdout != sys::INVALID_HANDLE_VALUE {
                dup_orig_stdout
            } else if !dup_orig_stderr.is_null() && dup_orig_stderr != sys::INVALID_HANDLE_VALUE {
                dup_orig_stderr
            } else {
                std::ptr::null_mut()
            };

            let read_pipe_raw = read_pipe as usize;
            let fallback_out_raw = fallback_out as usize;

            std::thread::Builder::new()
                .name("file_logger".to_string())
                .spawn(move || {
                    let r_pipe = read_pipe_raw as *mut std::ffi::c_void;
                    let o_handle = fallback_out_raw as *mut std::ffi::c_void;
                    let mut buf = [0u8; 4096];
                    let mut leftover = Vec::new();

                    loop {
                        let mut read_bytes: u32 = 0;
                        let ok = sys::ReadFile(r_pipe, buf.as_mut_ptr(), buf.len() as u32, &mut read_bytes, std::ptr::null_mut());
                        if ok == 0 || read_bytes == 0 {
                            break;
                        }
                        let chunk = &buf[..read_bytes as usize];
                        write_sanitized_utf8(&mut file, &mut leftover, chunk);

                        if !o_handle.is_null() && o_handle != sys::INVALID_HANDLE_VALUE {
                            let mut written: u32 = 0;
                            sys::WriteFile(o_handle, chunk.as_ptr(), chunk.len() as u32, &mut written, std::ptr::null_mut());
                        }
                    }
                    if !leftover.is_empty() {
                        flush_leftover_utf8(&mut file, &leftover);
                    }
                    sys::CloseHandle(r_pipe);
                })
                .ok();
        }
    }

    #[cfg(not(windows))]
    unsafe {
        let mut fds = [0i32; 2];
        if libc_pipe(fds.as_mut_ptr()) == 0 {
            let orig_out = libc_dup(1);
            let orig_err = libc_dup(2);
            let _ = libc_dup2(fds[1], 1);
            let _ = libc_dup2(fds[1], 2);
            let _ = libc_close(fds[1]);

            let read_fd = fds[0];
            std::thread::Builder::new()
                .name("file_logger".to_string())
                .spawn(move || {
                    let mut buf = [0u8; 4096];
                    let mut leftover = Vec::new();
                    loop {
                        let n = libc_read(read_fd, buf.as_mut_ptr(), buf.len());
                        if n <= 0 {
                            break;
                        }
                        let chunk = &buf[..n as usize];
                        write_sanitized_utf8(&mut file, &mut leftover, chunk);

                        let target_fd = if orig_out >= 0 { orig_out } else { orig_err };
                        if target_fd >= 0 {
                            let _ = libc_write(target_fd, chunk.as_ptr(), chunk.len());
                        }
                    }
                    if !leftover.is_empty() {
                        flush_leftover_utf8(&mut file, &leftover);
                    }
                    libc_close(read_fd);
                })
                .ok();
        }
    }

    setup_panic_hook();
    println!("[Journal] Fichier de log initialisé : {}", log_path.display());
}