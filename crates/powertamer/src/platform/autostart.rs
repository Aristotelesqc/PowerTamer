//! The Windows Task Scheduler adapter. Calls run with the process's existing token.

use crate::autostart::{
    self, Action, BUSY_OR_BLOCKED, Failure, PendingMutation, PendingRecord, Scheduler,
    SchedulerTime, Status, Task,
};
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::log::Logger;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::os::windows::{
    ffi::OsStringExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::CommandExt,
};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_BUSY, ERROR_GEN_FAILURE,
    ERROR_INVALID_DATA, ERROR_TIMEOUT, GetLastError, LocalFree, SetLastError, WAIT_ABANDONED,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    EqualSid, GetSecurityDescriptorOwner, GetTokenInformation, LookupAccountNameW,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Com::CoCreateGuid;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetTickCount64};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateMutexW, GetCurrentProcess, OpenProcessToken, ReleaseMutex,
    WaitForSingleObject,
};
use windows_sys::core::GUID;

const FILE_NOT_FOUND_HRESULT: u32 = 0x8007_0002;
const PATH_NOT_FOUND_HRESULT: u32 = 0x8007_0003;
// Bound a child even if the scheduler service never answers its RPC.
const COMMAND_TIMEOUT_MS: u32 = 3_000;
const MAX_TASK_XML_BYTES: u64 = 1024 * 1024;

pub fn run(action: Action, logger: &Logger) -> Result<Status, Failure> {
    let outcome = Operation::acquire().and_then(|operation| operation.execute(action));
    autostart::logged(action, logger, || outcome)
}

pub struct Operation {
    sid: String,
    _lock: OperationLock,
}

impl Operation {
    pub fn acquire() -> Result<Self, Failure> {
        let sid = user_sid()?;
        // The task is shared by every logon session of the same account.
        let lock = OperationLock::acquire(&format!(r"Global\PowerTamer.Autostart.{sid}"), &sid)?;
        Ok(Self { sid, _lock: lock })
    }

    pub fn run(&self, action: Action, logger: &Logger) -> Result<Status, Failure> {
        autostart::logged(action, logger, || self.execute(action))
    }

    fn execute(&self, action: Action) -> Result<(Status, u32), Failure> {
        Task::new(&self.sid).execute(
            &Schtasks {
                system_dir: system_dir()?,
            },
            action,
            || {
                std::env::current_exe()
                    .map_err(|err| io_failure("current_exe", &err))?
                    .into_os_string()
                    .into_string()
                    .map_err(|_| Failure::os("current_exe_encoding", ERROR_INVALID_DATA))
            },
        )
    }
}

// Win32 mutex ownership is tied to the acquiring thread.
struct OperationLock(OwnedHandle, std::marker::PhantomData<*mut ()>);

#[derive(Default)]
struct LocalSecurityDescriptor(PSECURITY_DESCRIPTOR);

impl Drop for LocalSecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: The security APIs allocate these descriptors with LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

