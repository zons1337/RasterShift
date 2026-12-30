use std::{io, os::windows::process::CommandExt, path::Path, process::Command};

use windows_sys::Win32::System::{
    SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        THREAD_PRIORITY_BELOW_NORMAL,
    },
};

use super::ThreadPriority;

#[allow(unsafe_code)]
pub fn set_thread_priority(priority: ThreadPriority) {
    let value = match priority {
        ThreadPriority::BelowNormal => THREAD_PRIORITY_BELOW_NORMAL,
        ThreadPriority::Background => THREAD_MODE_BACKGROUND_BEGIN,
    };
    // SAFETY: GetCurrentThread returns a pseudo handle that is always valid for the calling thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), value);
    }
}

#[allow(unsafe_code)]
pub fn physical_memory() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: status is a valid, exclusively borrowed structure whose dwLength is initialised.
    let succeeded = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    succeeded.then_some(status.ullTotalPhys)
}

pub fn reveal_file(file: &Path) -> io::Result<()> {
    let mut argument = std::ffi::OsString::from("/select,\"");
    argument.push(file);
    argument.push("\"");
    Command::new("explorer.exe")
        .raw_arg(argument)
        .spawn()
        .map(drop)
}
