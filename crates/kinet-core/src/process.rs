//! Windows Job Object guard for child processes.
//!
//! Every yt-dlp process Kinet starts (probes and downloads, plus any FFmpeg
//! children they spawn) is placed in a job object configured with
//! `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. The OS closes the job handle when
//! Kinet exits for any reason — including a crash or `taskkill` — so child
//! downloads can never keep running invisibly in the background.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(
        job: *mut c_void,
        info_class: u32,
        info: *const c_void,
        info_len: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_SET_QUOTA: u32 = 0x0100;

#[repr(C)]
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
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

/// Handle to a job object that kills its member processes when dropped (or
/// when the owning process exits). Keep it alive for as long as the child
/// should be allowed to run.
pub struct KillOnCloseJob {
    handle: *mut c_void,
}

// The handle is only used through the Win32 API, which is thread-safe.
unsafe impl Send for KillOnCloseJob {}

impl KillOnCloseJob {
    /// Place the process `pid` (and any children it spawns) into a new
    /// kill-on-close job. Returns `None` if the OS refuses, in which case the
    /// caller simply continues without the guard.
    pub fn attach(pid: u32) -> Option<Self> {
        // SAFETY: All pointers passed below are valid for the duration of the
        // calls; the job handle is checked before use and owned by `Self`.
        unsafe {
            let job = CreateJobObjectW(ptr::null_mut(), ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JobObjectExtendedLimitInformation = std::mem::zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let configured = SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &info as *const JobObjectExtendedLimitInformation as *const c_void,
                size_of::<JobObjectExtendedLimitInformation>() as u32,
            );
            if configured == 0 {
                CloseHandle(job);
                return None;
            }
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if process.is_null() {
                CloseHandle(job);
                return None;
            }
            let assigned = AssignProcessToJobObject(job, process);
            CloseHandle(process);
            if assigned == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Self { handle: job })
        }
    }
}

impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `handle` came from CreateJobObjectW and is closed once.
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}
