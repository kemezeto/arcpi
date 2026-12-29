//! Windows 平台集成：托盘图标、系统通知、开机启动与外部链接打开。
//!
//! 约束（specs/project.md P7）：不引入第三方 crate，直接通过 Win32 FFI 调用系统 API；
//! 所有平台调用都收敛在 `arcpi-app` 中，避免 UI 层直接访问宿主能力。

use std::collections::VecDeque;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use arcpi_contract::{AppError, AppErrorCode, AppResult};
use arcpi_ui::{PlatformEvent, PlatformSettings, SystemNotification};

#[derive(Debug, Default)]
struct PlatformShared {
    events: VecDeque<PlatformEvent>,
    hwnd: isize,
    tray_added: bool,
    last_session_key: Option<String>,
}

static SHARED: OnceLock<Arc<Mutex<PlatformShared>>> = OnceLock::new();

fn shared() -> Arc<Mutex<PlatformShared>> {
    SHARED
        .get_or_init(|| Arc::new(Mutex::new(PlatformShared::default())))
        .clone()
}

fn push_event(event: PlatformEvent) {
    if let Ok(mut guard) = shared().lock() {
        guard.events.push_back(event);
    }
}

/// 宿主平台桥接。保持轻量：真正的托盘线程只在启用托盘时惰性启动。
#[derive(Default)]
pub struct PlatformBridge {
    last_settings: Option<PlatformSettings>,
    last_launch_on_startup: Option<bool>,
}

impl PlatformBridge {
    pub fn new() -> Self {
        // 先初始化共享队列，确保托盘线程随时可以安全回传事件。
        let _ = shared();
        Self::default()
    }

    pub fn sync_settings(&mut self, settings: &PlatformSettings) {
        if self.last_settings.as_ref() == Some(settings) {
            return;
        }
        let launch_changed = self.last_launch_on_startup != Some(settings.launch_on_startup);
        self.last_launch_on_startup = Some(settings.launch_on_startup);
        self.last_settings = Some(settings.clone());

        if launch_changed {
            if let Err(err) = apply_launch_on_startup(settings.launch_on_startup) {
                tracing::warn!(error = %err.message, "apply launch_on_startup failed");
                push_event(PlatformEvent::Error(format!(
                    "开机启动设置失败：{}",
                    err.message
                )));
            }
        }
        set_tray_visible(settings.show_tray_icon);
    }

    pub fn show_notification(&mut self, notification: &SystemNotification) {
        if let Ok(mut guard) = shared().lock() {
            guard.last_session_key = Some(notification.session_key.clone());
        }
        platform_show_notification(notification);
    }

    pub fn begin_floating_ball_drag(&mut self, title: &str) {
        platform_begin_floating_ball_drag(title);
    }

    pub fn set_floating_ball_region(&mut self, title: &str) {
        platform_set_floating_ball_region(title);
    }

    pub fn is_cursor_over_own_windows(&self, titles: &[&str], margin_px: i32) -> Option<bool> {
        platform_is_cursor_over_own_windows(titles, margin_px)
    }

    pub fn take_events(&mut self) -> Vec<PlatformEvent> {
        shared()
            .lock()
            .map(|mut guard| guard.events.drain(..).collect())
            .unwrap_or_default()
    }

    pub fn open_url(&mut self, url: &str) -> AppResult<()> {
        validate_external_url(url)?;
        platform_open_url(url)
    }

