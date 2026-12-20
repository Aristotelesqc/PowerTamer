//! The private, one-shot --request channel (ADR 0035 §§3–4).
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
    HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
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

fn launch(core: &Path, mut handles: [HANDLE; 3]) -> Result<OwnedHandle, Error> {
    if !core.is_absolute()
        || !core
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("powertamer.exe"))
    {
        return Err(Error::Failed);
    }
    let image = wide(core.as_os_str())?;
    let directory = wide(core.parent().ok_or(Error::Failed)?.as_os_str())?;
    let build = identity("powertamer");
    if build.contains(['"', '\\', '\0']) {
        return Err(Error::Failed);
    }
    let mut command = OsString::from("\"");
    command.push(core);
    command.push(format!("\" --request --client-build \"{build}\""));
    let mut command: Vec<_> = command.encode_wide().chain([0]).collect();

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
    // SAFETY: CreateProcessW transferred these two handles to us on success.
    unsafe {
        drop(OwnedHandle::from_raw_handle(info.hThread));
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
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
