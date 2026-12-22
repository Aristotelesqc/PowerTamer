//! Processor topology (ADR 0037 §1, #399): processor groups, packages, cores, logical
//! processors, efficiency classes and caches, from `GetLogicalProcessorInformationEx` and
//! `GetSystemCpuSetInformation`. Read once and after invalidation by the caller; never
//! hardcoded (spec principle 7).
//!
//! The parsers walk each record by its own `Size` field and reject a zero size or a record that
//! runs past the buffer, so a malformed buffer ends in an error, never in a loop or a panic.

use std::collections::BTreeSet;

use super::bytes::{u8_at, u16_at, u32_at, u64_at};

// `LOGICAL_PROCESSOR_RELATIONSHIP` values.
const RELATION_PROCESSOR_CORE: u32 = 0;
const RELATION_CACHE: u32 = 2;
const RELATION_PROCESSOR_PACKAGE: u32 = 3;
const RELATION_GROUP: u32 = 4;

// The offsets below assume a 64-bit `KAFFINITY` (x64 and ARM64); a 32-bit build would parse
// garbage, so it does not compile.
const _: () = assert!(
    usize::BITS == 64,
    "record offsets assume a 64-bit KAFFINITY"
);

// Offsets in `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` (x64): the relationship union starts at 8.
const HEADER: usize = 8;
// `PROCESSOR_RELATIONSHIP`.
const PROC_FLAGS: usize = HEADER;
const PROC_EFFICIENCY: usize = HEADER + 1;
const PROC_GROUP_COUNT: usize = HEADER + 22;
const PROC_GROUP_MASKS: usize = HEADER + 24;
// `GROUP_AFFINITY`: `Mask` (8 bytes), `Group` (2), `Reserved[3]` (6).
const AFFINITY_SIZE: usize = 16;
const AFFINITY_GROUP: usize = 8;
// `CACHE_RELATIONSHIP`. Before Windows 11, `GroupCount` was reserved (0) and one mask followed.
const CACHE_LEVEL: usize = HEADER;
const CACHE_LINE: usize = HEADER + 2;
const CACHE_SIZE: usize = HEADER + 4;
const CACHE_TYPE: usize = HEADER + 8;
const CACHE_GROUP_COUNT: usize = HEADER + 30;
const CACHE_GROUP_MASKS: usize = HEADER + 32;
// `GROUP_RELATIONSHIP` and `PROCESSOR_GROUP_INFO` (48 bytes each).
const GROUP_ACTIVE_COUNT: usize = HEADER + 2;
const GROUP_INFO: usize = HEADER + 24;
const GROUP_INFO_SIZE: usize = 48;
const GROUP_INFO_MAX: usize = 0;
const GROUP_INFO_ACTIVE: usize = 1;
const GROUP_INFO_MASK: usize = 40;

const LTP_PC_SMT: u8 = 1;

// `SYSTEM_CPU_SET_INFORMATION` (x64): `Size`, `Type`, then the `CpuSet` member at 8.
const CPU_SET_INFORMATION: u32 = 0;
const SET_ID: usize = 8;
const SET_GROUP: usize = 12;
const SET_INDEX: usize = 14;
const SET_CORE: usize = 15;
const SET_LAST_LEVEL_CACHE: usize = 16;
const SET_NUMA_NODE: usize = 17;
const SET_EFFICIENCY: usize = 18;
const SET_FLAGS: usize = 19;
const SET_MIN_SIZE: usize = 20;
const SET_PARKED: u8 = 1;
const SET_ALLOCATED: u8 = 1 << 1;
const SET_REAL_TIME: u8 = 1 << 3;

/// One logical processor, addressed as Windows does: processor group and number in the group.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LogicalProcessor {
    pub group: u16,
    pub number: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessorGroup {
    pub number: u16,
    pub maximum: u8,
    pub active: u8,
    pub active_mask: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub logical: Vec<LogicalProcessor>,
}