    pub fn open_folder(&mut self, path: &str) -> AppResult<()> {
        let trimmed = path.trim();
        let target = Path::new(trimmed);
        if !target.exists() {
            std::fs::create_dir_all(target).map_err(|e| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("创建本地目录失败：{e}"),
                )
            })?;
        }
        if !target.is_dir() {
            return Err(AppError::new(
                AppErrorCode::SessionCwdNotFound,
                "目标路径不是有效本地目录",
            ));
        }
        platform_open_url(trimmed)
    }

    /// 在外部终端打开目录：优先 `wt.exe`，失败时回退 PowerShell（WSL 路径回退 `wsl.exe`）。
    pub fn open_terminal(&mut self, cwd: &str) -> AppResult<()> {
        let cwd = cwd.trim();
        if cwd.is_empty() {
            return Err(AppError::new(AppErrorCode::InputEmpty, "工作目录不能为空"));
        }
        if arcpi_contract::wsl_target_for_path(cwd).is_none() && !Path::new(cwd).is_dir() {
            return Err(AppError::new(
                AppErrorCode::SessionCwdNotFound,
                "目标路径不是有效本地目录",
            ));
        }
        let mut last_error = None;
        for (program, args) in external_terminal_invocations(cwd) {
            match Command::new(&program).args(&args).spawn() {
                Ok(_) => return Ok(()),
                Err(err) => {
                    last_error = Some(format!("{program}: {err}"));
                }
            }
        }
        Err(AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!(
                "无法启动外部终端：{}",
                last_error.unwrap_or_else(|| "未找到可用终端".to_owned())
            ),
        ))
    }
}

impl Drop for PlatformBridge {
    fn drop(&mut self) {
        set_tray_visible(false);
    }
}

/// 构造外部终端启动候选（按顺序尝试）：优先 Windows Terminal `wt.exe`，
/// 本机路径回退 PowerShell，WSL 路径回退 `wsl.exe`。抽离为纯函数以便单测。
pub fn external_terminal_invocations(cwd: &str) -> Vec<(String, Vec<String>)> {
    if let Some((distro, posix_cwd)) = arcpi_contract::wsl_target_for_path(cwd) {
        return vec![
            (
                "wt.exe".to_owned(),
                vec![
                    "wsl.exe".to_owned(),
                    "-d".to_owned(),
                    distro.clone(),
                    "--cd".to_owned(),
                    posix_cwd.clone(),
                ],
            ),
            (
                "wsl.exe".to_owned(),
                vec!["-d".to_owned(), distro, "--cd".to_owned(), posix_cwd],
            ),
        ];
    }
    vec![
        ("wt.exe".to_owned(), vec!["-d".to_owned(), cwd.to_owned()]),
        (
            "powershell.exe".to_owned(),
            vec![
                "-NoExit".to_owned(),
                "-Command".to_owned(),
                "Set-Location".to_owned(),
                "-LiteralPath".to_owned(),
                cwd.to_owned(),
            ],
        ),
    ]
}

/// 只允许 http/https 外部链接，防止 `file:`、`javascript:` 等危险协议。
pub fn validate_external_url(raw: &str) -> AppResult<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(AppErrorCode::InputEmpty, "链接不能为空"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "仅允许打开 http/https 外部链接",
        ));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "链接包含非法空白或控制字符",
        ));
    }
    Ok(())
}

/// 构造写入 HKCU Run 键的 `reg.exe` 参数；抽离为纯函数以便单测。
pub fn startup_registry_args(exe: &Path, enable: bool) -> Vec<String> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if enable {
        vec![
            "add".to_owned(),
            key.to_owned(),
            "/v".to_owned(),
            "ArcPi".to_owned(),
            "/t".to_owned(),
            "REG_SZ".to_owned(),
            "/d".to_owned(),
            format!("\"{}\"", exe.display()),
            "/f".to_owned(),
        ]
    } else {
        vec![
            "delete".to_owned(),
            key.to_owned(),
            "/v".to_owned(),
            "ArcPi".to_owned(),
            "/f".to_owned(),
        ]
    }
}

pub fn apply_launch_on_startup(enable: bool) -> AppResult<()> {
    let exe = std::env::current_exe().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("无法获取当前程序路径：{e}"),
        )
    })?;
    apply_startup_for_exe(&exe, enable)
}