impl OperationLock {
    fn acquire(name: &str, sid: &str) -> Result<Self, Failure> {
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        let sddl: Vec<_> = format!("O:{sid}D:P(A;;GA;;;{sid})(A;;GA;;;SY)")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor = LocalSecurityDescriptor::default();
        // SAFETY: The SDDL is nul-terminated and descriptor is writable.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor.0,
                null_mut(),
            )
        } == 0
        {
            return Err(last_error("autostart_lock_security"));
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        // SAFETY: The attributes, descriptor and nul-terminated name live through the call.
        let (handle, error) = unsafe {
            SetLastError(0);
            let handle = CreateMutexW(&attributes, 0, name.as_ptr());
            (handle, GetLastError())
        };
        if handle.is_null() {
            return Err(Failure::os(BUSY_OR_BLOCKED, error));
        }
        // SAFETY: CreateMutexW returned an owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        if error == ERROR_ALREADY_EXISTS {
            Self::check_owner(&handle, &descriptor)?;
        }
        // SAFETY: The mutex handle is live. Never queue an older request behind a write.
        match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(handle, std::marker::PhantomData)),
            WAIT_TIMEOUT => Err(Failure::os(BUSY_OR_BLOCKED, ERROR_BUSY)),
            _ => Err(last_error(BUSY_OR_BLOCKED)),
        }
    }

    fn check_owner(
        handle: &OwnedHandle,
        expected: &LocalSecurityDescriptor,
    ) -> Result<(), Failure> {
        let mut descriptor = LocalSecurityDescriptor::default();
        let mut actual_owner = null_mut();
        let mut expected_owner = null_mut();
        let mut owner_defaulted = 0;
        // SAFETY: The handle and expected descriptor are live. Both owner pointers remain
        // valid within their respective descriptors.
        unsafe {
            let error = GetSecurityInfo(
                handle.as_raw_handle(),
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut actual_owner,
                null_mut(),
                null_mut(),
                null_mut(),
                &mut descriptor.0,
            );
            if error != 0 {
                return Err(Failure::os(BUSY_OR_BLOCKED, error));
            }
            if GetSecurityDescriptorOwner(expected.0, &mut expected_owner, &mut owner_defaulted)
                == 0
            {
                return Err(last_error(BUSY_OR_BLOCKED));
            }
            if actual_owner.is_null()
                || expected_owner.is_null()
                || EqualSid(actual_owner, expected_owner) == 0
            {
                return Err(Failure::os(BUSY_OR_BLOCKED, ERROR_ACCESS_DENIED));
            }
        }
        Ok(())
    }
}

impl Drop for OperationLock {
    fn drop(&mut self) {
        // SAFETY: The current thread owns this mutex and the handle is still live.
        unsafe { ReleaseMutex(self.0.as_raw_handle()) };
    }
}

struct Schtasks {
    system_dir: PathBuf,
}