/// A physical core. A higher `efficiency_class` means a more performant core (Microsoft's
/// definition); every core has class 0 on a symmetric processor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Core {
    pub package: usize,
    pub efficiency_class: u8,
    pub smt: bool,
    pub logical: Vec<LogicalProcessor>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CacheKind {
    Unified,
    Instruction,
    Data,
    Trace,
    Other(u32),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cache {
    pub level: u8,
    pub kind: CacheKind,
    pub size_bytes: u32,
    pub line_bytes: u16,
    pub logical: Vec<LogicalProcessor>,
}

/// One CPU set: the scheduler's view of a logical processor. `parked` is read again at each
/// sample by the parking source (#398); here it is the value at the time of the read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CpuSet {
    pub id: u32,
    pub processor: LogicalProcessor,
    /// Group-relative, as Windows reports it; it need not equal any processor's index.
    pub core_index: u8,
    pub last_level_cache_index: u8,
    pub numa_node_index: u8,
    pub efficiency_class: u8,
    pub parked: bool,
    pub allocated: bool,
    pub real_time: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Topology {
    pub groups: Vec<ProcessorGroup>,
    pub packages: Vec<Package>,
    pub cores: Vec<Core>,
    pub caches: Vec<Cache>,
    /// Empty when the CPU sets were not read.
    pub cpu_sets: Vec<CpuSet>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TopologyError {
    /// A record runs past the end of the buffer, or is too short for its kind.
    Truncated { offset: usize },
    /// A record declares a size of zero (or smaller than its header).
    ZeroSize { offset: usize },
    /// No processor group record.
    MissingGroups,
    /// The records disagree; the topology is incomplete and must not be used.
    Inconsistent(&'static str),
}

impl Topology {
    pub fn logical_processor_count(&self) -> usize {
        self.cores.iter().map(|core| core.logical.len()).sum()
    }

    /// Every active logical processor, in group and number order.
    pub fn logical_processors(&self) -> impl Iterator<Item = LogicalProcessor> + '_ {
        self.groups
            .iter()
            .flat_map(|group| mask_members(group.number, group.active_mask))
    }

    /// The core that holds `processor`, if any.
    pub fn core_of(&self, processor: LogicalProcessor) -> Option<usize> {
        self.cores
            .iter()
            .position(|core| core.logical.contains(&processor))
    }

    /// Checks the CPU sets against the processor groups and keeps them. Every active logical
    /// processor has exactly one CPU set, and no CPU set names another processor.
    pub fn attach_cpu_sets(&mut self, mut sets: Vec<CpuSet>) -> Result<(), TopologyError> {
        let expected: BTreeSet<_> = self.logical_processors().collect();
        let mut seen = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for set in &sets {
            if !ids.insert(set.id) {
                return Err(TopologyError::Inconsistent("two CPU sets share an id"));
            }
            if !expected.contains(&set.processor) {
                return Err(TopologyError::Inconsistent(
                    "a CPU set names an inactive processor",
                ));
            }
            if !seen.insert(set.processor) {
                return Err(TopologyError::Inconsistent(
                    "two CPU sets name the same processor",
                ));
            }
        }
        if seen != expected {
            return Err(TopologyError::Inconsistent(
                "the CPU sets do not cover every processor",
            ));
        }
        sets.sort_by_key(|set| set.processor);
        self.cpu_sets = sets;
        Ok(())
    }
}

fn mask_members(group: u16, mask: u64) -> impl Iterator<Item = LogicalProcessor> {
    (0u8..64)
        .filter(move |bit| mask & (1u64 << bit) != 0)
        .map(move |number| LogicalProcessor { group, number })
}

/// Iterates over `(offset, record)` pairs, each record sliced by its own `Size`.
fn records(
    buf: &[u8],
    min_size: usize,
) -> impl Iterator<Item = Result<(usize, &[u8]), TopologyError>> {
    let mut offset = 0usize;
    let mut failed = false;
    std::iter::from_fn(move || {
        if failed || offset >= buf.len() {
            return None;
        }
        let result = (|| {
            let size = u32_at(buf, offset + 4).ok_or(TopologyError::Truncated { offset })? as usize;
            if size < min_size {
                return Err(TopologyError::ZeroSize { offset });
            }
            let end = offset
                .checked_add(size)
                .filter(|&end| end <= buf.len())
                .ok_or(TopologyError::Truncated { offset })?;
            Ok((offset, &buf[offset..end]))
        })();
        match result {
            Ok((start, record)) => {
                offset = start + record.len();
                Some(Ok((start, record)))
            }
            Err(error) => {
                failed = true;
                Some(Err(error))
            }
        }
    })
}

/// What a record's `GroupCount` may be.
#[derive(Clone, Copy)]
enum Masks {
    /// A core lies in exactly one group (`PROCESSOR_RELATIONSHIP`).
    Core,
    /// A package has at least one group and may span several.
    Package,
    /// A cache record from before Windows 11 has a reserved (zero) count and one mask.
    Cache,
}

fn affinities(
    record: &[u8],
    count_at: usize,
    masks_at: usize,
    offset: usize,
    kind: Masks,
) -> Result<Vec<LogicalProcessor>, TopologyError> {
    let raw = u16_at(record, count_at).ok_or(TopologyError::Truncated { offset })?;
    let count = match (kind, raw) {
        (Masks::Cache, 0) => 1,
        (Masks::Core, 1) | (Masks::Package | Masks::Cache, 1..) => usize::from(raw),
        (Masks::Core, _) => {
            return Err(TopologyError::Inconsistent(
                "a core record without exactly one group",
            ));
        }
        (Masks::Package, 0) => {
            return Err(TopologyError::Inconsistent(
                "a package record without a group",
            ));
        }
    };
    // The whole declared array must lie inside the record, padding included.
    let end = count
        .checked_mul(AFFINITY_SIZE)
        .and_then(|size| masks_at.checked_add(size))
        .ok_or(TopologyError::Truncated { offset })?;
    if record.len() < end {
        return Err(TopologyError::Truncated { offset });
    }
    let mut members = Vec::new();
    for index in 0..count {
        let at = masks_at + index * AFFINITY_SIZE;
        let mask = u64_at(record, at).ok_or(TopologyError::Truncated { offset })?;
        let group =
            u16_at(record, at + AFFINITY_GROUP).ok_or(TopologyError::Truncated { offset })?;
        members.extend(mask_members(group, mask));
    }
    let unique: BTreeSet<_> = members.iter().collect();
    if unique.len() != members.len() {
        return Err(TopologyError::Inconsistent(
            "a record names a processor twice",
        ));
    }
    Ok(members)
}

/// Parses a `GetLogicalProcessorInformationEx(RelationAll)` buffer.
pub fn parse_logical_processor_information(buf: &[u8]) -> Result<Topology, TopologyError> {
    let mut groups = None;
    let mut cores = Vec::new();
    let mut packages = Vec::new();
    let mut caches = Vec::new();

    for item in records(buf, HEADER) {
        let (offset, record) = item?;
        let truncated = TopologyError::Truncated { offset };
        let relationship = u32_at(record, 0).ok_or(truncated)?;
        match relationship {
            RELATION_PROCESSOR_CORE => {
                let flags = u8_at(record, PROC_FLAGS).ok_or(truncated)?;
                let efficiency_class = u8_at(record, PROC_EFFICIENCY).ok_or(truncated)?;
                let logical = affinities(
                    record,
                    PROC_GROUP_COUNT,
                    PROC_GROUP_MASKS,
                    offset,
                    Masks::Core,
                )?;
                cores.push((flags & LTP_PC_SMT != 0, efficiency_class, logical));
            }
            RELATION_PROCESSOR_PACKAGE => {
                packages.push(affinities(
                    record,
                    PROC_GROUP_COUNT,
                    PROC_GROUP_MASKS,
                    offset,
                    Masks::Package,
                )?);
            }
            RELATION_CACHE => {
                let kind = match u32_at(record, CACHE_TYPE).ok_or(truncated)? {
                    0 => CacheKind::Unified,
                    1 => CacheKind::Instruction,
                    2 => CacheKind::Data,
                    3 => CacheKind::Trace,
                    other => CacheKind::Other(other),
                };
                caches.push(Cache {
                    level: u8_at(record, CACHE_LEVEL).ok_or(truncated)?,
                    kind,
                    size_bytes: u32_at(record, CACHE_SIZE).ok_or(truncated)?,
                    line_bytes: u16_at(record, CACHE_LINE).ok_or(truncated)?,
                    logical: affinities(
                        record,
                        CACHE_GROUP_COUNT,
                        CACHE_GROUP_MASKS,
                        offset,
                        Masks::Cache,
                    )?,
                });
            }
            RELATION_GROUP => {
                let active = u16_at(record, GROUP_ACTIVE_COUNT).ok_or(truncated)?;
                let mut list = Vec::new();
                for number in 0..active {
                    let at = GROUP_INFO + usize::from(number) * GROUP_INFO_SIZE;
                    list.push(ProcessorGroup {
                        number,
                        maximum: u8_at(record, at + GROUP_INFO_MAX).ok_or(truncated)?,
                        active: u8_at(record, at + GROUP_INFO_ACTIVE).ok_or(truncated)?,
                        active_mask: u64_at(record, at + GROUP_INFO_MASK).ok_or(truncated)?,
                    });
                }
                if groups.replace(list).is_some() {
                    return Err(TopologyError::Inconsistent("two processor group records"));
                }
            }
            // NUMA nodes, dies and modules are not part of the first signal set.
            _ => {}
        }
    }

    let groups = groups.ok_or(TopologyError::MissingGroups)?;
    for group in &groups {
        if group.active > group.maximum || group.maximum > 64 {
            return Err(TopologyError::Inconsistent(
                "a group's active count exceeds its maximum",
            ));
        }
        if group.active_mask.count_ones() != u32::from(group.active) {
            return Err(TopologyError::Inconsistent(
                "a group's active count differs from its mask",
            ));
        }
    }
    let expected: BTreeSet<_> = groups
        .iter()
        .flat_map(|group| mask_members(group.number, group.active_mask))
        .collect();
    if expected.is_empty() {
        return Err(TopologyError::Inconsistent("no active logical processor"));
    }

    let packages: Vec<Package> = packages
        .into_iter()
        .map(|mut logical| {
            logical.sort();
            Package { logical }
        })
        .collect();
    check_partition(
        packages.iter().map(|p| &p.logical),
        &expected,
        (
            "packages do not partition the processors",
            "packages do not cover every processor",
        ),
    )?;

    let mut built = Vec::with_capacity(cores.len());
    for (smt, efficiency_class, mut logical) in cores {
        logical.sort();
        let first = *logical.first().ok_or(TopologyError::Inconsistent(
            "a core without a logical processor",
        ))?;
        let package = packages
            .iter()
            .position(|p| p.logical.contains(&first))
            .ok_or(TopologyError::Inconsistent("a core outside every package"))?;
        if logical
            .iter()
            .any(|lp| !packages[package].logical.contains(lp))
        {
            return Err(TopologyError::Inconsistent("a core spans two packages"));
        }
        built.push(Core {
            package,
            efficiency_class,
            smt,
            logical,
        });
    }
    check_partition(
        built.iter().map(|c| &c.logical),
        &expected,
        (
            "cores do not partition the processors",
            "cores do not cover every processor",
        ),
    )?;
    built.sort_by_key(|core| core.logical[0]);

    for cache in &mut caches {
        cache.logical.sort();
        if cache.logical.iter().any(|lp| !expected.contains(lp)) {
            return Err(TopologyError::Inconsistent(
                "a cache names an inactive processor",
            ));
        }
    }

    Ok(Topology {
        groups,
        packages,
        cores: built,
        caches,
        cpu_sets: Vec::new(),
    })
}

/// Every expected logical processor appears in exactly one part, and no part names another.
fn check_partition<'a>(
    parts: impl Iterator<Item = &'a Vec<LogicalProcessor>>,
    expected: &BTreeSet<LogicalProcessor>,
    (overlap, gap): (&'static str, &'static str),
) -> Result<(), TopologyError> {
    let mut seen = BTreeSet::new();
    for part in parts {
        for lp in part {
            if !expected.contains(lp) || !seen.insert(*lp) {
                return Err(TopologyError::Inconsistent(overlap));
            }
        }
    }
    if &seen != expected {
        return Err(TopologyError::Inconsistent(gap));
    }
    Ok(())
}

/// Parses a `GetSystemCpuSetInformation` buffer. Records of another type are skipped.
pub fn parse_cpu_sets(buf: &[u8]) -> Result<Vec<CpuSet>, TopologyError> {
    let mut sets = Vec::new();
    for item in records_sized_first(buf) {
        let (offset, record) = item?;
        let truncated = TopologyError::Truncated { offset };
        if u32_at(record, 4).ok_or(truncated)? != CPU_SET_INFORMATION {
            continue;
        }
        if record.len() < SET_MIN_SIZE {
            return Err(truncated);
        }
        let flags = u8_at(record, SET_FLAGS).ok_or(truncated)?;
        sets.push(CpuSet {
            id: u32_at(record, SET_ID).ok_or(truncated)?,
            processor: LogicalProcessor {
                group: u16_at(record, SET_GROUP).ok_or(truncated)?,
                number: u8_at(record, SET_INDEX).ok_or(truncated)?,
            },
            core_index: u8_at(record, SET_CORE).ok_or(truncated)?,
            last_level_cache_index: u8_at(record, SET_LAST_LEVEL_CACHE).ok_or(truncated)?,
            numa_node_index: u8_at(record, SET_NUMA_NODE).ok_or(truncated)?,
            efficiency_class: u8_at(record, SET_EFFICIENCY).ok_or(truncated)?,
            parked: flags & SET_PARKED != 0,
            allocated: flags & SET_ALLOCATED != 0,
            real_time: flags & SET_REAL_TIME != 0,
        });
    }
    Ok(sets)
}

/// CPU set records put `Size` first (offset 0), unlike processor records (offset 4).
fn records_sized_first(buf: &[u8]) -> impl Iterator<Item = Result<(usize, &[u8]), TopologyError>> {
    let mut offset = 0usize;
    let mut failed = false;
    std::iter::from_fn(move || {
        if failed || offset >= buf.len() {
            return None;
        }
        let size = match u32_at(buf, offset) {
            Some(size) => size as usize,
            None => {
                failed = true;
                return Some(Err(TopologyError::Truncated { offset }));
            }
        };
        if size < 8 {
            failed = true;
            return Some(Err(TopologyError::ZeroSize { offset }));
        }
        match offset.checked_add(size).filter(|&end| end <= buf.len()) {
            Some(end) => {
                let start = offset;
                offset = end;
                Some(Ok((start, &buf[start..end])))
            }
            None => {
                failed = true;
                Some(Err(TopologyError::Truncated { offset }))
            }
        }
    })
}

/// Windows readers; the parsers above are platform-neutral.
#[cfg(windows)]
pub mod native {
    use super::{Topology, TopologyError, parse_cpu_sets, parse_logical_processor_information};
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, GetSystemCpuSetInformation, RelationAll,
    };

    const ATTEMPTS: usize = 3;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum ReadError {
        /// A Windows call failed with this error code.
        Os(u32),
        /// The buffer kept growing between calls.
        Unstable,
        Parse(TopologyError),
    }

    /// Reads the topology and the CPU sets. Runs on a collection worker, never on the message
    /// loop (ADR 0013 §2). A CPU-set failure keeps the topology (only `cpu.parking` needs the
    /// CPU sets) and comes back beside it, with `cpu_sets` left empty.
    pub fn read() -> Result<(Topology, Option<ReadError>), ReadError> {
        let records = fill(|buf, len| {
            // SAFETY: `buf` is null with `len == 0` or points to `len` writable bytes, 8-aligned.
            unsafe { GetLogicalProcessorInformationEx(RelationAll, buf.cast(), len) != 0 }
        })?;
        let mut topology =
            parse_logical_processor_information(&records).map_err(ReadError::Parse)?;
        let sets = fill(|buf, len| {
            let capacity = *len;
            // SAFETY: as above; a null process handle asks for the system's CPU sets.
            unsafe {
                GetSystemCpuSetInformation(buf.cast(), capacity, len, std::ptr::null_mut(), 0) != 0
            }
        })
        .and_then(|buf| parse_cpu_sets(&buf).map_err(ReadError::Parse))
        .and_then(|sets| topology.attach_cpu_sets(sets).map_err(ReadError::Parse));
        Ok((topology, sets.err()))
    }

    /// Calls `call` with a growing 8-aligned buffer until it fits. `call` receives the buffer
    /// and its length in bytes (updated by Windows to the needed or returned length).
    fn fill(mut call: impl FnMut(*mut u8, &mut u32) -> bool) -> Result<Vec<u8>, ReadError> {
        let mut len = 0u32;
        let mut storage: Vec<u64> = Vec::new();
        for _ in 0..ATTEMPTS {
            let capacity = len;
            let ptr = if capacity == 0 {
                std::ptr::null_mut()
            } else {
                storage.as_mut_ptr().cast::<u8>()
            };
            if call(ptr, &mut len) {
                // A success that reports more than the buffer it was given is not trusted.
                if len > capacity {
                    return Err(ReadError::Unstable);
                }
                return Ok(storage
                    .iter()
                    .flat_map(|word| word.to_ne_bytes())
                    .take(len as usize)
                    .collect());
            }
            // SAFETY: no argument; reads the calling thread's last error.
            let error = unsafe { GetLastError() };
            if error != ERROR_INSUFFICIENT_BUFFER || len <= capacity {
                return Err(ReadError::Os(error));
            }
            storage = vec![0u64; (len as usize).div_ceil(8)];
        }
        Err(ReadError::Unstable)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::mem::{offset_of, size_of};
        use windows_sys::Win32::System::SystemInformation::{
            CACHE_RELATIONSHIP, GROUP_AFFINITY, GROUP_RELATIONSHIP, PROCESSOR_GROUP_INFO,
            PROCESSOR_RELATIONSHIP, SYSTEM_CPU_SET_INFORMATION, SYSTEM_CPU_SET_INFORMATION_0_0,
            SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
        };
        use windows_sys::Win32::System::Threading::{
            ALL_PROCESSOR_GROUPS, GetActiveProcessorCount,
        };

        /// The byte offsets the parsers use match the Windows headers.
        #[test]
        fn offsets_match_the_windows_layout() {
            use super::super::*;
            assert_eq!(
                offset_of!(SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, Anonymous),
                HEADER
            );
            assert_eq!(
                HEADER + offset_of!(PROCESSOR_RELATIONSHIP, EfficiencyClass),
                PROC_EFFICIENCY
            );
            assert_eq!(
                HEADER + offset_of!(PROCESSOR_RELATIONSHIP, GroupCount),
                PROC_GROUP_COUNT
            );
            assert_eq!(
                HEADER + offset_of!(PROCESSOR_RELATIONSHIP, GroupMask),
                PROC_GROUP_MASKS
            );
            assert_eq!(
                HEADER + offset_of!(PROCESSOR_RELATIONSHIP, Flags),
                PROC_FLAGS
            );
            assert_eq!(HEADER + offset_of!(CACHE_RELATIONSHIP, Level), CACHE_LEVEL);
            assert_eq!(
                offset_of!(PROCESSOR_GROUP_INFO, MaximumProcessorCount),
                GROUP_INFO_MAX
            );
            assert_eq!(
                offset_of!(PROCESSOR_GROUP_INFO, ActiveProcessorCount),
                GROUP_INFO_ACTIVE
            );
            assert_eq!(size_of::<GROUP_AFFINITY>(), AFFINITY_SIZE);
            assert_eq!(offset_of!(GROUP_AFFINITY, Group), AFFINITY_GROUP);
            assert_eq!(
                HEADER + offset_of!(CACHE_RELATIONSHIP, LineSize),
                CACHE_LINE
            );
            assert_eq!(
                HEADER + offset_of!(CACHE_RELATIONSHIP, CacheSize),
                CACHE_SIZE
            );
            assert_eq!(HEADER + offset_of!(CACHE_RELATIONSHIP, Type), CACHE_TYPE);
            assert_eq!(
                HEADER + offset_of!(CACHE_RELATIONSHIP, GroupCount),
                CACHE_GROUP_COUNT
            );
            assert_eq!(
                HEADER + offset_of!(CACHE_RELATIONSHIP, Anonymous),
                CACHE_GROUP_MASKS
            );
            assert_eq!(
                HEADER + offset_of!(GROUP_RELATIONSHIP, ActiveGroupCount),
                GROUP_ACTIVE_COUNT
            );
            assert_eq!(
                HEADER + offset_of!(GROUP_RELATIONSHIP, GroupInfo),
                GROUP_INFO
            );
            assert_eq!(size_of::<PROCESSOR_GROUP_INFO>(), GROUP_INFO_SIZE);
            assert_eq!(
                offset_of!(PROCESSOR_GROUP_INFO, ActiveProcessorMask),
                GROUP_INFO_MASK
            );
            let base = offset_of!(SYSTEM_CPU_SET_INFORMATION, Anonymous);
            assert_eq!(base, SET_ID);
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, Group),
                SET_GROUP
            );
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, LogicalProcessorIndex),
                SET_INDEX
            );
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, CoreIndex),
                SET_CORE
            );
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, LastLevelCacheIndex),
                SET_LAST_LEVEL_CACHE
            );
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, NumaNodeIndex),
                SET_NUMA_NODE
            );
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, EfficiencyClass),
                SET_EFFICIENCY
            );
            assert_eq!(
                base + offset_of!(SYSTEM_CPU_SET_INFORMATION_0_0, Anonymous1),
                SET_FLAGS
            );
        }

        /// Windows CI: the topology covers every active logical processor of this machine.
        #[test]
        fn reads_this_machine() {
            let (topology, sets) = read().expect("topology");
            assert_eq!(sets, None);
            // SAFETY: no pointer argument.
            let active = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
            assert_eq!(topology.logical_processor_count(), active);
            assert_eq!(topology.cpu_sets.len(), active);
            assert!(!topology.packages.is_empty());
            assert!(topology.cores.iter().all(|core| !core.logical.is_empty()));
        }
    }
}

#[cfg(test)]
mod tests;
