//! Win32 process discovery, identity and read-only counters.

use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetActiveProcessorCount, GetProcessIoCounters, GetProcessTimes, GetSystemTimes, OpenProcess,
    IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug)]
pub(super) struct Entry {
    pub(super) pid: u32,
    pub(super) parent: u32,
    pub(super) name: String,
    pub(super) threads: u32,
}

pub(super) fn snapshot() -> io::Result<Vec<Entry>> {
    // SAFETY: these flags request a read-only system process snapshot.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the snapshot call succeeded and ownership is transferred exactly once.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: PROCESSENTRY32W consists of integers and an inline array.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: the handle and the sized out-parameter are live.
    let mut next = unsafe { Process32FirstW(handle.as_raw_handle(), &mut entry) };
    let mut entries = Vec::new();
    while next != 0 {
        let end = entry.szExeFile.iter().position(|ch| *ch == 0).unwrap_or(entry.szExeFile.len());
        entries.push(Entry {
            pid: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(&entry.szExeFile[..end]),
            threads: entry.cntThreads,
        });
        // SAFETY: the same snapshot and sized out-parameter are still live.
        next = unsafe { Process32NextW(handle.as_raw_handle(), &mut entry) };
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) { Ok(entries) } else { Err(error) }
}

pub(super) fn open(pid: u32) -> Option<OwnedHandle> {
    // SAFETY: OpenProcess receives a PID and read-only access flags, with inheritance disabled.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: OpenProcess returned a new, owned process handle.
    Some(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn ticks(value: FILETIME) -> u64 {
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

const ZERO: FILETIME = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };

#[derive(Debug, Clone, Copy)]
pub(super) struct Times {
    pub(super) created: u64,
    pub(super) exited: Option<u64>,
    pub(super) kernel: u64,
    pub(super) user: u64,
}

pub(super) fn times(handle: &OwnedHandle) -> Option<Times> {
    let (mut created, mut exited, mut kernel, mut user) = (ZERO, ZERO, ZERO, ZERO);
    // SAFETY: the handle remains owned and Windows writes to four distinct FILETIME locals.
    let ok = unsafe { GetProcessTimes(handle.as_raw_handle(), &mut created, &mut exited, &mut kernel, &mut user) };
    (ok != 0).then(|| Times {
        created: ticks(created),
        exited: (ticks(exited) != 0).then(|| ticks(exited)),
        kernel: ticks(kernel),
        user: ticks(user),
    })
}

pub(super) fn io_bytes(handle: &OwnedHandle) -> Option<(u64, u64)> {
    // SAFETY: IO_COUNTERS is a C structure of unsigned integers.
    let mut counts: IO_COUNTERS = unsafe { std::mem::zeroed() };
    // SAFETY: the handle remains owned and counts is a live out-parameter.
    let ok = unsafe { GetProcessIoCounters(handle.as_raw_handle(), &mut counts) };
    (ok != 0).then_some((counts.ReadTransferCount, counts.WriteTransferCount))
}

pub(super) fn system_cpu() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (ZERO, ZERO, ZERO);
    // SAFETY: Windows writes to three distinct FILETIME locals.
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    (ok != 0).then(|| (ticks(idle), ticks(kernel) + ticks(user)))
}

pub(super) fn logical_processors() -> u32 {
    // SAFETY: the documented all-groups selector does not require pointers.
    unsafe { GetActiveProcessorCount(0xffff) }
}
