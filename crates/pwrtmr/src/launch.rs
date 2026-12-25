//! Launches `powertamer.exe`: once for a private question, or to stay (ADR 0035 §§3–4, 6).
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use powertamer_contracts::MAX_FRAME_BYTES;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::JobObjects::IsProcessInJob;
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROCESS_INFORMATION, STARTF_FORCEOFFFEEDBACK, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    STARTUPINFOW, UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::transport::{Error, identity};

fn wide(value: &OsStr) -> Result<Vec<u16>, Error> {
    let mut units: Vec<_> = value.encode_wide().collect();
    if units.contains(&0) || units.contains(&u16::from(b'"')) {
        return Err(Error::Failed);
    }
    units.push(0);
    Ok(units)
}

/// The path of the core and its folder, for `CreateProcessW`.
fn program(core: &Path) -> Result<(Vec<u16>, Vec<u16>), Error> {
    if !core.is_absolute()
        || !core
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("powertamer.exe"))
    {
        return Err(Error::Failed);
    }
    Ok((
        wide(core.as_os_str())?,
        wide(core.parent().ok_or(Error::Failed)?.as_os_str())?,
    ))
}

fn command_line(core: &Path, arguments: &str) -> Vec<u16> {
    let mut command = OsString::from("\"");
    command.push(core);
    command.push(format!("\" {arguments}"));
    command.encode_wide().chain([0]).collect()
}

/// Keeps the process of a successful `CreateProcessW`.
fn owned(info: PROCESS_INFORMATION) -> OwnedHandle {
    // SAFETY: CreateProcessW transferred these two handles to us on success.
    unsafe {
        drop(OwnedHandle::from_raw_handle(info.hThread));
        OwnedHandle::from_raw_handle(info.hProcess)
    }
}

/// Starts the core, which stays after this program, its console and its job. It inherits no handle,
/// so a script that reads the output of `pwrtmr start` does not wait for the core to end.
pub fn start(core: &Path) -> Result<OwnedHandle, Error> {
    detached(core, "--background")
}

fn detached(core: &Path, arguments: &str) -> Result<OwnedHandle, Error> {
    let (image, directory) = program(core)?;
    let mut command = command_line(core, arguments);
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_FORCEOFFFEEDBACK,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: The terminated paths, the writable command line and both structures outlive the call.
    let created = unsafe {
        CreateProcessW(
            image.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB,
            null(),
            directory.as_ptr(),
            &startup,
            &mut info,
        )
    };
    if created != 0 {
        return Ok(owned(info));
    }
    // SAFETY: Read right after the failed call, on the same thread.
    let error = unsafe { GetLastError() };
    let mut in_job = 0;
    // SAFETY: The pseudo handle needs no closing, and a null job means any job.
    let known = unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut in_job) } != 0;
    Err(if error == ERROR_ACCESS_DENIED && known && in_job != 0 {
        Error::JobNoBreakaway
    } else {
        Error::Failed
    })
}

/// Whether a process still runs.
pub fn running(process: &OwnedHandle) -> bool {
    // SAFETY: The handle is owned by the caller and carries every right of a process it created.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

fn launch(core: &Path, mut handles: [HANDLE; 3]) -> Result<OwnedHandle, Error> {
    let (image, directory) = program(core)?;
    let build = identity("powertamer");
    if build.contains(['"', '\\', '\0']) {
        return Err(Error::Failed);
    }
    let mut command = command_line(core, &format!("--request --client-build \"{build}\""));

    for handle in handles {
        // SAFETY: All three handles belong to the child ends held by exchange until launch returns.
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(Error::Failed);
        }
    }
    let mut bytes = 0;
    // SAFETY: Null list requests the storage size for one attribute.
    unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes) };
    let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
    let list = storage.as_mut_ptr().cast();
    // SAFETY: Pointer-aligned storage spans at least the size returned by Windows.
    if bytes == 0 || unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut bytes) } == 0 {
        return Err(Error::Failed);
    }
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_FORCEOFFFEEDBACK | STARTF_USESTDHANDLES,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            hStdError: handles[2],
            ..Default::default()
        },
        lpAttributeList: list,
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: The initialized list, three inheritable handles, terminated paths and writable
    // command line outlive CreateProcessW. The attribute list is deleted on either outcome.
    let created = unsafe {
        let ok = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_mut_ptr().cast(),
            size_of_val(&handles),
            null_mut(),
            null(),
        ) != 0
            && CreateProcessW(
                image.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                null(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut info,
            ) != 0;
        DeleteProcThreadAttributeList(list);
        ok
    };
    if !created {
        return Err(Error::Failed);
    }
    Ok(owned(info))
}

