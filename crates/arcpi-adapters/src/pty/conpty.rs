//! Windows ConPTY 底层驱动（纯 Win32 `kernel32` FFI，零外部 crate 依赖）。

use arcpi_contract::{AppResult, TerminalShell};

/// 构建交互式 shell 启动命令行与可选工作目录。
///
/// - 显式 `wsl:<distro>`：`wsl.exe -d <distro> --cd ~`；若 cwd 本身是 WSL UNC 路径，则优先使用该路径。
/// - WSL UNC cwd：`wsl.exe -d <distro> --cd <posix_cwd>`（启动真实交互式发行版 shell）。
/// - `powershell`：优先 PATH 中的 `pwsh.exe`，不存在时回退 `powershell.exe`，统一 UTF-8 输入/输出。
/// - `pwsh`：只使用 `pwsh.exe`，不可用时由启动失败明确报错。
/// - `cmd`：`cmd.exe /K chcp 65001 >nul`。
pub(crate) fn build_pty_command(cwd: Option<&str>, shell: &str) -> (String, Option<String>, bool) {
    if cfg!(windows) {
        if let Some((distro, posix_cwd)) = cwd.and_then(arcpi_contract::wsl_target_for_path) {
            return wsl_command(&distro, Some(&posix_cwd));
        }
    }
    let shell = TerminalShell::parse(shell);
    match shell {
        TerminalShell::Wsl(distro) => wsl_command(&distro, None),
        TerminalShell::Cmd => ("cmd.exe /K chcp 65001 >nul".to_owned(), workdir(cwd), false),
        TerminalShell::PowerShell => {
            let program = crate::terminal::resolve_pwsh_program()
                .unwrap_or_else(|| "powershell.exe".to_owned());
            (powershell_command(&program), workdir(cwd), false)
        }
        TerminalShell::Pwsh => {
            let program =
                crate::terminal::resolve_pwsh_program().unwrap_or_else(|| "pwsh.exe".to_owned());
            (powershell_command(&program), workdir(cwd), false)
        }
        TerminalShell::GitBash => {
            let program = crate::terminal::resolve_git_bash_program()
                .unwrap_or_else(|| "bash.exe".to_owned());
            (
                format!("{} --login -i", quote_win_arg(&program)),
                workdir(cwd),
                false,
            )
        }
        TerminalShell::Msys2Bash => {
            let program = crate::terminal::resolve_msys2_bash_program()
                .unwrap_or_else(|| "bash.exe".to_owned());
            (
                format!("{} --login -i", quote_win_arg(&program)),
                workdir(cwd),
                false,
            )
        }
        TerminalShell::Nu => {
            let program =
                crate::terminal::resolve_nu_program().unwrap_or_else(|| "nu.exe".to_owned());
            (quote_win_arg(&program), workdir(cwd), false)
        }
        TerminalShell::Unix(name) => {
            let wsl_exe = crate::wsl::resolve_wsl_executable();
            let cmdline = format!("{} -e {}", quote_win_arg(&wsl_exe.to_string_lossy()), name);
            (cmdline, None, true)
        }
    }
}

fn workdir(cwd: Option<&str>) -> Option<String> {
    cwd.map(str::trim)
        .filter(|s| !s.is_empty() && std::path::Path::new(s).is_dir())
        .map(str::to_owned)
}

fn powershell_command(program: &str) -> String {
    format!(
        "{} -NoLogo -NoExit -Command \"chcp 65001 > $null; [Console]::InputEncoding = [Console]::OutputEncoding = $OutputEncoding = [System.Text.UTF8Encoding]::new($false)\"",
        quote_win_arg(program)
    )
}

