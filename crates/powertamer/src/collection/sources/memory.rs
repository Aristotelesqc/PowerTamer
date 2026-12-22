//! Memory and system counts (ADR 0037 §1, #399) from `GlobalMemoryStatusEx` and
//! `GetPerformanceInfo`, read once per sample. A value that a call does not give, or that
//! overflows, is `None` (reported unavailable), never zero.
//!
//! Names follow Windows: `commit_charge` is the system commit charge (not the page file's size),
//! and `system_cache` is `PERFORMANCE_INFORMATION::SystemCache` as Microsoft defines it (the
//! standby list plus the system working set), which is not the same as Task Manager's Cached.

/// `MEMORYSTATUSEX` values, in bytes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RawMemoryStatus {
    pub total_physical: u64,
    pub available_physical: u64,
    /// `ullTotalPageFile`: the current commit limit.
    pub total_page_file: u64,
    /// `ullAvailPageFile`: what can still be committed.
    pub available_page_file: u64,
}

/// `PERFORMANCE_INFORMATION` values: memory fields in pages, `page_size` in bytes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RawPerformance {
    pub commit_total: u64,
    pub commit_limit: u64,
    pub physical_total: u64,
    pub physical_available: u64,
    pub system_cache: u64,
    pub kernel_paged: u64,
    pub kernel_nonpaged: u64,
    pub page_size: u64,
    pub handles: u32,
    pub processes: u32,
    pub threads: u32,
}

/// One reading, in bytes and counts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Memory {
    pub physical_total: Option<u64>,
    pub physical_available: Option<u64>,
    pub physical_in_use: Option<u64>,
    pub commit_charge: Option<u64>,
    pub commit_limit: Option<u64>,
    pub system_cache: Option<u64>,
    pub paged_pool: Option<u64>,
    pub nonpaged_pool: Option<u64>,
    pub processes: Option<u32>,
    pub threads: Option<u32>,
    pub handles: Option<u32>,
}

impl Memory {
    /// Combines whichever calls succeeded. Physical memory prefers `GlobalMemoryStatusEx`
    /// (bytes); commit prefers `GetPerformanceInfo` and falls back to the page-file fields.
    pub fn combine(status: Option<RawMemoryStatus>, perf: Option<RawPerformance>) -> Self {
        let pages = |count: u64| -> Option<u64> {
            let perf = perf?;
            if perf.page_size == 0 {
                return None;
            }
            count.checked_mul(perf.page_size)
        };
        let physical_total = status
            .map(|s| s.total_physical)
            .filter(|&total| total > 0)
            .or_else(|| perf.and_then(|p| pages(p.physical_total)));
        let physical_available = status
            .map(|s| s.available_physical)
            .or_else(|| perf.and_then(|p| pages(p.physical_available)));
        let physical_in_use = physical_total
            .zip(physical_available)
            .and_then(|(total, available)| total.checked_sub(available));
        let commit_limit = perf
            .and_then(|p| pages(p.commit_limit))
            .or_else(|| status.map(|s| s.total_page_file).filter(|&limit| limit > 0));
        let commit_charge = perf
            .and_then(|p| pages(p.commit_total))
            .or_else(|| status.and_then(|s| s.total_page_file.checked_sub(s.available_page_file)));
        Self {
            physical_total,
            physical_available,
            physical_in_use,
            commit_charge,
            commit_limit,
            system_cache: perf.and_then(|p| pages(p.system_cache)),
            paged_pool: perf.and_then(|p| pages(p.kernel_paged)),
            nonpaged_pool: perf.and_then(|p| pages(p.kernel_nonpaged)),
            processes: perf.map(|p| p.processes),
            threads: perf.map(|p| p.threads),
            handles: perf.map(|p| p.handles),
        }
    }
}