impl Schtasks {
    fn pending_path() -> Result<PathBuf, Failure> {
        crate::paths::default_data_dir()
            .map(|dir| dir.join("autostart.pending"))
            .map_err(|_| Failure::os("autostart_data_dir_unavailable", ERROR_GEN_FAILURE))
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(self.system_dir.join(program));
        command
            .current_dir(&self.system_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

impl Scheduler for Schtasks {
    fn pending_mutation(&self) -> Result<Option<PendingRecord>, Failure> {
        let mut file = match File::open(Self::pending_path()?) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_failure("read_autostart_pending", &error)),
        };
        let mut text = String::new();
        file.read_to_string(&mut text)
            .map_err(|error| io_failure("read_autostart_pending", &error))?;
        let mutation = if text == "remove" {
            PendingMutation::Remove
        } else if let Some(id) = text.strip_prefix("create ").filter(|id| !id.is_empty()) {
            PendingMutation::Create(id.to_owned())
        } else {
            return Err(Failure::os("autostart_pending_invalid", ERROR_INVALID_DATA));
        };
        let recorded_at = file
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map_err(|error| io_failure("read_autostart_pending_time", &error))?;
        Ok(Some(PendingRecord {
            mutation,
            recorded_at,
        }))
    }

    fn scheduler_time(&self) -> SchedulerTime {
        let now = SystemTime::now();
        // SAFETY: GetTickCount64 takes no arguments and reports milliseconds since boot.
        let uptime = Duration::from_millis(unsafe { GetTickCount64() });
        SchedulerTime {
            now,
            boot: now.checked_sub(uptime),
        }
    }

    fn record_mutation(&self, action: Action) -> Result<PendingMutation, Failure> {
        let (pending, text) = match action {
            Action::On => {
                let mut id = GUID::default();
                // SAFETY: id is a writable GUID out-parameter.
                let hr = unsafe { CoCreateGuid(&mut id) };
                if hr < 0 {
                    return Err(Failure::os("autostart_mutation_id", hr as u32));
                }
                let tail = u64::from_be_bytes(id.data4);
                let id = format!(
                    "PowerTamer-{:08x}-{:04x}-{:04x}-{tail:016x}",
                    id.data1, id.data2, id.data3
                );
                let text = format!("create {id}");
                (PendingMutation::Create(id), text)
            }
            Action::Off => (PendingMutation::Remove, "remove".to_owned()),
            Action::Status => unreachable!("status does not mutate the task"),
        };
        // Record intent before spawning the client so it survives a timeout or process exit.
        let path = Self::pending_path()?;
        fs::create_dir_all(path.parent().expect("pending file has a parent"))
            .map_err(|error| io_failure("create_autostart_data_dir", &error))?;
        write_atomic_replace_file(&path, &temp_path_for(&path), text.as_bytes())
            .map_err(|error| io_failure("write_autostart_pending", &error))?;
        Ok(pending)
    }

    fn clear_mutation(&self) -> Result<(), Failure> {
        fs::remove_file(Self::pending_path()?)
            .map_err(|error| io_failure("clear_autostart_pending", &error))
    }

    fn note_uncertain_mutation(&self) -> Result<(), Failure> {
        // The write-ahead timestamp covers interruptions before we can record a timeout.
        // Refresh it on timeout so the grace period starts after the command stopped.
        File::options()
            .write(true)
            .open(Self::pending_path()?)
            .and_then(|file| file.set_modified(SystemTime::now()))
            .map_err(|error| io_failure("update_autostart_pending_time", &error))
    }

    fn query(&self, name: &str) -> Result<Option<String>, Failure> {
        // /XML can declare UTF-16 while writing the console code page to a pipe. Set UTF-8
        // inside a noninteractive child console to preserve every character in the path.
        // The only variable in this shell command is the fixed task name with a Win32-validated
        // numeric SID. No executable or temporary paths pass through cmd.exe.
        // The shell waits for a line on stdin before launching either child. Put it in
        // the job before sending the line so a timeout can kill the whole process tree.
        let query = format!(
            r#"set /p powertamer_ready= && .\chcp.com 65001>nul && .\schtasks.exe /Query /XML /HRESULT /TN "{name}""#
        );
        // A file lets us wait on the process handle without blocking on a full stdout pipe.
        let (_capture, mut output) = TaskTempFile::create("capture_task_xml")?;
        let code = run_command(
            self.command("cmd.exe")
                .args(["/D", "/V:OFF", "/C"])
                .raw_arg(query)
                .stdin(Stdio::piped())
                .stdout(
                    output
                        .try_clone()
                        .map_err(|err| io_failure("capture_task_xml", &err))?,
                ),
            "query_task",
            release_query,
        )?;
        match code {
            0 => {
                let mut bytes = Vec::new();
                output
                    .rewind()
                    .and_then(|()| output.take(MAX_TASK_XML_BYTES + 1).read_to_end(&mut bytes))
                    .map_err(|err| io_failure("read_task_xml", &err))?;
                if bytes.len() as u64 > MAX_TASK_XML_BYTES {
                    return Err(Failure::os("task_xml_too_large", ERROR_INVALID_DATA));
                }
                decode_xml(&bytes)
                    .map(Some)
                    .ok_or_else(|| Failure::schtasks("task_xml_encoding", code))
            }
            FILE_NOT_FOUND_HRESULT | PATH_NOT_FOUND_HRESULT => Ok(None),
            _ => Err(Failure::schtasks("query_task", code)),
        }
    }

    fn create_or_replace(&self, name: &str, xml: &str) -> Result<(), Failure> {
        let path = TaskTempFile::write(xml)?;
        let code = run_command(
            self.command("schtasks.exe")
                .args(["/Create", "/F", "/HRESULT", "/TN", name, "/XML"])
                .arg(&path.0),
            "create_task",
            |_| Ok(()),
        )?;
        if code == 0 {
            Ok(())
        } else {
            Err(Failure::schtasks("create_task", code))
        }
    }

    fn remove(&self, name: &str) -> Result<u32, Failure> {
        let code = run_command(
            self.command("schtasks.exe")
                .args(["/Delete", "/F", "/HRESULT", "/TN", name]),
            "delete_task",
            |_| Ok(()),
        )?;
        match code {
            0 | FILE_NOT_FOUND_HRESULT | PATH_NOT_FOUND_HRESULT => Ok(code),
            _ => Err(Failure::schtasks("delete_task", code)),
        }
    }

    fn account_sid(&self, account: &str) -> Option<String> {
        // [MS-TSCH] accepts `.\user` for a local account; LookupAccountNameW documents only the
        // bare name, which it looks up on the local computer first.
        let account = account.strip_prefix(r".\").unwrap_or(account);
        if account.is_empty() || account.contains('\0') {
            return None;
        }
        let name: Vec<u16> = account.encode_utf16().chain(std::iter::once(0)).collect();
        // A SID holds DWORD subauthorities, so keep the buffer DWORD-aligned.
        let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
        let mut sid_len = size_of_val(&sid) as u32;
        let mut domain = [0u16; 256];
        let mut domain_len = domain.len() as u32;
        let mut kind = 0;
        // SAFETY: The name is nul-terminated and every out-parameter is writable with the
        // capacity passed beside it. A null system name looks up the local computer first.
        let found = unsafe {
            LookupAccountNameW(
                std::ptr::null(),
                name.as_ptr(),
                sid.as_mut_ptr().cast(),
                &mut sid_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                &mut kind,
            )
        };
        if found == 0 {
            return None;
        }
        format_sid(sid.as_mut_ptr().cast(), "format_account_sid").ok()
    }
}

fn release_query(child: &mut Child) -> io::Result<()> {
    child
        .stdin
        .take()
        .expect("query shell has piped stdin")
        .write_all(b"ready\r\n")
}

fn run_command(
    command: &mut Command,
    stage: &'static str,
    start: impl FnOnce(&mut Child) -> io::Result<()>,
) -> Result<u32, Failure> {
    // SAFETY: An unnamed job with default security has no pointer arguments.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(last_error("create_scheduler_job"));
    }
    // SAFETY: CreateJobObjectW returned an owned handle.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: The information class, structure and size match, and the job handle is valid.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(last_error("configure_scheduler_job"));
    }
    let mut child = command.spawn().map_err(|err| io_failure(stage, &err))?;
    // SAFETY: Both handles are live. The query shell is still waiting on stdin.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        let failure = last_error("assign_scheduler_job");
        // A direct create/delete could already have exited before assignment. Its own
        // exit status still applies. A waiting shell cannot have launched the query.
        if let Ok(Some(status)) = child.try_wait() {
            return Ok(exit_code(status));
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err(failure.with_uncertain_outcome());
    }
    let outcome = start(&mut child)
        .map_err(|err| io_failure(stage, &err))
        .and_then(|()| {
            // SAFETY: The process handle stays open throughout the finite wait.
            match unsafe { WaitForSingleObject(child.as_raw_handle(), COMMAND_TIMEOUT_MS) } {
                WAIT_OBJECT_0 => child
                    .wait()
                    .map(exit_code)
                    .map_err(|err| io_failure(stage, &err).with_uncertain_outcome()),
                WAIT_TIMEOUT => Err(Failure::uncertain(stage, ERROR_TIMEOUT)),
                _ => Err(last_error(stage).with_uncertain_outcome()),
            }
        });
    if outcome.is_err() {
        // SAFETY: The job handle is still live. Closing it also requests termination.
        unsafe { TerminateJobObject(job.as_raw_handle(), ERROR_TIMEOUT) };
        drop(job);
        let _ = child.wait();
    }
    outcome
}

