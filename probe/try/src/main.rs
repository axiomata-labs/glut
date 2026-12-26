//! `glut-try look <file>` writes into `<file>` what this program was given; `glut-try start <ways> -- <line>` starts
//! `<line>` in the ways named — `list` (only the handles named), `own` (its variables by hand), `quiet` (a console of
//! its own nobody sees), `std` (its input and output named) — and says how it ended.

#[cfg(windows)]
fn main() {
    use std::io::Write as _;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{GetLastError, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::Storage::FileSystem::GetFileType;
    use windows_sys::Win32::System::Console::{
        GetConsoleCP, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    use windows_sys::Win32::System::Environment::GetEnvironmentStringsW;
    use windows_sys::Win32::System::Threading::*;

    let standard: [HANDLE; 3] = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
        .map(|which| unsafe { GetStdHandle(which) });
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "look" {
        let kinds = standard.map(|handle| (handle.addr(), unsafe { GetFileType(handle) }));
        let console = unsafe { GetConsoleCP() };
        let told = format!("handles {kinds:?} console {console} word {:?}", std::env::var("A_WORD"));
        std::fs::write(&args[1], &told).unwrap();
        let said = writeln!(std::io::stdout(), "looked");
        std::fs::write(&args[1], format!("{told} said {said:?}")).unwrap();
        return;
    }
    let has = |way: &str| args[1].split(',').any(|named| named == way);
    let own = std::env::args().skip(4).collect::<Vec<_>>().join(" ");
    let mut line: Vec<u16> = own.encode_utf16().chain([0]).collect();
    unsafe {
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        let mut flags = EXTENDED_STARTUPINFO_PRESENT;
        let mut handed: Vec<HANDLE> = Vec::new();
        for handle in standard {
            if !handle.is_null() && !handed.contains(&handle) {
                let set = SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
                eprintln!("hand on {}: {set} {}", handle.addr(), GetLastError());
                handed.push(handle);
            }
        }
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
        let mut list = vec![0_usize; size.div_ceil(8)];
        InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), 1, 0, &mut size);
        if has("list") {
            let set = UpdateProcThreadAttribute(
                list.as_mut_ptr().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handed.as_ptr().cast(),
                size_of_val(&*handed),
                null_mut(),
                null(),
            );
            eprintln!("list: {set} {}", GetLastError());
            startup.lpAttributeList = list.as_mut_ptr().cast();
        }
        if has("std") {
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            [startup.StartupInfo.hStdInput, startup.StartupInfo.hStdOutput, startup.StartupInfo.hStdError] = standard;
        }
        if has("quiet") {
            flags |= CREATE_NO_WINDOW;
        }
        let mut variables = null_mut();
        if has("own") {
            flags |= CREATE_UNICODE_ENVIRONMENT;
            variables = GetEnvironmentStringsW();
        }
        let mut started = PROCESS_INFORMATION::default();
        let made = CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            variables.cast(),
            null(),
            (&raw const startup).cast(),
            &mut started,
        );
        if made == 0 {
            println!("not started: {}", GetLastError());
            return;
        }
        WaitForSingleObject(started.hProcess, 20_000);
        let mut code = 0;
        GetExitCodeProcess(started.hProcess, &mut code);
        println!("ended with {code:#x}, console {}", windows_sys::Win32::System::Console::GetConsoleCP());
    }
}

#[cfg(not(windows))]
fn main() {}