/// Windows readers; the parsers above are platform-neutral.
#[cfg(windows)]
pub mod native {
    use super::{Memory, RawMemoryStatus, RawPerformance};
    use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    pub(super) fn status() -> Option<RawMemoryStatus> {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is a valid MEMORYSTATUSEX with `dwLength` set.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return None;
        }
        Some(RawMemoryStatus {
            total_physical: status.ullTotalPhys,
            available_physical: status.ullAvailPhys,
            total_page_file: status.ullTotalPageFile,
            available_page_file: status.ullAvailPageFile,
        })
    }

    pub(super) fn performance() -> Option<RawPerformance> {
        let mut info = PERFORMANCE_INFORMATION::default();
        let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
        // SAFETY: `info` is a writable PERFORMANCE_INFORMATION of `size` bytes.
        if unsafe { GetPerformanceInfo(&mut info, size) } == 0 {
            return None;
        }
        Some(RawPerformance {
            commit_total: info.CommitTotal as u64,
            commit_limit: info.CommitLimit as u64,
            physical_total: info.PhysicalTotal as u64,
            physical_available: info.PhysicalAvailable as u64,
            system_cache: info.SystemCache as u64,
            kernel_paged: info.KernelPaged as u64,
            kernel_nonpaged: info.KernelNonpaged as u64,
            page_size: info.PageSize as u64,
            handles: info.HandleCount,
            processes: info.ProcessCount,
            threads: info.ThreadCount,
        })
    }

    /// One point read. Runs on a collection worker, never on the message loop.
    pub fn read() -> Memory {
        Memory::combine(status(), performance())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Windows CI: totals agree with `GlobalMemoryStatusEx`, counts are present.
        #[test]
        fn reads_this_machine() {
            let raw = status().expect("GlobalMemoryStatusEx");
            let memory = read();
            assert_eq!(memory.physical_total, Some(raw.total_physical));
            let perf = performance().expect("GetPerformanceInfo");
            let from_pages = perf.physical_total * perf.page_size;
            // Same memory counted two ways: within one page of each other.
            assert!(from_pages.abs_diff(raw.total_physical) <= perf.page_size);
            assert!(memory.commit_charge.is_some() && memory.commit_limit.is_some());
            assert!(memory.processes.unwrap_or(0) > 0 && memory.threads.unwrap_or(0) > 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perf() -> RawPerformance {
        RawPerformance {
            commit_total: 3_000,
            commit_limit: 10_000,
            physical_total: 8_000,
            physical_available: 2_000,
            system_cache: 1_500,
            kernel_paged: 100,
            kernel_nonpaged: 50,
            page_size: 4096,
            handles: 90_000,
            processes: 250,
            threads: 3_000,
        }
    }

    fn status() -> RawMemoryStatus {
        RawMemoryStatus {
            total_physical: 8_000 * 4096,
            available_physical: 2_000 * 4096,
            total_page_file: 10_000 * 4096,
            available_page_file: 7_000 * 4096,
        }
    }

    #[test]
    fn pages_become_bytes_in_u64() {
        let memory = Memory::combine(Some(status()), Some(perf()));
        assert_eq!(memory.physical_in_use, Some(6_000 * 4096));
        assert_eq!(memory.commit_charge, Some(3_000 * 4096));
        assert_eq!(memory.commit_limit, Some(10_000 * 4096));
        assert_eq!(memory.system_cache, Some(1_500 * 4096));
        assert_eq!(memory.paged_pool, Some(100 * 4096));
        assert_eq!(memory.processes, Some(250));
    }

    #[test]
    fn failed_call_gives_unavailable_not_zero() {
        let memory = Memory::combine(Some(status()), None);
        assert_eq!(memory.system_cache, None);
        assert_eq!(memory.processes, None);
        assert_eq!(memory.handles, None);
        // Commit falls back to the page-file fields of GlobalMemoryStatusEx.
        assert_eq!(memory.commit_charge, Some(3_000 * 4096));
        let memory = Memory::combine(None, None);
        assert_eq!(memory, Memory::default());
        assert!(memory.physical_total.is_none());
    }

    #[test]
    fn physical_memory_falls_back_to_pages() {
        let memory = Memory::combine(None, Some(perf()));
        assert_eq!(memory.physical_total, Some(8_000 * 4096));
        assert_eq!(memory.physical_in_use, Some(6_000 * 4096));
    }

    #[test]
    fn overflow_and_zero_page_size_are_unavailable() {
        let huge = RawPerformance {
            system_cache: u64::MAX / 2,
            ..perf()
        };
        assert_eq!(Memory::combine(None, Some(huge)).system_cache, None);
        let no_page = RawPerformance {
            page_size: 0,
            ..perf()
        };
        let memory = Memory::combine(None, Some(no_page));
        assert_eq!(memory.commit_charge, None);
        assert_eq!(memory.physical_total, None);
        // Counts do not depend on the page size.
        assert_eq!(memory.threads, Some(3_000));
    }

    #[test]
    fn available_above_total_is_not_a_negative_use() {
        let odd = RawMemoryStatus {
            available_physical: status().total_physical + 1,
            ..status()
        };
        assert_eq!(Memory::combine(Some(odd), None).physical_in_use, None);
    }
}