fn exit_code(status: std::process::ExitStatus) -> u32 {
    // Windows exits with a DWORD. Preserve the bits of HRESULTs with the high bit set.
    status.code().expect("Windows process DWORD exit code") as u32
}

fn decode_xml(bytes: &[u8]) -> Option<String> {
    let utf16 = bytes
        .strip_prefix(&[0xff, 0xfe])
        .or_else(|| bytes.starts_with(b"<\0").then_some(bytes));
    if let Some(bytes) = utf16 {
        let wide = bytes.as_chunks::<2>();
        if !wide.1.is_empty() {
            return None;
        }
        return String::from_utf16(
            &wide
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>(),
        )
        .ok();
    }
    String::from_utf8(
        bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf])
            .unwrap_or(bytes)
            .to_vec(),
    )
    .ok()
}

struct TaskTempFile(PathBuf);

impl TaskTempFile {
    fn create(stage: &'static str) -> Result<(Self, File), Failure> {
        static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir();
        loop {
            let count = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(
                "powertamer-task-{}-{count}.xml",
                std::process::id()
            ));
            match File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => return Ok((Self(path), file)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(io_failure(stage, &err)),
            }
        }
    }

    fn write(xml: &str) -> Result<Self, Failure> {
        let (path, mut file) = Self::create("create_task_xml")?;
        let bytes: Vec<_> = std::iter::once(0xfeff)
            .chain(xml.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        file.write_all(&bytes)
            .map_err(|err| io_failure("write_task_xml", &err))?;
        Ok(path)
    }
}

