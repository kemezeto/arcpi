//! Windows Job Object 子进程树托管（零外部依赖，直接调用 Win32 系统 API）。
//!
//! 将 Agent 子进程在挂起状态下绑定到匿名 Job Object（`KILL_ON_JOB_CLOSE`），
//! 确保停止会话或宿主意外崩溃时，整个派生进程树由内核一并回收。

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt as _;
    use std::process::{Child, Command};
    use std::ptr;
    use std::sync::OnceLock;

    type Handle = *mut c_void;
    type ResumeProcessFn = unsafe extern "system" fn(Handle) -> i32;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(std::mem::size_of::<JobObjectExtendedLimitInformation>() == 144);

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(job_attributes: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            info_class: i32,
            info: *const c_void,
            info_len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
        fn CloseHandle(object: Handle) -> i32;
        fn GetModuleHandleA(module_name: *const i8) -> Handle;
        fn GetProcAddress(module: Handle, proc_name: *const i8) -> *const c_void;
    }

    fn resume_process_fn() -> Option<ResumeProcessFn> {
        static FN: OnceLock<Option<ResumeProcessFn>> = OnceLock::new();
        *FN.get_or_init(|| {
            // SAFETY: ntdll.dll 常驻当前进程地址空间，NtResumeProcess 签名与 Windows ABI 一致。
            unsafe {
                let module = GetModuleHandleA(c"ntdll.dll".as_ptr());
                if module.is_null() {
                    return None;
                }
                let proc_addr = GetProcAddress(module, c"NtResumeProcess".as_ptr());
                if proc_addr.is_null() {
                    return None;
                }
                Some(std::mem::transmute::<*const c_void, ResumeProcessFn>(
                    proc_addr,
                ))
            }
        })
    }

    pub(crate) struct ProcessJob {
        handle: Handle,
    }

    // SAFETY: 匿名 Job Object 内核句柄不绑定创建线程，可安全随 `ProcessSession` 跨线程移动。
    unsafe impl Send for ProcessJob {}

    impl ProcessJob {
        fn create_and_assign(process_handle: Handle) -> Option<Self> {
            // SAFETY: 传入空安全属性与空名称创建匿名作业对象，并设置关闭句柄时终止进程树。
            unsafe {
                let job = CreateJobObjectW(ptr::null(), ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info = JobObjectExtendedLimitInformation::default();
                info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let configured = SetInformationJobObject(
                    job,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                    (&raw const info).cast(),
                    std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
                );
                if configured == 0 {
                    let _ = CloseHandle(job);
                    return None;
                }
                let assigned = AssignProcessToJobObject(job, process_handle);
                if assigned == 0 {
                    let _ = CloseHandle(job);
                    return None;
                }
                Some(Self { handle: job })
            }
        }

        pub(crate) fn attach_raw_handle(process_handle: Handle) -> Option<Self> {
            Self::create_and_assign(process_handle)
        }

        pub(crate) fn terminate(&mut self) {
            if self.handle.is_null() {
                return;
            }
            // SAFETY: `self.handle` 为当前对象独占持有的有效作业句柄，终止后立即关闭并置空。
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
                let _ = CloseHandle(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }

    impl Drop for ProcessJob {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: `self.handle` 为当前对象独占持有的有效作业句柄。
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
                self.handle = ptr::null_mut();
            }
        }
    }

    pub(crate) fn spawn_in_job(
        command: &mut Command,
    ) -> std::io::Result<(Child, Option<ProcessJob>)> {
        let resume = resume_process_fn();
        let flags = if resume.is_some() {
            CREATE_NO_WINDOW | CREATE_SUSPENDED
        } else {
            CREATE_NO_WINDOW
        };
        let spawned = command.creation_flags(flags).spawn();
        command.creation_flags(CREATE_NO_WINDOW);
        let child = spawned?;
        let job = ProcessJob::create_and_assign(child.as_raw_handle());
        if let Some(resume_fn) = resume {
            // SAFETY: `child.as_raw_handle()` 指向刚创建的挂起进程，调用期间保持存活。
            let _ = unsafe { resume_fn(child.as_raw_handle()) };
        }
        Ok((child, job))
    }
}

#[cfg(not(windows))]
mod win {
    use std::process::{Child, Command};

    pub(crate) struct ProcessJob;

    impl ProcessJob {
        #[allow(dead_code)]
        pub(crate) fn attach_raw_handle(_process_handle: *mut std::ffi::c_void) -> Option<Self> {
            None
        }

        pub(crate) fn terminate(&mut self) {}
    }

    pub(crate) fn spawn_in_job(
        command: &mut Command,
    ) -> std::io::Result<(Child, Option<ProcessJob>)> {
        Ok((command.spawn()?, None))
    }
}

pub(crate) use win::{spawn_in_job, ProcessJob};

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn spawn_in_job_runs_command_and_terminates_cleanly() {
        let mut quick = Command::new("cmd");
        quick
            .args(["/c", "echo", "ok"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (child, _job) = spawn_in_job(&mut quick).expect("quick cmd should spawn");
        let output = child.wait_with_output().expect("wait quick cmd");
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("ok"));

        let mut waiting = Command::new("cmd");
        waiting
            .args(["/c", "more"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (mut wait_child, mut job) =
            spawn_in_job(&mut waiting).expect("waiting cmd should spawn");
        if let Some(job_obj) = job.as_mut() {
            job_obj.terminate();
        } else {
            let _ = wait_child.kill();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let exited = loop {
            match wait_child.try_wait().expect("try_wait") {
                Some(_) => break true,
                None if Instant::now() >= deadline => break false,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        if !exited {
            let _ = wait_child.kill();
            let _ = wait_child.wait();
        }
        assert!(exited, "job.terminate() should end child process");
    }
}
