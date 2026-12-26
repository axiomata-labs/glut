//! A program started with the handles it is given and no other: the standard library hands on every handle that can be
//! handed on, and knows no way to start a program in a security environment.

use std::ffi::c_void;
use std::io;
use std::marker::PhantomData;
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, OwnedHandle};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::win::owned;

/// What a program is started with beside its command line; what it names lives as long as the list.
pub(super) struct Attributes<'a> {
    list: Vec<usize>,
    values: PhantomData<&'a [HANDLE]>,
}

impl<'a> Attributes<'a> {
    /// Room for `count` of them.
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: asked without a list, the call only says how large one is.
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &raw mut size) };
        let mut list = vec![0_usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: the list is as large as the call before said.
        if unsafe {
            InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), count, 0, &raw mut size)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            list,
            values: PhantomData,
        })
    }

    fn set<T>(&mut self, which: u32, value: &'a [T]) -> io::Result<()> {
        // SAFETY: the list was made for as many as are set, and `value` outlives it.
        let set = unsafe {
            UpdateProcThreadAttribute(
                self.list.as_mut_ptr().cast(),
                0,
                which as usize,
                value.as_ptr().cast(),
                size_of_val(value),
                null_mut(),
                null(),
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: the list was made by the call that belongs to this one.
        unsafe { DeleteProcThreadAttributeList(self.list.as_mut_ptr().cast()) };
    }
}

/// Whether a program started from here gets `handle`.
pub(super) fn hand_on(handle: HANDLE, on: bool) -> io::Result<()> {
    let flags = if on { HANDLE_FLAG_INHERIT } else { 0 };
    // SAFETY: takes no pointers; a handle that is not open is refused.
    if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, flags) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Starts the program of the command line `line` with this one's input, output and error, with `more` beside them and
/// with nothing else that is open here.
pub(super) fn start(line: &[u16], more: &[BorrowedHandle]) -> io::Result<OwnedHandle> {
    // SAFETY: takes no pointers.
    let standard = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
        .map(|which| unsafe { GetStdHandle(which) });
    let mut handed: Vec<HANDLE> = Vec::new();
    for handle in standard
        .into_iter()
        .chain(more.iter().map(BorrowedHandle::as_raw_handle))
    {
        // One named twice makes the whole list invalid, as output and error in one pipe are.
        if !handle.is_null() && handle != INVALID_HANDLE_VALUE && !handed.contains(&handle) {
            hand_on(handle, true)?;
            handed.push(handle);
        }
    }
    let mut attributes = Attributes::new(1)?;
    if !handed.is_empty() {
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handed)?;
    }
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    [
        startup.StartupInfo.hStdInput,
        startup.StartupInfo.hStdOutput,
        startup.StartupInfo.hStdError,
    ] = standard;
    startup.lpAttributeList = attributes.list.as_mut_ptr().cast::<c_void>();
    // The call may write into the line.
    let mut line: Vec<u16> = line.iter().copied().chain([0]).collect();
    let mut flags = EXTENDED_STARTUPINFO_PRESENT;
    if !crate::desktop::has_console() {
        // A program with a window of its own is the helper: what it starts would open a console on the screen.
        flags |= CREATE_NO_WINDOW;
    }
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: the line ends with a zero, the structure says its own size, and all it names lives through the call.
    let made = unsafe {
        CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            i32::from(!handed.is_empty()),
            flags,
            null(),
            null(),
            (&raw const startup).cast(),
            &raw mut started,
        )
    };
    if made == 0 {
        return Err(io::Error::last_os_error());
    }
    drop(owned(started.hThread));
    owned(started.hProcess)
}

/// Waits until `program` has ended, and says how.
pub(super) fn ended(program: &OwnedHandle) -> io::Result<i32> {
    let mut code = 0;
    // SAFETY: the handle is this program's own, with every right.
    let told = unsafe {
        WaitForSingleObject(program.as_raw_handle(), INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(program.as_raw_handle(), &raw mut code) != 0
    };
    if !told {
        return Err(io::Error::last_os_error());
    }
    Ok(code.cast_signed())
}
