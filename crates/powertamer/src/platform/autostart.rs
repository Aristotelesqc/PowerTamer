//! The Windows Task Scheduler adapter. Calls run with the process's existing token.

use crate::autostart::{self, Action, Failure, Scheduler, Status, Task};
use crate::log::Logger;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_GEN_FAILURE, ERROR_INVALID_DATA, GetLastError, LocalFree,
};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken,
};

const FILE_NOT_FOUND_HRESULT: u32 = 0x8007_0002;
const PATH_NOT_FOUND_HRESULT: u32 = 0x8007_0003;

pub fn run(action: Action, logger: &Logger) -> Result<Status, Failure> {
    autostart::logged(action, logger, || {
        let sid = user_sid()?;
        Task::new(&sid).execute(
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
    })
}

struct Schtasks {
    system_dir: PathBuf,
}

impl Schtasks {
    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(self.system_dir.join(program));
        command
            .current_dir(&self.system_dir)
            .creation_flags(CREATE_NO_WINDOW);
        command
    }
}

impl Scheduler for Schtasks {
    fn query(&self, name: &str) -> Result<Option<String>, Failure> {
        // /XML can declare UTF-16 while writing the console code page to a pipe. Set UTF-8
        // inside a noninteractive child console to preserve every character in the path.
        // The only variable in this shell command is the fixed task name with a Win32-validated
        // numeric SID. No executable or temporary paths pass through cmd.exe.
        let query =
            format!(r#".\chcp.com 65001>nul && .\schtasks.exe /Query /XML /HRESULT /TN "{name}""#);
        let (output, code) = run_command(
            self.command("cmd.exe")
                .args(["/D", "/V:OFF", "/C"])
                .raw_arg(query),
            "query_task",
        )?;
        match code {
            0 => decode_xml(&output.stdout)
                .map(Some)
                .ok_or_else(|| Failure::schtasks("task_xml_encoding", code)),
            FILE_NOT_FOUND_HRESULT | PATH_NOT_FOUND_HRESULT => Ok(None),
            _ => Err(Failure::schtasks("query_task", code)),
        }
    }

    fn create_or_replace(&self, name: &str, xml: &str) -> Result<(), Failure> {
        let path = TaskXmlFile::write(xml)?;
        let (_, code) = run_command(
            self.command("schtasks.exe")
                .args(["/Create", "/F", "/HRESULT", "/TN", name, "/XML"])
                .arg(&path.0),
            "create_task",
        )?;
        if code == 0 {
            Ok(())
        } else {
            Err(Failure::schtasks("create_task", code))
        }
    }

    fn remove(&self, name: &str) -> Result<u32, Failure> {
        let (_, code) = run_command(
            self.command("schtasks.exe")
                .args(["/Delete", "/F", "/HRESULT", "/TN", name]),
            "delete_task",
        )?;
        match code {
            0 | FILE_NOT_FOUND_HRESULT | PATH_NOT_FOUND_HRESULT => Ok(code),
            _ => Err(Failure::schtasks("delete_task", code)),
        }
    }
}

fn run_command(command: &mut Command, stage: &'static str) -> Result<(Output, u32), Failure> {
    let output = command.output().map_err(|err| io_failure(stage, &err))?;
    // Windows exits with a DWORD. Preserve the bits of HRESULTs with the high bit set.
    let code = output
        .status
        .code()
        .expect("Windows process DWORD exit code") as u32;
    Ok((output, code))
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

struct TaskXmlFile(PathBuf);

impl TaskXmlFile {
    fn write(xml: &str) -> Result<Self, Failure> {
        static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir();
        let (path, mut file) = loop {
            let count = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(
                "powertamer-task-{}-{count}.xml",
                std::process::id()
            ));
            match File::create_new(&path) {
                Ok(file) => break (Self(path), file),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(io_failure("create_task_xml", &err)),
            }
        };
        let bytes: Vec<_> = std::iter::once(0xfeff)
            .chain(xml.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        file.write_all(&bytes)
            .map_err(|err| io_failure("write_task_xml", &err))?;
        Ok(path)
    }
}

impl Drop for TaskXmlFile {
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

    let mut sid = null_mut();
    // SAFETY: TokenUser supplied a valid SID within the live buffer and sid is writable.
    if unsafe { ConvertSidToStringSidW(buffer.user.User.Sid, &mut sid) } == 0 {
        return Err(last_error("format_user_sid"));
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
    let text = text.map_err(|_| Failure::os("format_user_sid", ERROR_INVALID_DATA))?;
    if !text.strip_prefix("S-").is_some_and(|parts| {
        parts
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }) {
        return Err(Failure::os("format_user_sid", ERROR_INVALID_DATA));
    }
    Ok(text)
}

fn last_error(stage: &'static str) -> Failure {
    // SAFETY: Reads the last error of the calling thread.
    Failure::os(stage, unsafe { GetLastError() })
}

#[cfg(test)]
mod tests {
    use super::decode_xml;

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
}