impl Drop for TaskTempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn io_failure(stage: &'static str, error: &io::Error) -> Failure {
    Failure::os(
        stage,
        error
            .raw_os_error()
            .map_or(ERROR_GEN_FAILURE, |code| code as u32),
    )
}

fn system_dir() -> Result<PathBuf, Failure> {
    let mut buf = [0; 260];
    // SAFETY: The buffer is writable and the capacity is given in UTF-16 code units.
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 {
        return Err(last_error("system_directory"));
    }
    if len >= buf.len() {
        return Err(Failure::os(
            "system_directory",
            windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER,
        ));
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])))
}

fn user_sid() -> Result<String, Failure> {
    // TokenUser returns the structure and its variable-length SID in one aligned buffer.
    #[repr(C)]
    struct TokenBuffer {
        user: TOKEN_USER,
        sid: [u8; SECURITY_MAX_SID_SIZE as usize],
    }
    let mut token = null_mut();
    // SAFETY: The pseudo-handle is valid and token points to a writable handle out-parameter.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(last_error("open_process_token"));
    }
    let mut buffer = TokenBuffer {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut written = 0;
    // SAFETY: The open query handle and aligned buffer match the TokenUser contract.
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            (&mut buffer as *mut TokenBuffer).cast(),
            size_of::<TokenBuffer>() as u32,
            &mut written,
        )
    };
    let failure = (result == 0).then(|| last_error("query_token_user"));
    // SAFETY: OpenProcessToken returned an owned handle, which is no longer needed.
    unsafe { CloseHandle(token) };
    if let Some(failure) = failure {
        return Err(failure);
    }

    format_sid(buffer.user.User.Sid, "format_user_sid")
}