fn wsl_command(distro: &str, posix_cwd: Option<&str>) -> (String, Option<String>, bool) {
    let wsl_exe = crate::wsl::resolve_wsl_executable();
    let mut cmdline = quote_win_arg(&wsl_exe.to_string_lossy());
    cmdline.push_str(" -d ");
    cmdline.push_str(&quote_win_arg(distro));
    cmdline.push_str(" --cd ");
    cmdline.push_str(&quote_win_arg(
        posix_cwd.filter(|s| !s.is_empty()).unwrap_or("~"),
    ));
    (cmdline, None, true)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for ch in arg.chars() {
        if ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;
    use std::ptr;

    use arcpi_contract::{AppError, AppErrorCode, AppResult};

    use crate::job::ProcessJob;

    type Handle = *mut c_void;
    type Hpc = *mut c_void;
    type Hresult = i32;

    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
    const STARTF_USESTDHANDLES: u32 = 0x0000_0100;
    const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
    const STILL_ACTIVE: u32 = 259;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Coord {
        x: i16,
        y: i16,
    }

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        lp_reserved: *mut u16,
        lp_desktop: *mut u16,
        lp_title: *mut u16,
        dw_x: u32,
        dw_y: u32,
        dw_x_size: u32,
        dw_y_size: u32,
        dw_x_count_chars: u32,
        dw_y_count_chars: u32,
        dw_fill_attribute: u32,
        dw_flags: u32,
        w_show_window: u16,
        cb_reserved2: u16,
        lp_reserved2: *mut u8,
        h_std_input: Handle,
        h_std_output: Handle,
        h_std_error: Handle,
    }

    #[repr(C)]
    struct StartupInfoExW {
        startup_info: StartupInfoW,
        lp_attribute_list: *mut c_void,
    }

    #[repr(C)]
    struct ProcessInformation {
        h_process: Handle,
        h_thread: Handle,
        dw_process_id: u32,
        dw_thread_id: u32,
    }

    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(std::mem::size_of::<Coord>() == 4);
        assert!(std::mem::size_of::<StartupInfoW>() == 104);
        assert!(std::mem::size_of::<StartupInfoExW>() == 112);
        assert!(std::mem::size_of::<ProcessInformation>() == 24);
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn CreatePipe(
            read_pipe: *mut Handle,
            write_pipe: *mut Handle,
            security_attributes: *const c_void,
            size: u32,
        ) -> i32;
        fn CreatePseudoConsole(
            size: Coord,
            input: Handle,
            output: Handle,
            flags: u32,
            pseudo_console: *mut Hpc,
        ) -> Hresult;
        fn ResizePseudoConsole(pseudo_console: Hpc, size: Coord) -> Hresult;
        fn ClosePseudoConsole(pseudo_console: Hpc);
        fn InitializeProcThreadAttributeList(
            attr_list: *mut c_void,
            attr_count: u32,
            flags: u32,
            size: *mut usize,
        ) -> i32;
        fn UpdateProcThreadAttribute(
            attr_list: *mut c_void,
            flags: u32,
            attribute: usize,
            value: *const c_void,
            size: usize,
            prev_value: *mut c_void,
            return_size: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(attr_list: *mut c_void);
        fn CreateProcessW(
            application_name: *const u16,
            command_line: *mut u16,
            process_attrs: *const c_void,
            thread_attrs: *const c_void,
            inherit_handles: i32,
            creation_flags: u32,
            environment: *const c_void,
            current_directory: *const u16,
            startup_info: *const StartupInfoExW,
            process_info: *mut ProcessInformation,
        ) -> i32;
        fn ReadFile(
            file: Handle,
            buffer: *mut u8,
            bytes_to_read: u32,
            bytes_read: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            file: Handle,
            buffer: *const u8,
            bytes_to_write: u32,
            bytes_written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> i32;
        fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// 构造 Unicode 环境块（继承当前进程环境，注入 `TERM=xterm-256color` 与 `COLORTERM=truecolor`，
    /// 并在未显式设置时补齐 UTF-8 环境默认值 `LANG` / `PYTHONUTF8` / `PYTHONIOENCODING`）。
    fn build_unicode_env_block() -> Vec<u16> {
        let mut vars: std::collections::BTreeMap<String, (String, String)> =
            std::collections::BTreeMap::new();
        for (k, v) in std::env::vars_os() {
            let key = k.to_string_lossy().into_owned();
            if key.is_empty() || key.contains('=') || key.contains('\0') {
                continue;
            }
            let val = v.to_string_lossy().into_owned();
            if val.contains('\0') {
                continue;
            }
            vars.insert(key.to_ascii_uppercase(), (key, val));
        }
        vars.insert(
            "TERM".to_owned(),
            ("TERM".to_owned(), "xterm-256color".to_owned()),
        );
        vars.insert(
            "COLORTERM".to_owned(),
            ("COLORTERM".to_owned(), "truecolor".to_owned()),
        );
        if !vars.contains_key("LANG")
            && !vars.contains_key("LC_ALL")
            && !vars.contains_key("LC_CTYPE")
        {
            vars.insert("LANG".to_owned(), ("LANG".to_owned(), "C.UTF-8".to_owned()));
        }
        vars.entry("PYTHONUTF8".to_owned())
            .or_insert_with(|| ("PYTHONUTF8".to_owned(), "1".to_owned()));
        vars.entry("PYTHONIOENCODING".to_owned())
            .or_insert_with(|| ("PYTHONIOENCODING".to_owned(), "utf-8".to_owned()));
        let mut block: Vec<u16> = Vec::new();
        for (k, v) in vars.into_values() {
            block.extend(std::ffi::OsStr::new(&k).encode_wide());
            block.push(u16::from(b'='));
            block.extend(std::ffi::OsStr::new(&v).encode_wide());
            block.push(0);
        }
        block.push(0);
        block
    }

    /// 线程安全的 ConPTY 输出读取句柄封装（在读线程独占持有）。
    pub(crate) struct ConPtyReader {
        handle: Handle,
    }

    // SAFETY: Win32 匿名管道读端句柄可在读线程独占安全使用。
    unsafe impl Send for ConPtyReader {}

    impl ConPtyReader {
        pub(crate) fn read(&mut self, buf: &mut [u8]) -> usize {
            if self.handle.is_null() {
                return 0;
            }
            let mut read: u32 = 0;
            // SAFETY: `self.handle` 为有效管道读端，`buf` 在调用期间有效。
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut read,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                0
            } else {
                read as usize
            }
        }
    }

    impl Drop for ConPtyReader {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: 独占持有的管道句柄。
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
                self.handle = ptr::null_mut();
            }
        }
    }

    /// 线程安全的非阻塞 ConPTY 输入写入封装（由独立写线程串行调用 `WriteFile`，避免管道满死锁或阻塞 UI）。
    #[derive(Clone)]
    pub(crate) struct ConPtyWriter {
        tx: std::sync::Arc<std::sync::Mutex<Option<std::sync::mpsc::Sender<Vec<u8>>>>>,
    }

    struct RawHandle(Handle);

    // SAFETY: 写端句柄只移交到唯一写线程，析构时独占关闭。
    unsafe impl Send for RawHandle {}

    impl Drop for RawHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: 独占关闭。
                unsafe {
                    let _ = CloseHandle(self.0);
                }
                self.0 = ptr::null_mut();
            }
        }
    }

    impl ConPtyWriter {
        fn new(handle: Handle) -> Self {
            let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
            let raw = RawHandle(handle);
            let _ = std::thread::Builder::new()
                .name("arcpi-conpty-writer".to_owned())
                .spawn(move || {
                    let handle = raw;
                    while let Ok(bytes) = rx.recv() {
                        if handle.0.is_null() {
                            break;
                        }
                        let mut offset = 0usize;
                        while offset < bytes.len() {
                            let mut written: u32 = 0;
                            // SAFETY: `handle.0` 有效且切片在调用期间存活。
                            let ok = unsafe {
                                WriteFile(
                                    handle.0,
                                    bytes[offset..].as_ptr(),
                                    (bytes.len() - offset) as u32,
                                    &mut written,
                                    ptr::null_mut(),
                                )
                            };
                            if ok == 0 || written == 0 {
                                return;
                            }
                            offset += written as usize;
                        }
                    }
                });
            Self {
                tx: std::sync::Arc::new(std::sync::Mutex::new(Some(tx))),
            }
        }

        pub(crate) fn write_all(&self, bytes: &[u8]) -> AppResult<()> {
            let guard = self
                .tx
                .lock()
                .map_err(|_| AppError::new(AppErrorCode::AdapterProtocolError, "终端写锁异常"))?;
            let Some(tx) = guard.as_ref() else {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "终端输入管道已关闭",
                ));
            };
            tx.send(bytes.to_vec()).map_err(|_| {
                AppError::new(AppErrorCode::AdapterProtocolError, "写入 ConPTY 输入失败")
            })
        }

        pub(crate) fn close(&self) {
            if let Ok(mut guard) = self.tx.lock() {
                guard.take();
            }
        }
    }

    /// Windows ConPTY 伪终端与子进程生命周期封装。
    pub(crate) struct ConPty {
        hpc: Hpc,
        process: Handle,
        job: Option<ProcessJob>,
        writer: ConPtyWriter,
    }

    // SAFETY: 全部句柄由本结构体独占管理。
    unsafe impl Send for ConPty {}

    impl ConPty {
        pub(crate) fn spawn(
            cmdline: &str,
            cwd: Option<&str>,
            cols: u16,
            rows: u16,
        ) -> AppResult<(Self, ConPtyReader)> {
            let mut pty_in_read: Handle = ptr::null_mut();
            let mut pty_in_write: Handle = ptr::null_mut();
            let mut pty_out_read: Handle = ptr::null_mut();
            let mut pty_out_write: Handle = ptr::null_mut();

            // SAFETY: 创建两对匿名管道供 ConPTY 使用，失败时按已创建句柄回滚关闭。
            unsafe {
                if CreatePipe(&mut pty_in_read, &mut pty_in_write, ptr::null(), 0) == 0 {
                    return Err(AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        "创建 ConPTY 输入管道失败",
                    ));
                }
                if CreatePipe(&mut pty_out_read, &mut pty_out_write, ptr::null(), 0) == 0 {
                    let _ = CloseHandle(pty_in_read);
                    let _ = CloseHandle(pty_in_write);
                    return Err(AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        "创建 ConPTY 输出管道失败",
                    ));
                }

                let mut hpc: Hpc = ptr::null_mut();
                let size = Coord {
                    x: cols.max(2) as i16,
                    y: rows.max(1) as i16,
                };
                let hr = CreatePseudoConsole(size, pty_in_read, pty_out_write, 0, &mut hpc);
                // ConPTY 内部已持有这两端句柄引用，创建后立即关闭本地副本。
                let _ = CloseHandle(pty_in_read);
                let _ = CloseHandle(pty_out_write);
                if hr < 0 || hpc.is_null() {
                    let _ = CloseHandle(pty_in_write);
                    let _ = CloseHandle(pty_out_read);
                    return Err(AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        format!("CreatePseudoConsole 失败: 0x{:08x}", hr as u32),
                    ));
                }

                let mut attr_size: usize = 0;
                let _ = InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut attr_size);
                let mut attr_buf = vec![0u64; attr_size.div_ceil(8).max(1)];
                let attr_list = attr_buf.as_mut_ptr().cast::<c_void>();
                if InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) == 0 {
                    ClosePseudoConsole(hpc);
                    let _ = CloseHandle(pty_in_write);
                    let _ = CloseHandle(pty_out_read);
                    return Err(AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        "InitializeProcThreadAttributeList 失败",
                    ));
                }

                let updated = UpdateProcThreadAttribute(
                    attr_list,
                    0,
                    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                    hpc,
                    std::mem::size_of::<Hpc>(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
                if updated == 0 {
                    DeleteProcThreadAttributeList(attr_list);
                    ClosePseudoConsole(hpc);
                    let _ = CloseHandle(pty_in_write);
                    let _ = CloseHandle(pty_out_read);
                    return Err(AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        "UpdateProcThreadAttribute 失败",
                    ));
                }

                let mut si: StartupInfoExW = std::mem::zeroed();
                si.startup_info.cb = std::mem::size_of::<StartupInfoExW>() as u32;
                let invalid_handle = (-1isize) as Handle;
                si.startup_info.dw_flags = STARTF_USESTDHANDLES;
                si.startup_info.h_std_input = invalid_handle;
                si.startup_info.h_std_output = invalid_handle;
                si.startup_info.h_std_error = invalid_handle;
                si.lp_attribute_list = attr_list;

                let mut cmd_wide = to_wide_null(cmdline);
                let env_block = build_unicode_env_block();
                let cwd_wide = cwd
                    .filter(|s| !s.is_empty() && Path::new(s).is_dir())
                    .map(to_wide_null);
                let mut pi: ProcessInformation = std::mem::zeroed();

                let created = CreateProcessW(
                    ptr::null(),
                    cmd_wide.as_mut_ptr(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                    env_block.as_ptr().cast(),
                    cwd_wide.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
                    &si,
                    &mut pi,
                );
                DeleteProcThreadAttributeList(attr_list);
                if created == 0 {
                    let err = std::io::Error::last_os_error();
                    ClosePseudoConsole(hpc);
                    let _ = CloseHandle(pty_in_write);
                    let _ = CloseHandle(pty_out_read);
                    return Err(AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        format!("ConPTY 启动子进程失败: {err}"),
                    ));
                }
                let _ = CloseHandle(pi.h_thread);
                let job = ProcessJob::attach_raw_handle(pi.h_process);
                Ok((
                    Self {
                        hpc,
                        process: pi.h_process,
                        job,
                        writer: ConPtyWriter::new(pty_in_write),
                    },
                    ConPtyReader {
                        handle: pty_out_read,
                    },
                ))
            }
        }

        pub(crate) fn writer(&self) -> ConPtyWriter {
            self.writer.clone()
        }

        pub(crate) fn resize(&self, cols: u16, rows: u16) -> AppResult<()> {
            if self.hpc.is_null() {
                return Ok(());
            }
            let size = Coord {
                x: cols.max(2) as i16,
                y: rows.max(1) as i16,
            };
            // SAFETY: `self.hpc` 为本对象独占持有的有效 ConPTY 句柄。
            let hr = unsafe { ResizePseudoConsole(self.hpc, size) };
            if hr < 0 {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    format!("ResizePseudoConsole 失败: 0x{:08x}", hr as u32),
                ));
            }
            Ok(())
        }

        pub(crate) fn try_exit_code(&self) -> Option<i32> {
            if self.process.is_null() {
                return Some(0);
            }
            let mut code: u32 = STILL_ACTIVE;
            // SAFETY: `self.process` 有效。
            let ok = unsafe { GetExitCodeProcess(self.process, &mut code) };
            if ok != 0 && code != STILL_ACTIVE {
                Some(code as i32)
            } else {
                None
            }
        }

        pub(crate) fn terminate(&mut self) {
            self.writer.close();
            if let Some(job) = self.job.as_mut() {
                job.terminate();
            }
            if !self.process.is_null() {
                // SAFETY: 终止并释放独占持有的进程句柄。
                unsafe {
                    let _ = TerminateProcess(self.process, 1);
                    let _ = CloseHandle(self.process);
                }
                self.process = ptr::null_mut();
            }
            if !self.hpc.is_null() {
                let hpc_raw = self.hpc as usize;
                self.hpc = ptr::null_mut();
                // ClosePseudoConsole 会同步等待控制台进程退出，放入后台线程避免阻塞 UI。
                let spawned = std::thread::Builder::new()
                    .name("arcpi-conpty-close".to_owned())
                    .spawn(move || {
                        // SAFETY: 句柄已从 self 移走，仅在后台线程关闭一次。
                        unsafe {
                            ClosePseudoConsole(hpc_raw as Hpc);
                        }
                    });
                if spawned.is_err() {
                    // SAFETY: 无法创建后台线程时在当前线程兜底关闭。
                    unsafe {
                        ClosePseudoConsole(hpc_raw as Hpc);
                    }
                }
            }
        }
    }

    impl Drop for ConPty {
        fn drop(&mut self) {
            self.terminate();
        }
    }
}

