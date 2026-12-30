#[cfg(windows)]
mod windows;

use std::{io, path::Path, process::Command};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadPriority {
    BelowNormal,
    Background,
}

pub fn set_thread_priority(priority: ThreadPriority) {
    #[cfg(windows)]
    windows::set_thread_priority(priority);
    #[cfg(not(windows))]
    let _ = priority;
}

pub fn physical_memory() -> Option<u64> {
    #[cfg(windows)]
    return windows::physical_memory();
    #[cfg(not(windows))]
    None
}

pub fn open_folder(folder: &Path) -> io::Result<()> {
    if !folder.is_dir() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(program).arg(folder).spawn().map(drop)
}

pub fn reveal_file(file: &Path) -> io::Result<()> {
    if !file.exists() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    #[cfg(windows)]
    return windows::reveal_file(file);
    #[cfg(not(windows))]
    open_folder(file.parent().unwrap_or(file))
}
