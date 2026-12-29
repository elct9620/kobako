//! The pipe a Frontend makes for one of a process's standard streams, as std
//! makes the ones a child process holds.

use std::io::{self, PipeReader, PipeWriter};

use crate::vfs::FMode;

/// A pipe whose `guest` end, `FMode::READ` or `FMode::WRITE`, a guest file
/// may stand on: `host_pipe_reader` takes the reader, or `host_pipe_writer`
/// the writer. The other end stays the Host App's, an ordinary pipe end.
///
/// On Windows std's `io::pipe` opens both ends for synchronous I/O alone,
/// which no reactor can wait on, so a guest's end comes from here.
pub fn child_pipe(guest: FMode) -> io::Result<(PipeReader, PipeWriter)> {
    #[cfg(unix)]
    {
        let _ = guest;
        io::pipe()
    }
    #[cfg(windows)]
    {
        let (guest_end, host_end) = windows::pipe(guest)?;
        Ok(if guest.contains(FMode::READ) {
            (guest_end.into(), host_end.into())
        } else {
            (host_end.into(), guest_end.into())
        })
    }
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null_mut;

    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_CREATE, FILE_NON_DIRECTORY_FILE, FILE_PIPE_BYTE_STREAM_MODE,
        FILE_PIPE_BYTE_STREAM_TYPE, FILE_PIPE_QUEUE_OPERATION, FILE_SYNCHRONOUS_IO_NONALERT,
        NtOpenFile,
    };
    use windows_sys::Win32::Foundation::{
        GENERIC_READ, GENERIC_WRITE, HANDLE, NTSTATUS, RtlNtStatusToDosError, UNICODE_STRING,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, SYNCHRONIZE,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    use super::FMode;

    /// What the pipe holds each way, Linux's default.
    const PIPE_BUFFER_CAPACITY: u32 = 64 * 1024;

    // windows-sys leaves out this one call; the signature is ntifs.h's.
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        fn NtCreateNamedPipeFile(
            file_handle: *mut HANDLE,
            desired_access: u32,
            object_attributes: *const OBJECT_ATTRIBUTES,
            io_status_block: *mut IO_STATUS_BLOCK,
            share_access: u32,
            create_disposition: u32,
            create_options: u32,
            named_pipe_type: u32,
            read_mode: u32,
            completion_mode: u32,
            maximum_instances: u32,
            inbound_quota: u32,
            outbound_quota: u32,
            default_timeout: *const i64,
        ) -> NTSTATUS;
    }

    /// The guest's end, open for overlapped I/O, then the Host App's, open
    /// for synchronous I/O, as std's `child_pipe` opens its own and the
    /// child's. The pipe has no name, so no other process can open it
    /// between the two. Unlike std's, the guest's end also reads where it
    /// writes, since a pending read is what learns the Host App's end closed.
    pub(super) fn pipe(guest: FMode) -> io::Result<(OwnedHandle, OwnedHandle)> {
        let host_access = if guest.contains(FMode::READ) {
            GENERIC_WRITE | FILE_READ_ATTRIBUTES
        } else {
            GENERIC_READ
        };
        let pipe_fs = open_beneath(
            null_mut(),
            r"\??\PIPE\",
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            0,
        )?;
        let guest_end = create_pipe(&pipe_fs)?;
        let host_end = open_beneath(
            guest_end.as_raw_handle(),
            "",
            host_access,
            0,
            FILE_NON_DIRECTORY_FILE,
        )?;
        Ok((guest_end, host_end))
    }

    fn create_pipe(pipe_fs: &OwnedHandle) -> io::Result<OwnedHandle> {
        // Fifty milliseconds from now in units of 100 ns, `CreateNamedPipeW`'s
        // default wait.
        const DEFAULT_TIMEOUT: i64 = -500_000;
        open_handle(pipe_fs.as_raw_handle(), "", |attributes, handle, status| {
            // SAFETY: `open_handle` keeps each pointer valid across the
            // call, and the timeout is a constant.
            unsafe {
                NtCreateNamedPipeFile(
                    handle,
                    SYNCHRONIZE | GENERIC_READ | GENERIC_WRITE,
                    attributes,
                    status,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    FILE_CREATE,
                    0,
                    FILE_PIPE_BYTE_STREAM_TYPE,
                    FILE_PIPE_BYTE_STREAM_MODE,
                    FILE_PIPE_QUEUE_OPERATION,
                    1,
                    PIPE_BUFFER_CAPACITY,
                    PIPE_BUFFER_CAPACITY,
                    &DEFAULT_TIMEOUT,
                )
            }
        })
    }

    /// Open `name` beneath `root` for synchronous I/O.
    fn open_beneath(
        root: HANDLE,
        name: &str,
        access: u32,
        share: u32,
        options: u32,
    ) -> io::Result<OwnedHandle> {
        open_handle(root, name, |attributes, handle, status| {
            // SAFETY: `open_handle` keeps each pointer valid across the
            // call.
            unsafe {
                NtOpenFile(
                    handle,
                    SYNCHRONIZE | access,
                    attributes,
                    status,
                    share,
                    options | FILE_SYNCHRONOUS_IO_NONALERT,
                )
            }
        })
    }

    /// The handle `open` answers for `name` beneath `root`, or its refusal.
    fn open_handle(
        root: HANDLE,
        name: &str,
        open: impl FnOnce(*const OBJECT_ATTRIBUTES, *mut HANDLE, *mut IO_STATUS_BLOCK) -> NTSTATUS,
    ) -> io::Result<OwnedHandle> {
        let mut name: Vec<u16> = name.encode_utf16().collect();
        let bytes = u16::try_from(size_of_val(name.as_slice())).map_err(io::Error::other)?;
        // An empty name is a null one, as std passes it, since a DLL hooking
        // the call may read the pointer.
        let object_name = if name.is_empty() {
            UNICODE_STRING::default()
        } else {
            UNICODE_STRING {
                Length: bytes,
                MaximumLength: bytes,
                Buffer: name.as_mut_ptr(),
            }
        };
        let attributes = OBJECT_ATTRIBUTES {
            Length: u32::try_from(size_of::<OBJECT_ATTRIBUTES>()).map_err(io::Error::other)?,
            RootDirectory: root,
            ObjectName: &raw const object_name,
            ..OBJECT_ATTRIBUTES::default()
        };
        let mut handle = null_mut();
        let mut status_block = IO_STATUS_BLOCK::default();
        let status = open(
            &raw const attributes,
            &raw mut handle,
            &raw mut status_block,
        );
        if status < 0 {
            // SAFETY: the call reads its argument alone.
            let code = unsafe { RtlNtStatusToDosError(status) };
            return Err(io::Error::from_raw_os_error(code.cast_signed()));
        }
        // SAFETY: the call succeeded, so `handle` is open and owned here alone.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }
}