fn remaining(deadline: Instant) -> Result<Duration, Error> {
    deadline
        .checked_duration_since(Instant::now())
        .ok_or(Error::Timeout("connecting"))
}

// Keep blocking anonymous-pipe I/O off the calling thread. The one-shot CLI must be able
// to exit even if its child stops reading or an inherited writer never closes.
fn worker<T: Send + 'static>(
    job: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<mpsc::Receiver<io::Result<T>>, Error> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(job());
        })
        .map_err(|_| Error::Failed)?;
    Ok(rx)
}

fn collect<T>(rx: mpsc::Receiver<io::Result<T>>, deadline: Instant) -> Result<T, Error> {
    rx.recv_timeout(remaining(deadline)?)
        .map_err(|err| match err {
            mpsc::RecvTimeoutError::Timeout => Error::Timeout("connecting"),
            mpsc::RecvTimeoutError::Disconnected => Error::Failed,
        })?
        .map_err(|_| Error::Failed)
}

fn read_frame(reader: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn finish_exchange(
    code: u32,
    output: mpsc::Receiver<io::Result<Vec<u8>>>,
    sent: mpsc::Receiver<io::Result<()>>,
    deadline: Instant,
) -> Result<(u32, Vec<u8>), Error> {
    // Collect stdout before stdin so an early child exit (BrokenPipe on stdin)
    // never discards the child's exit code and JSON error response.
    let reply = collect(output, deadline)?;
    if let Err(err) = collect(sent, deadline)
        && reply.is_empty()
    {
        return Err(err);
    }
    Ok((code, reply))
}

pub fn exchange(core: &Path, input: &[u8], timeout: Duration) -> Result<(u32, Vec<u8>), Error> {
    let deadline = Instant::now().checked_add(timeout).ok_or(Error::Failed)?;
    if input.is_empty() || input.len() > MAX_FRAME_BYTES {
        return Err(Error::Failed);
    }
    let (child_in, mut writer) = io::pipe().map_err(|_| Error::Failed)?;
    let (reader, child_out) = io::pipe().map_err(|_| Error::Failed)?;
    let child_err = File::options()
        .write(true)
        .open("NUL")
        .map_err(|_| Error::Failed)?;
    remaining(deadline)?;
    let process = launch(
        core,
        [
            child_in.as_raw_handle(),
            child_out.as_raw_handle(),
            child_err.as_raw_handle(),
        ],
    )?;
    drop((child_in, child_out, child_err));

    let data = input.to_vec();
    let output = worker(move || read_frame(reader))?;
    let sent = worker(move || writer.write_all(&data))?;
    let ms = remaining(deadline)?
        .as_millis()
        .min(u128::from(u32::MAX - 1)) as u32;
    // SAFETY: The child process handle remains owned through the wait and exit-code query.
    let mut code = 0;
    unsafe {
        match WaitForSingleObject(process.as_raw_handle(), ms) {
            WAIT_TIMEOUT => return Err(Error::Timeout("connecting")),
            WAIT_OBJECT_0 => {}
            _ => return Err(Error::Failed),
        }
        if GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0 {
            return Err(Error::Failed);
        }
    }
    finish_exchange(code, output, sent, deadline)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs itself three times: the test, a caller inside a job, and the core that this one starts.
    #[test]
    fn a_started_core_outlives_the_job_of_its_caller_or_is_not_started() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        use windows_sys::Win32::System::Threading::{
            GetProcessId, OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
        };
        const ARGUMENTS: &str = "--exact --nocapture \
            launch::tests::a_started_core_outlives_the_job_of_its_caller_or_is_not_started";
        let image = std::env::current_exe().unwrap();
        if image.file_name().unwrap() == "powertamer.exe" {
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        if let Some(core) = std::env::var_os("PWRTMR_TEST_START") {
            // Wait until the test has put this process in its job.
            io::stdin().read_line(&mut String::new()).unwrap();
            let result = detached(Path::new(&core), ARGUMENTS);
            match &result {
                // SAFETY: The handle is owned by the result.
                Ok(process) => {
                    println!("\nresult={}", unsafe {
                        GetProcessId(process.as_raw_handle())
                    })
                }
                Err(error) => println!("\nresult={error:?}"),
            }
            std::thread::sleep(Duration::from_secs(60));
            return;
        }

        let folder = std::env::temp_dir()
            .join(powertamer_contracts::windows_pipe::new_instance_id().unwrap());
        std::fs::create_dir(&folder).unwrap();
        let core = folder.join("powertamer.exe");
        std::fs::copy(&image, &core).unwrap();
        for allowed in [true, false] {
            // SAFETY: Null arguments make a private job, and its owned handle closes it.
            let job = unsafe {
                let job = CreateJobObjectW(null(), null());
                assert!(!job.is_null());
                OwnedHandle::from_raw_handle(job)
            };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | if allowed {
                    JOB_OBJECT_LIMIT_BREAKAWAY_OK
                } else {
                    0
                };
            let mut caller = Command::new(&image)
                .args(ARGUMENTS.split_whitespace())
                .env("PWRTMR_TEST_START", &core)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            // SAFETY: The structure and both owned handles outlive these calls.
            unsafe {
                assert!(
                    SetInformationJobObject(
                        job.as_raw_handle(),
                        JobObjectExtendedLimitInformation,
                        (&raw const limits).cast(),
                        size_of_val(&limits) as u32,
                    ) != 0
                );
                assert!(AssignProcessToJobObject(job.as_raw_handle(), caller.as_raw_handle()) != 0);
            }
            writeln!(caller.stdin.as_mut().unwrap()).unwrap();
            let mut output = BufReader::new(caller.stdout.take().unwrap());
            let result = output
                .by_ref()
                .lines()
                .find_map(|line| line.unwrap().strip_prefix("result=").map(str::to_owned))
                .unwrap();
            if !allowed {
                assert_eq!(result, "JobNoBreakaway");
                drop(job);
                caller.wait().unwrap();
                continue;
            }
            // SAFETY: The process still runs, so the number is still its own.
            let started = unsafe {
                let process = OpenProcess(
                    PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                    0,
                    result.parse().unwrap(),
                );
                assert!(!process.is_null());
                OwnedHandle::from_raw_handle(process)
            };
            // Closing the job ends the caller. Its output then ends too, unless the core inherited it.
            drop(job);
            caller.wait().unwrap();
            output.read_to_end(&mut Vec::new()).unwrap();
            let outlived = running(&started);
            // SAFETY: The handle was opened with both rights.
            unsafe {
                TerminateProcess(started.as_raw_handle(), 0);
                WaitForSingleObject(started.as_raw_handle(), 5_000);
            }
            assert!(outlived);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn output_limit_includes_exactly_one_full_frame() {
        assert_eq!(
            read_frame(io::repeat(0).take(MAX_FRAME_BYTES as u64))
                .unwrap()
                .len(),
            MAX_FRAME_BYTES
        );
        assert_eq!(
            read_frame(io::repeat(0)).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn blocked_pipe_io_cannot_extend_the_deadline() {
        let (reader, writer) = io::pipe().unwrap();
        let output = worker(move || read_frame(reader)).unwrap();
        assert_eq!(
            collect(output, Instant::now() + Duration::from_millis(25)),
            Err(Error::Timeout("connecting"))
        );
        drop(writer);
    }

    #[test]
    fn broken_pipe_on_send_preserves_child_reply() {
        let deadline = Instant::now() + Duration::from_secs(1);
        let (out_tx, out_rx) = mpsc::channel();
        let (sent_tx, sent_rx) = mpsc::channel();
        out_tx.send(Ok(b"{\"ok\":false}".to_vec())).unwrap();
        sent_tx
            .send(Err(io::Error::from(io::ErrorKind::BrokenPipe)))
            .unwrap();
        assert_eq!(
            finish_exchange(13, out_rx, sent_rx, deadline),
            Ok((13, b"{\"ok\":false}".to_vec()))
        );

        let (out_tx, out_rx) = mpsc::channel();
        let (sent_tx, sent_rx) = mpsc::channel();
        out_tx.send(Ok(Vec::new())).unwrap();
        sent_tx
            .send(Err(io::Error::from(io::ErrorKind::BrokenPipe)))
            .unwrap();
        assert_eq!(
            finish_exchange(1, out_rx, sent_rx, deadline),
            Err(Error::Failed)
        );
    }
}