/// 将系统控制台子进程输出（如 Windows 中文 `reg.exe` 的 OEM/GBK 字节）安全解码为字符串。
fn decode_console_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }
    #[cfg(windows)]
    {
        if let Some(decoded) = win::decode_multibyte(bytes) {
            return decoded;
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn apply_startup_for_exe(exe: &Path, enable: bool) -> AppResult<()> {
    let args = startup_registry_args(exe, enable);
    let mut cmd = Command::new("reg.exe");
    cmd.args(&args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("调用系统注册表工具失败：{e}"),
        )
    })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = decode_console_output(&output.stderr);
    let stderr = stderr.trim().to_owned();
    if !enable {
        // 删除不存在的启动项不视为错误。
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("unable to find")
            || lower.contains("cannot find")
            || stderr.contains("找不到")
        {
            return Ok(());
        }
    }
    Err(AppError::new(
        AppErrorCode::AdapterProtocolError,
        if stderr.is_empty() {
            "写入开机启动项失败".to_owned()
        } else {
            stderr
        },
    ))
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::mpsc;
    use std::sync::OnceLock;

    use super::{push_event, shared};
    use arcpi_contract::{AppError, AppErrorCode, AppResult};
    use arcpi_ui::{PlatformEvent, SystemNotification};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hicon = *mut c_void;
    type Hmenu = *mut c_void;
    type Hcursor = *mut c_void;
    type Hbrush = *mut c_void;
    type Hrgn = *mut c_void;
    type Lpcwstr = *const u16;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult;

    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_COMMAND: u32 = 0x0111;
    const WM_NULL: u32 = 0x0000;
    const WM_SYSCOMMAND: u32 = 0x0112;
    /// `SC_MOVE (0xF010) | HTCAPTION (0x0002)`：绕过 GPUI 对 `WM_NCLBUTTONDOWN` 的拦截，直达 `DefWindowProcW` 启动系统拖动循环。
    const SC_MOVE_DRAG: usize = 0xF012;
    const WM_APP: u32 = 0x8000;
    const WM_TRAY: u32 = WM_APP + 1;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_CONTEXTMENU: u32 = 0x007B;
    const NIN_BALLOONUSERCLICK: u32 = 0x0405;

    const NIM_ADD: u32 = 0x0000;
    const NIM_MODIFY: u32 = 0x0001;
    const NIM_DELETE: u32 = 0x0002;
    const NIF_MESSAGE: u32 = 0x0001;
    const NIF_ICON: u32 = 0x0002;
    const NIF_TIP: u32 = 0x0004;
    const NIF_INFO: u32 = 0x0010;
    const NIF_SHOWTIP: u32 = 0x0080;
    const NIIF_INFO: u32 = 0x0001;

    const MF_STRING: u32 = 0x0000;
    const TPM_RETURNCMD: u32 = 0x0100;
    const TPM_RIGHTBUTTON: u32 = 0x0002;

    const WS_OVERLAPPED: u32 = 0x0000_0000;
    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTSIZE: u32 = 0x0000_0040;
    const LR_SHARED: u32 = 0x0000_8000;
    const IDI_APPLICATION: usize = 32512;
    const IDC_ARROW: usize = 32512;

    const MENU_SHOW: u32 = 1001;
    const MENU_SETTINGS: u32 = 1002;
    const MENU_QUIT: u32 = 1003;

    const TRAY_UID: u32 = 1;
    const TRAY_ICON_RID: usize = 1;

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<WndProc>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: Hicon,
        h_cursor: Hcursor,
        hbr_background: Hbrush,
        lpsz_menu_name: Lpcwstr,
        lpsz_class_name: Lpcwstr,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        h_wnd: Hwnd,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: Hicon,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: [u8; 16],
        h_balloon_icon: Hicon,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            multi_byte_str: *const u8,
            multi_byte_len: i32,
            wide_char_str: *mut u16,
            wide_char_len: i32,
        ) -> i32;
    }

    pub(super) fn decode_multibyte(bytes: &[u8]) -> Option<String> {
        const CP_ACP: u32 = 0;
        const CP_OEMCP: u32 = 1;
        let len = i32::try_from(bytes.len()).ok()?;
        for cp in [CP_OEMCP, CP_ACP] {
            // SAFETY: 只读传入有效字节切片，先查询所需 UTF-16 长度再写入对应容量缓冲区。
            let needed =
                unsafe { MultiByteToWideChar(cp, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
            if needed <= 0 {
                continue;
            }
            let mut wide = vec![0u16; needed as usize];
            let written = unsafe {
                MultiByteToWideChar(cp, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), needed)
            };
            if written > 0 {
                wide.truncate(written as usize);
                return Some(String::from_utf16_lossy(&wide));
            }
        }
        None
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> i32;
        fn ShellExecuteW(
            hwnd: Hwnd,
            operation: Lpcwstr,
            file: Lpcwstr,
            parameters: Lpcwstr,
            directory: Lpcwstr,
            show_cmd: i32,
        ) -> isize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: Lpcwstr,
            window_name: Lpcwstr,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: Hmenu,
            instance: Hinstance,
            param: *mut c_void,
        ) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min_filter: u32, max_filter: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> Lresult;
        fn PostQuitMessage(exit_code: i32);
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn GetCursorPos(point: *mut Point) -> i32;
        fn LoadIconW(instance: Hinstance, icon_name: Lpcwstr) -> Hicon;
        fn LoadImageW(
            instance: Hinstance,
            name: Lpcwstr,
            image_type: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> Hicon;
        fn LoadCursorW(instance: Hinstance, cursor_name: Lpcwstr) -> Hcursor;
        fn CreatePopupMenu() -> Hmenu;
        fn AppendMenuW(menu: Hmenu, flags: u32, id: usize, item: Lpcwstr) -> i32;
        fn TrackPopupMenu(
            menu: Hmenu,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            hwnd: Hwnd,
            rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(menu: Hmenu) -> i32;
        fn FindWindowExW(
            parent: Hwnd,
            child_after: Hwnd,
            class_name: Lpcwstr,
            window_name: Lpcwstr,
        ) -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, process_id: *mut u32) -> u32;
        fn ReleaseCapture() -> i32;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn CreateEllipticRgn(left: i32, top: i32, right: i32, bottom: i32) -> Hrgn;
        fn SetWindowRgn(hwnd: Hwnd, region: Hrgn, redraw: i32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(module_name: Lpcwstr) -> Hinstance;
        fn GetCurrentProcessId() -> u32;
        fn LocalFree(hmem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            data_descr: Lpcwstr,
            optional_entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt_struct: *mut std::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            data_descr: *mut *mut u16,
            optional_entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt_struct: *mut std::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    pub(crate) fn dpapi_protect(plain: &[u8]) -> AppResult<Vec<u8>> {
        let len = u32::try_from(plain.len())
            .map_err(|_| AppError::new(AppErrorCode::AdapterProtocolError, "待加密数据过长"))?;
        let input = DataBlob {
            cb_data: len,
            pb_data: plain.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        // Safety: input points to valid slice for the call duration; output is allocated by DPAPI
        // and freed with LocalFree below.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pb_data.is_null() {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Windows DPAPI 加密失败",
            ));
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec() };
        unsafe {
            LocalFree(output.pb_data.cast());
        }
        Ok(bytes)
    }

    pub(crate) fn dpapi_unprotect(cipher: &[u8]) -> AppResult<Vec<u8>> {
        let len = u32::try_from(cipher.len())
            .map_err(|_| AppError::new(AppErrorCode::AdapterProtocolError, "密文数据过长"))?;
        let input = DataBlob {
            cb_data: len,
            pb_data: cipher.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        // Safety: input points to valid slice for the call duration; output is allocated by DPAPI
        // and freed with LocalFree below.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pb_data.is_null() {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Windows DPAPI 解密失败",
            ));
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec() };
        unsafe {
            LocalFree(output.pb_data.cast());
        }
        Ok(bytes)
    }

    static TRAY_HWND: OnceLock<isize> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn copy_wide(text: &str, dest: &mut [u16]) {
        if dest.is_empty() {
            return;
        }
        let units: Vec<u16> = text
            .encode_utf16()
            .take(dest.len().saturating_sub(1))
            .collect();
        dest[..units.len()].copy_from_slice(&units);
        dest[units.len()] = 0;
    }

    fn resource_id(id: usize) -> Lpcwstr {
        id as Lpcwstr
    }

    fn load_tray_icon() -> Hicon {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let icon = LoadImageW(
                instance,
                resource_id(TRAY_ICON_RID),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            );
            if !icon.is_null() {
                return icon;
            }
            LoadIconW(std::ptr::null_mut(), resource_id(IDI_APPLICATION))
        }
    }

    fn notify_icon_data(hwnd: Hwnd, flags: u32) -> NotifyIconDataW {
        // C 风格 POD 全零初始化，随后逐项填充 Windows SDK 约定字段。
        let mut data: NotifyIconDataW = unsafe { std::mem::zeroed() };
        data.cb_size = std::mem::size_of::<NotifyIconDataW>() as u32;
        data.h_wnd = hwnd;
        data.u_id = TRAY_UID;
        data.u_flags = flags;
        data.u_callback_message = WM_TRAY;
        data.u_version = 4;
        data
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: Hwnd,
        msg: u32,
        wparam: Wparam,
        lparam: Lparam,
    ) -> Lresult {
        match msg {
            WM_TRAY => {
                let event = (lparam as usize & 0xffff) as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => push_event(PlatformEvent::ShowMainWindow),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(hwnd),
                    NIN_BALLOONUSERCLICK => {
                        let session = shared()
                            .lock()
                            .ok()
                            .and_then(|guard| guard.last_session_key.clone());
                        if let Some(key) = session {
                            push_event(PlatformEvent::OpenSession(key));
                        } else {
                            push_event(PlatformEvent::ShowMainWindow);
                        }
                    }
                    _ => {}
                }
                0
            }
            WM_COMMAND => {
                let cmd = (wparam & 0xffff) as u32;
                match cmd {
                    MENU_SHOW => push_event(PlatformEvent::ShowMainWindow),
                    MENU_SETTINGS => push_event(PlatformEvent::ShowSettings),
                    MENU_QUIT => {
                        push_event(PlatformEvent::QuitRequested);
                        PostQuitMessage(0);
                    }
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                let mut data = notify_icon_data(hwnd, 0);
                data.u_flags = 0;
                if let Ok(mut guard) = shared().lock() {
                    if guard.tray_added {
                        Shell_NotifyIconW(NIM_DELETE, &data);
                        guard.tray_added = false;
                    }
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn show_tray_menu(hwnd: Hwnd) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let show = wide("显示 ArcPi");
            let settings = wide("打开设置");
            let quit = wide("退出 ArcPi");
            AppendMenuW(menu, MF_STRING, MENU_SHOW as usize, show.as_ptr());
            AppendMenuW(menu, MF_STRING, MENU_SETTINGS as usize, settings.as_ptr());
            AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, quit.as_ptr());
            let mut pt = Point { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            match cmd as u32 {
                MENU_SHOW => push_event(PlatformEvent::ShowMainWindow),
                MENU_SETTINGS => push_event(PlatformEvent::ShowSettings),
                MENU_QUIT => {
                    push_event(PlatformEvent::QuitRequested);
                    PostQuitMessage(0);
                }
                _ => {}
            }
        }
    }

    fn create_tray_window() -> isize {
        unsafe {
            let class_name = wide("ArcPiTrayWindow");
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WndClassW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: instance,
                h_icon: load_tray_icon(),
                h_cursor: LoadCursorW(std::ptr::null_mut(), resource_id(IDC_ARROW)),
                hbr_background: std::ptr::null_mut(),
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            let _ = RegisterClassW(&class);
            let title = wide("ArcPi");
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            );
            hwnd as isize
        }
    }

    fn run_message_loop() {
        let mut msg: Msg = unsafe { std::mem::zeroed() };
        unsafe {
            loop {
                let result = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                if result <= 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn find_own_window_by_title(title: &str) -> Hwnd {
        let title_wide = wide(title);
        let current_pid = unsafe { GetCurrentProcessId() };
        let mut after: Hwnd = std::ptr::null_mut();
        loop {
            // SAFETY: 传入有效空终止宽字符串，枚举顶层窗口中标题匹配且属于当前进程的窗口。
            let hwnd = unsafe {
                FindWindowExW(
                    std::ptr::null_mut(),
                    after,
                    std::ptr::null(),
                    title_wide.as_ptr(),
                )
            };
            if hwnd.is_null() {
                return std::ptr::null_mut();
            }
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
            if pid == current_pid {
                return hwnd;
            }
            after = hwnd;
        }
    }

    pub fn begin_floating_ball_drag(title: &str) {
        let hwnd = find_own_window_by_title(title);
        if hwnd.is_null() {
            return;
        }
        unsafe {
            ReleaseCapture();
            PostMessageW(hwnd, WM_SYSCOMMAND, SC_MOVE_DRAG, 0);
        }
    }

    pub fn set_floating_ball_region(title: &str) {
        let hwnd = find_own_window_by_title(title);
        if hwnd.is_null() {
            return;
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if GetClientRect(hwnd, &mut rect) == 0 {
                return;
            }
            let width = rect.right.saturating_sub(rect.left);
            let height = rect.bottom.saturating_sub(rect.top);
            if width <= 0 || height <= 0 {
                return;
            }
            let region = CreateEllipticRgn(0, 0, width, height);
            if region.is_null() {
                return;
            }
            if SetWindowRgn(hwnd, region, 1) == 0 {
                tracing::warn!("SetWindowRgn failed for floating ball window");
            }
        }
    }

    pub fn is_cursor_over_own_windows(titles: &[&str], margin_px: i32) -> Option<bool> {
        let mut cursor = Point { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut cursor) } == 0 {
            return None;
        }
        let mut found_any = false;
        for title in titles {
            let hwnd = find_own_window_by_title(title);
            if hwnd.is_null() {
                continue;
            }
            found_any = true;
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0
                && super::point_in_padded_rect(
                    cursor.x,
                    cursor.y,
                    (rect.left, rect.top, rect.right, rect.bottom),
                    margin_px,
                )
            {
                return Some(true);
            }
        }
        found_any.then_some(false)
    }

    pub fn ensure_tray_thread() -> isize {
        let _ = super::shared();
        *TRAY_HWND.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<isize>();
            let spawned = std::thread::Builder::new()
                .name("arcpi-tray".to_owned())
                .spawn(move || {
                    let hwnd = create_tray_window();
                    if let Ok(mut guard) = shared().lock() {
                        guard.hwnd = hwnd;
                    }
                    let _ = tx.send(hwnd);
                    if hwnd != 0 {
                        run_message_loop();
                    }
                });
            if spawned.is_err() {
                return 0;
            }
            rx.recv_timeout(std::time::Duration::from_millis(1500))
                .unwrap_or(0)
        })
    }

    pub fn set_tray_visible(visible: bool) {
        let _ = super::shared();
        let hwnd = ensure_tray_thread();
        if hwnd == 0 {
            return;
        }
        let shared_state = shared();
        let Ok(mut guard) = shared_state.lock() else {
            return;
        };
        if guard.tray_added == visible {
            return;
        }
        let hwnd_ptr = hwnd as Hwnd;
        if visible {
            let mut data =
                notify_icon_data(hwnd_ptr, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);
            data.h_icon = load_tray_icon();
            copy_wide("ArcPi 多 Agent 工作台", &mut data.sz_tip);
            let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 };
            if ok {
                guard.tray_added = true;
            } else {
                tracing::warn!("Shell_NotifyIconW NIM_ADD failed");
            }
        } else {
            let data = notify_icon_data(hwnd_ptr, 0);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            }
            guard.tray_added = false;
        }
    }

    pub fn show_notification(notification: &SystemNotification) {
        let shared_state = shared();
        let Ok(guard) = shared_state.lock() else {
            return;
        };
        if !guard.tray_added || guard.hwnd == 0 {
            return;
        }
        let mut data = notify_icon_data(guard.hwnd as Hwnd, NIF_INFO);
        data.dw_info_flags = NIIF_INFO;
        copy_wide(&notification.body, &mut data.sz_info);
        copy_wide(&notification.title, &mut data.sz_info_title);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn open_url(url: &str) -> AppResult<()> {
        let target_url = url.to_owned();
        // ShellExecuteW 可能在 STA UI 线程内启动嵌套 COM/DDE 消息泵导致重入 panic，
        // 故统一放到后台线程异步执行。
        std::thread::Builder::new()
            .name("arcpi-open-url".to_owned())
            .spawn(move || {
                let operation = wide("open");
                let target = wide(&target_url);
                let result = unsafe {
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        operation.as_ptr(),
                        target.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        1,
                    )
                };
                if result <= 32 {
                    tracing::warn!(
                        url = %target_url,
                        code = result,
                        "ShellExecuteW failed to open url"
                    );
                }
            })
            .map_err(|err| {
                AppError::new(
                    AppErrorCode::AdapterSpawnFailed,
                    format!("启动后台打开链接线程失败：{err}"),
                )
            })?;
        Ok(())
    }
}

