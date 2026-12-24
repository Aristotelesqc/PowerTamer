//! Ends the build tools with `pt-build`. A caller that gives up kills only the process it started;
//! Cargo and Node.js would then go on writing in the cache without its lock.

use crate::Result;

/// Puts this process, and every process it starts from now on, in a job that Windows ends when this
/// process ends, however that happens.
#[cfg(windows)]
pub(crate) fn end_children_with_this_process() -> Result<()> {
    use std::ptr::null;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the job has no name and default security; `limits` is the structure this class takes.
    // The handle is not inherited and stays open on purpose: Windows closes it with this process.
    let ready = unsafe {
        let job = CreateJobObjectW(null(), null());
        !job.is_null()
            && SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0
            && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
    };
    if ready {
        Ok(())
    } else {
        let error = std::io::Error::last_os_error();
        Err(format!("the build could not be tied to pt-build: {error}"))
    }
}

#[cfg(not(windows))]
pub(crate) fn end_children_with_this_process() -> Result<()> {
    Ok(())
}