fn format_sid(psid: PSID, stage: &'static str) -> Result<String, Failure> {
    let mut sid = null_mut();
    // SAFETY: The caller passes a valid SID in a live buffer and sid is writable.
    if unsafe { ConvertSidToStringSidW(psid, &mut sid) } == 0 {
        return Err(last_error(stage));
    }
    let mut len = 0;
    // SAFETY: The conversion returns a valid nul-terminated UTF-16 string.
    while unsafe { *sid.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: sid points to the owned allocation of at least len + 1 UTF-16 code units.
    let text = String::from_utf16(unsafe { std::slice::from_raw_parts(sid, len) });
    // SAFETY: ConvertSidToStringSidW requires its result to be freed with LocalFree.
    unsafe { LocalFree(sid.cast()) };
    let text = text.map_err(|_| Failure::os(stage, ERROR_INVALID_DATA))?;
    if !text.strip_prefix("S-").is_some_and(|parts| {
        parts
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }) {
        return Err(Failure::os(stage, ERROR_INVALID_DATA));
    }
    Ok(text)
}

fn last_error(stage: &'static str) -> Failure {
    // SAFETY: Reads the last error of the calling thread.
    Failure::os(stage, unsafe { GetLastError() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsHandle;

    #[test]
    fn resolves_the_current_account_name_to_the_token_sid() {
        let scheduler = Schtasks {
            system_dir: PathBuf::new(),
        };
        let account = format!(
            r"{}\{}",
            std::env::var("USERDOMAIN").unwrap(),
            std::env::var("USERNAME").unwrap()
        );
        assert_eq!(scheduler.account_sid(&account), Some(user_sid().unwrap()));
        assert_eq!(scheduler.account_sid(""), None);
        assert_eq!(scheduler.account_sid("a\0b"), None);
    }

    #[test]
    fn decodes_scheduler_output_using_bytes_even_when_the_declaration_says_utf16() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?><Task>Démarrage 🚀</Task>"#;
        let wide: Vec<_> = xml.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for bytes in [
            xml.as_bytes().to_vec(),
            [&[0xef, 0xbb, 0xbf], xml.as_bytes()].concat(),
            [&[0xff, 0xfe], wide.as_slice()].concat(),
            wide,
        ] {
            assert_eq!(decode_xml(&bytes).as_deref(), Some(xml));
        }
        assert_eq!(decode_xml(&[0xff, 0xfe, 0x3c]), None);
    }

    #[test]
    fn a_conflicting_autostart_operation_is_rejected_instead_of_queued() {
        let name = format!(r"Local\PowerTamer.Autostart.Test.{}", std::process::id());
        let sid = user_sid().unwrap();
        let attempt = || {
            let name = name.clone();
            let sid = sid.clone();
            std::thread::spawn(move || OperationLock::acquire(&name, &sid).map(drop))
                .join()
                .unwrap()
        };
        let enabling = OperationLock::acquire(&name, &sid).unwrap();
        assert_eq!(attempt(), Err(Failure::os(BUSY_OR_BLOCKED, ERROR_BUSY)));
        drop(enabling);

        let uninstalling = OperationLock::acquire(&name, &sid).unwrap();
        assert_eq!(attempt(), Err(Failure::os(BUSY_OR_BLOCKED, ERROR_BUSY)));
        drop(uninstalling);
        assert_eq!(attempt(), Ok(()));
    }

    #[test]
    fn a_foreign_object_at_the_autostart_lock_name_blocks_the_operation() {
        use windows_sys::Win32::Foundation::ERROR_INVALID_HANDLE;
        use windows_sys::Win32::System::Threading::CreateEventW;

        let name = format!(
            r"Local\PowerTamer.Autostart.Test.Event.{}",
            std::process::id()
        );
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: The nul-terminated name stays live throughout the call.
        let event = unsafe { CreateEventW(null_mut(), 0, 0, wide.as_ptr()) };
        assert!(!event.is_null());
        // SAFETY: CreateEventW returned an owned handle. Keep the name occupied.
        let _event = unsafe { OwnedHandle::from_raw_handle(event) };
        assert_eq!(
            OperationLock::acquire(&name, &user_sid().unwrap()).map(drop),
            Err(Failure::os(BUSY_OR_BLOCKED, ERROR_INVALID_HANDLE))
        );
    }

    #[test]
    fn gated_query_shell_captures_output_after_being_released() {
        let scheduler = Schtasks {
            system_dir: system_dir().unwrap(),
        };
        let (_capture, mut output) = TaskTempFile::create("test_capture").unwrap();
        let code = run_command(
            scheduler
                .command("cmd.exe")
                .args(["/D", "/V:OFF", "/C"])
                .raw_arg("set /p powertamer_ready= && echo query response")
                .stdin(Stdio::piped())
                .stdout(output.try_clone().unwrap()),
            "test_query",
            release_query,
        );
        assert_eq!(code, Ok(0));
        output.rewind().unwrap();
        let mut response = String::new();
        output.read_to_string(&mut response).unwrap();
        assert_eq!(response.trim(), "query response");
    }

    #[test]
    fn scheduler_deadline_kills_and_reaps_the_child() {
        let scheduler = Schtasks {
            system_dir: system_dir().unwrap(),
        };
        let mut blocked_child = None;
        let result = run_command(
            scheduler
                .command("cmd.exe")
                .args(["/D", "/V:OFF", "/C"])
                .raw_arg("set /p powertamer_ready=")
                .stdin(Stdio::piped()),
            "test_query",
            |child| {
                // Keep the input pipe open without sending the line the shell is waiting for.
                blocked_child = Some((child.as_handle().try_clone_to_owned()?, child.stdin.take()));
                Ok(())
            },
        );
        assert_eq!(result, Err(Failure::uncertain("test_query", ERROR_TIMEOUT)));
        let (process, _stdin) = blocked_child.unwrap();
        // SAFETY: The duplicated process handle is live and the wait is nonblocking.
        assert_eq!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
    }
}