#[cfg(windows)]
pub fn set_tray_visible(visible: bool) {
    win::set_tray_visible(visible);
}

#[cfg(not(windows))]
pub fn set_tray_visible(_visible: bool) {}

#[cfg(windows)]
pub fn platform_show_notification(notification: &SystemNotification) {
    win::show_notification(notification);
}

#[cfg(not(windows))]
pub fn platform_show_notification(_notification: &SystemNotification) {}

#[cfg(windows)]
pub fn platform_begin_floating_ball_drag(title: &str) {
    win::begin_floating_ball_drag(title);
}

#[cfg(not(windows))]
pub fn platform_begin_floating_ball_drag(_title: &str) {}

#[cfg(windows)]
pub fn platform_set_floating_ball_region(title: &str) {
    win::set_floating_ball_region(title);
}

#[cfg(not(windows))]
pub fn platform_set_floating_ball_region(_title: &str) {}

/// 判断屏幕坐标 `(px, py)` 是否落在矩形 `(left, top, right, bottom)` 外扩 `margin` 像素后的范围内。
pub fn point_in_padded_rect(px: i32, py: i32, rect: (i32, i32, i32, i32), margin: i32) -> bool {
    let (left, top, right, bottom) = rect;
    let pad = margin.max(0);
    px >= left.saturating_sub(pad)
        && px <= right.saturating_add(pad)
        && py >= top.saturating_sub(pad)
        && py <= bottom.saturating_add(pad)
}