#[cfg(not(windows))]
mod win {
    use arcpi_contract::{AppError, AppErrorCode, AppResult};

    pub(crate) struct ConPtyReader;
    #[derive(Clone)]
    pub(crate) struct ConPtyWriter;
    pub(crate) struct ConPty;

    impl ConPtyReader {
        pub(crate) fn read(&mut self, _buf: &mut [u8]) -> usize {
            0
        }
    }

    impl ConPtyWriter {
        pub(crate) fn write_all(&self, _bytes: &[u8]) -> AppResult<()> {
            Ok(())
        }
    }

    impl ConPty {
        pub(crate) fn spawn(
            _cmdline: &str,
            _cwd: Option<&str>,
            _cols: u16,
            _rows: u16,
        ) -> AppResult<(Self, ConPtyReader)> {
            Err(AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                "当前平台不支持 ConPTY",
            ))
        }

        pub(crate) fn writer(&self) -> ConPtyWriter {
            ConPtyWriter
        }

        pub(crate) fn resize(&self, _cols: u16, _rows: u16) -> AppResult<()> {
            Ok(())
        }

        pub(crate) fn try_exit_code(&self) -> Option<i32> {
            Some(0)
        }

        pub(crate) fn terminate(&mut self) {}
    }
}

pub(crate) use win::ConPty;

pub(crate) fn spawn_conpty(
    cwd: Option<&str>,
    shell: &str,
    cols: u16,
    rows: u16,
) -> AppResult<(ConPty, win::ConPtyReader, bool)> {
    let (cmdline, workdir, is_wsl) = build_pty_command(cwd, shell);
    let (pty, reader) = ConPty::spawn(&cmdline, workdir.as_deref(), cols, rows)?;
    Ok((pty, reader, is_wsl))
}