#[cfg(windows)]
pub fn platform_is_cursor_over_own_windows(titles: &[&str], margin_px: i32) -> Option<bool> {
    win::is_cursor_over_own_windows(titles, margin_px)
}

#[cfg(not(windows))]
pub fn platform_is_cursor_over_own_windows(_titles: &[&str], _margin_px: i32) -> Option<bool> {
    None
}

#[cfg(windows)]
pub fn platform_open_url(url: &str) -> AppResult<()> {
    win::open_url(url)
}

#[cfg(not(windows))]
pub fn platform_open_url(_url: &str) -> AppResult<()> {
    Err(AppError::new(
        AppErrorCode::AdapterProtocolError,
        "当前平台不支持打开外部链接",
    ))
}

#[cfg(windows)]
pub(crate) fn dpapi_protect(plain: &[u8]) -> AppResult<Vec<u8>> {
    win::dpapi_protect(plain)
}

#[cfg(not(windows))]
pub(crate) fn dpapi_protect(_plain: &[u8]) -> AppResult<Vec<u8>> {
    Err(AppError::new(
        AppErrorCode::AdapterProtocolError,
        "当前平台不支持 DPAPI 加密",
    ))
}

#[cfg(windows)]
pub(crate) fn dpapi_unprotect(cipher: &[u8]) -> AppResult<Vec<u8>> {
    win::dpapi_unprotect(cipher)
}

#[cfg(not(windows))]
pub(crate) fn dpapi_unprotect(_cipher: &[u8]) -> AppResult<Vec<u8>> {
    Err(AppError::new(
        AppErrorCode::AdapterProtocolError,
        "当前平台不支持 DPAPI 解密",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_registry_args_are_parameterized_and_quoted() {
        let exe = Path::new(r"C:\Program Files\ArcPi\arcpi.exe");
        let add = startup_registry_args(exe, true);
        assert_eq!(add[0], "add");
        assert!(add
            .iter()
            .any(|a| a == r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"));
        assert!(add
            .iter()
            .any(|a| a == "\"C:\\Program Files\\ArcPi\\arcpi.exe\""));
        let remove = startup_registry_args(exe, false);
        assert_eq!(remove[0], "delete");
        assert!(!remove.iter().any(|a| a == "/d"));
    }

    #[test]
    fn decode_console_output_handles_utf8_and_windows_oem() {
        assert_eq!(decode_console_output(b""), "");
        assert_eq!(
            decode_console_output("错误：找不到".as_bytes()),
            "错误：找不到"
        );
        #[cfg(windows)]
        {
            // GBK/CP936 字节序列："错误"
            let gbk_bytes = b"\xb4\xed\xce\xf3";
            assert_eq!(decode_console_output(gbk_bytes), "错误");
        }
    }

    #[test]
    fn external_terminal_invocations_prefer_wt_and_fallback() {
        let local = external_terminal_invocations(r"C:\work dir");
        assert_eq!(local[0].0, "wt.exe");
        assert_eq!(local[0].1, vec!["-d".to_owned(), r"C:\work dir".to_owned()]);
        assert_eq!(local[1].0, "powershell.exe");
        assert!(local[1].1.iter().any(|arg| arg == r"C:\work dir"));

        let wsl = external_terminal_invocations(r"\\wsl.localhost\Ubuntu\home\dev");
        assert_eq!(wsl[0].0, "wt.exe");
        assert!(wsl[0].1.contains(&"Ubuntu".to_owned()));
        assert!(wsl[0].1.contains(&"/home/dev".to_owned()));
        assert_eq!(wsl[1].0, "wsl.exe");
        assert!(wsl[1].1.contains(&"Ubuntu".to_owned()));
    }

    #[test]
    fn external_url_validation_only_allows_http_and_https() {
        assert!(validate_external_url("https://example.com/docs").is_ok());
        assert!(validate_external_url("http://127.0.0.1:5173").is_ok());
        for bad in [
            "",
            "   ",
            "file:///C:/secret.txt",
            "javascript:alert(1)",
            "https://example.com/a b",
            "https://example.com/\nnext",
        ] {
            assert!(
                validate_external_url(bad).is_err(),
                "expected reject: {bad:?}"
            );
        }
    }

    #[test]
    fn point_in_padded_rect_checks_bounds_and_margin() {
        let rect = (100, 200, 188, 288);
        assert!(point_in_padded_rect(140, 240, rect, 0));
        assert!(point_in_padded_rect(100, 200, rect, 0));
        assert!(point_in_padded_rect(90, 240, rect, 10));
        assert!(!point_in_padded_rect(89, 240, rect, 10));
        assert!(point_in_padded_rect(198, 298, rect, 10));
        assert!(!point_in_padded_rect(199, 298, rect, 10));
        // 负 margin 按 0 处理
        assert!(!point_in_padded_rect(99, 240, rect, -5));
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_roundtrip_encrypts_and_rejects_corrupted_payload() {
        let secret = b"arcpi-noise-private-key-material-32b";
        let encrypted = dpapi_protect(secret).expect("dpapi protect");
        assert_ne!(encrypted.as_slice(), secret.as_slice());
        let decrypted = dpapi_unprotect(&encrypted).expect("dpapi unprotect");
        assert_eq!(decrypted.as_slice(), secret.as_slice());
        let mut tampered = encrypted.clone();
        tampered[0] ^= 0xFF;
        assert!(dpapi_unprotect(&tampered).is_err());
    }
}
