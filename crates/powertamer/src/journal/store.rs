//! Single serialized journal writer with atomic replace, flush, and quarantine.

use crate::clock::Clock;
use crate::gate::GateLease;
use crate::journal::codec::{CodecError, parse_journal, serialize_journal};
use crate::journal::model::{EntryPhase, JournalEntry, JournalFile, Operation, resource_hash};
use crate::log::{FieldValue, Logger};
use crate::paths::session_journal_path;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Session journal filename metadata discovered in the journal directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFileEntry {
    pub file_name: String,
    pub path: PathBuf,
    pub session_id: Option<u32>,
    pub is_unknown_session: bool,
    pub is_temp: bool,
}

/// A journal set aside because it could not be read (ADR 0005 §3). Never replayed; it stays as
/// evidence until the user discards it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAsideFile {
    pub path: PathBuf,
    /// `None` for the journal of an unknown session.
    pub session_id: Option<u32>,
}

/// Filesystem abstraction enabling deterministic journal durability and failure-injection tests.
pub trait JournalFs: Send + Sync {
    /// Ensures the journal directory exists.
    fn ensure_dir(&self, dir: &Path) -> io::Result<()>;

    /// Reads a file to UTF-8 string, returning `Ok(None)` if it does not exist.
    ///
    /// A file that is not valid UTF-8 is an `InvalidData` error with no OS error code.
    fn read_to_string(&self, path: &Path) -> io::Result<Option<String>>;

    /// Lists `session-*.json` and `session-*.json.tmp` files inside `dir`.
    fn list_session_files(&self, dir: &Path) -> io::Result<Vec<SessionFileEntry>>;

    /// Lists the journals set aside inside `dir`, whichever run set them aside.
    fn list_set_aside_files(&self, dir: &Path) -> io::Result<Vec<SetAsideFile>>;

    /// Writes `contents` to `tmp`, flushes to disk, and atomically replaces `target`.
    fn write_atomic_replace(&self, target: &Path, tmp: &Path, contents: &[u8]) -> io::Result<()>;

    /// Moves a corrupt or unsupported file `src` to quarantine path `dst`.
    fn quarantine_file(&self, src: &Path, dst: &Path) -> io::Result<()>;

    /// Removes `path` if it exists; succeeds if already absent.
    fn remove_file_if_exists(&self, path: &Path) -> io::Result<()>;
}

/// Real OS-backed journal filesystem using `sync_all()` (`FlushFileBuffers`) and `MoveFileExW`.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealJournalFs;

impl JournalFs for RealJournalFs {
    fn ensure_dir(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)
    }

    fn read_to_string(&self, path: &Path) -> io::Result<Option<String>> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn list_session_files(&self, dir: &Path) -> io::Result<Vec<SessionFileEntry>> {
        list_files(dir, parse_session_filename)
    }

    fn list_set_aside_files(&self, dir: &Path) -> io::Result<Vec<SetAsideFile>> {
        list_files(dir, parse_set_aside_filename)
    }

    fn write_atomic_replace(&self, target: &Path, tmp: &Path, contents: &[u8]) -> io::Result<()> {
        write_atomic_replace_file(target, tmp, contents)
    }

    fn quarantine_file(&self, src: &Path, dst: &Path) -> io::Result<()> {
        replace_file_durably(src, dst, false)
    }

    fn remove_file_if_exists(&self, path: &Path) -> io::Result<()> {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

fn list_files<T>(dir: &Path, parse: impl Fn(&str, PathBuf) -> Option<T>) -> io::Result<Vec<T>> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(iter) => iter,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(err) => return Err(err),
    };
    for item in entries {
        let entry = item?;
        out.extend(parse(&entry.file_name().to_string_lossy(), entry.path()));
    }
    Ok(out)
}

pub(crate) fn parse_session_filename(file_name: &str, path: PathBuf) -> Option<SessionFileEntry> {
    let (stem, is_temp) = if let Some(s) = file_name.strip_suffix(".json.tmp") {
        (s, true)
    } else {
        let s = file_name.strip_suffix(".json")?;
        (s, false)
    };

    let suffix = stem.strip_prefix("session-")?;
    if suffix == "unknown" {
        return Some(SessionFileEntry {
            file_name: file_name.to_string(),
            path,
            session_id: None,
            is_unknown_session: true,
            is_temp,
        });
    }
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let id = suffix.parse::<u32>().ok()?;
    Some(SessionFileEntry {
        file_name: file_name.to_string(),
        path,
        session_id: Some(id),
        is_unknown_session: false,
        is_temp,
    })
}

/// Recognizes exactly the names that [`quarantine_path_for`] gives to a session journal.
fn parse_set_aside_filename(file_name: &str, path: PathBuf) -> Option<SetAsideFile> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let end = file_name.find(".json.")? + ".json".len();
    let journal = parse_session_filename(&file_name[..end], PathBuf::new())?;
    let suffix = &file_name[end + 1..];
    let time = match suffix.strip_prefix("corrupt-") {
        Some(time) => time,
        None => {
            let (version, time) = suffix.strip_prefix("unsupported-v")?.split_once('-')?;
            digits(version).then_some(time)?
        }
    };
    // `now_utc_compact`: 20241231T235959Z.
    let (day, clock) = time.strip_suffix('Z')?.split_once('T')?;
    (day.len() == 8 && digits(day) && clock.len() == 6 && digits(clock)).then_some(SetAsideFile {
        path,
        session_id: journal.session_id,
    })
}

#[cfg(windows)]
fn replace_file_durably(src: &Path, dst: &Path, allow_replace: bool) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, GetLastError,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let src_w: Vec<u16> = src
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let flags = if allow_replace {
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    } else {
        MOVEFILE_WRITE_THROUGH
    };

    const MAX_ATTEMPTS: u32 = 5;
    for attempt in 0..MAX_ATTEMPTS {
        // SAFETY: src_w and dst_w are valid nul-terminated UTF-16 strings.
        let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), flags) };
        if ok != 0 {
            return Ok(());
        }
        // SAFETY: GetLastError reads the MoveFileExW failure status.
        let err = unsafe { GetLastError() };
        if matches!(err, ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
            && attempt + 1 < MAX_ATTEMPTS
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
            continue;
        }
        return Err(io::Error::from_raw_os_error(
            i32::try_from(err).unwrap_or(i32::MAX),
        ));
    }
    Err(io::Error::other("move_file_retry_exhausted"))
}

pub(crate) fn write_atomic_replace_file(
    target: &Path,
    tmp: &Path,
    contents: &[u8],
) -> io::Result<()> {
    write_atomic_replace_file_tracked(target, tmp, contents, || Ok(())).map_err(Into::into)
}

#[derive(Debug)]
pub(crate) enum AtomicReplaceError {
    BeforeReplace(io::Error),
    Replace(io::Error),
}

impl From<AtomicReplaceError> for io::Error {
    fn from(error: AtomicReplaceError) -> Self {
        match error {
            AtomicReplaceError::BeforeReplace(error) | AtomicReplaceError::Replace(error) => error,
        }
    }
}

pub(crate) fn write_atomic_replace_file_tracked(
    target: &Path,
    tmp: &Path,
    contents: &[u8],
    before_replace: impl FnOnce() -> io::Result<()>,
) -> Result<(), AtomicReplaceError> {
    {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(tmp)
            .map_err(AtomicReplaceError::BeforeReplace)?;
        file.write_all(contents)
            .map_err(AtomicReplaceError::BeforeReplace)?;
        file.sync_all().map_err(AtomicReplaceError::BeforeReplace)?;
    }
    before_replace().map_err(AtomicReplaceError::BeforeReplace)?;
    replace_file_durably(tmp, target, true).map_err(AtomicReplaceError::Replace)
}

#[cfg(not(windows))]
fn replace_file_durably(src: &Path, dst: &Path, _allow_replace: bool) -> io::Result<()> {
    std::fs::rename(src, dst)
}

/// Error returned when a journal mutation cannot be persisted durably.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalWriteError {
    Degraded,
    IoFailed,
}

struct JournalWriterInner {
    entries: Vec<JournalEntry>,
    degraded: bool,
    degraded_permanent: bool,
    next_record_seq: u64,
}

/// Single serialized owner of a session's write-ahead mutation journal.
///
/// Owns the per-user [`GateLease`] for its entire lifetime; `io_lock` serializes disk I/O while
/// `state` is held only briefly for in-memory snapshots/commits so read accessors never block
/// behind stalled filesystem calls.
pub struct JournalWriter {
    lease: Option<Box<dyn GateLease>>,
    journal_dir: PathBuf,
    session_id: Option<u32>,
    path: PathBuf,
    tmp_path: PathBuf,
    fs: Arc<dyn JournalFs>,
    clock: Arc<dyn Clock>,
    io_lock: Mutex<()>,
    state: Mutex<JournalWriterInner>,
}

impl JournalWriter {
    /// Admission for a verification child. Never initialize, quarantine, or clean
    /// up files before the supervisor commits. A missing session file is normal
    /// after a clean shutdown. The first post-commit append persists it.
    #[cfg(any(windows, test))]
    pub(crate) fn open_verifying(
        lease: Box<dyn GateLease>,
        journal_dir: PathBuf,
        session_id: Option<u32>,
        fs: Arc<dyn JournalFs>,
        clock: Arc<dyn Clock>,
    ) -> Option<Self> {
        let path = session_journal_path(&journal_dir, session_id);
        let tmp_path = temp_path_for(&path);
        if fs.read_to_string(&tmp_path).ok()?.is_some() {
            return None;
        }
        let entries = match fs.read_to_string(&path).ok()? {
            Some(text) => parse_journal(&text).ok()?.entries,
            None => Vec::new(),
        };
        Some(Self {
            lease: Some(lease),
            journal_dir,
            session_id,
            path,
            tmp_path,
            fs,
            clock,
            io_lock: Mutex::new(()),
            state: Mutex::new(JournalWriterInner {
                entries,
                degraded: false,
                degraded_permanent: false,
                next_record_seq: 1,
            }),
        })
    }

    /// Opens (or initializes / quarantines) the journal for `session_id` inside `journal_dir`.
    ///
    /// Requires an active [`GateLease`], guaranteeing no journal directory creation, init,
    /// quarantine, or orphan `.tmp` cleanup happens without holding the per-user gate.
    /// Fails closed on any I/O, parse-after-quarantine, or quarantine error by marking the
    /// returned writer `degraded` (`is_degraded() == true`), which blocks all DDC writes.
    pub fn open(
        lease: Box<dyn GateLease>,
        journal_dir: PathBuf,
        session_id: Option<u32>,
        fs: Arc<dyn JournalFs>,
        clock: Arc<dyn Clock>,
        logger: &Logger,
    ) -> Self {
        let path = session_journal_path(&journal_dir, session_id);
        let tmp_path = temp_path_for(&path);

        if let Err(err) = fs.ensure_dir(&journal_dir) {
            logger.error(
                "journal_open_failed",
                &[
                    ("stage", FieldValue::Str("ensure_dir")),
                    (
                        "os_error",
                        FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                    ),
                ],
            );
            return Self::new_degraded(
                Some(lease),
                journal_dir,
                session_id,
                path,
                tmp_path,
                fs,
                clock,
            );
        }

        let mut entries = Vec::new();
        let mut degraded = false;

        match read_journal(&*fs, &path) {
            Ok(None) => {
                if let Err(err) = persist_entries(&*fs, &path, &tmp_path, &entries) {
                    logger.error(
                        "journal_init_failed",
                        &[(
                            "os_error",
                            FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                        )],
                    );
                    degraded = true;
                }
            }
            Ok(Some(parsed)) => match parsed {
                Ok(parsed) => {
                    entries = parsed.entries;
                }
                Err(codec_err) => {
                    let ts = clock.now_utc_compact();
                    let quarantine_path = quarantine_path_for(&path, &codec_err, &ts);
                    match fs.quarantine_file(&path, &quarantine_path) {
                        Ok(()) => {
                            logger.error(
                                "journal_quarantined",
                                &[
                                    ("reason", FieldValue::Str(codec_err.as_str())),
                                    ("session_unknown", FieldValue::Bool(session_id.is_none())),
                                ],
                            );
                            if let Err(err) = persist_entries(&*fs, &path, &tmp_path, &entries) {
                                logger.error(
                                    "journal_reinit_failed",
                                    &[(
                                        "os_error",
                                        FieldValue::I64(i64::from(
                                            err.raw_os_error().unwrap_or(-1),
                                        )),
                                    )],
                                );
                                degraded = true;
                            }
                        }
                        Err(q_err) => {
                            logger.error(
                                "journal_quarantine_failed",
                                &[
                                    ("reason", FieldValue::Str(codec_err.as_str())),
                                    (
                                        "os_error",
                                        FieldValue::I64(i64::from(
                                            q_err.raw_os_error().unwrap_or(-1),
                                        )),
                                    ),
                                ],
                            );
                            degraded = true;
                        }
                    }
                }
            },
            Err(err) => {
                logger.error(
                    "journal_open_failed",
                    &[
                        ("stage", FieldValue::Str("read")),
                        (
                            "os_error",
                            FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                        ),
                    ],
                );
                degraded = true;
            }
        }

        // Remove any leftover orphan .tmp file for this session.
        if matches!(read_journal(&*fs, &tmp_path), Ok(Some(_))) {
            match fs.remove_file_if_exists(&tmp_path) {
                Ok(()) => logger.warn("orphan_temp_removed", &[]),
                Err(err) => {
                    logger.error(
                        "orphan_temp_remove_failed",
                        &[(
                            "os_error",
                            FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                        )],
                    );
                    degraded = true;
                }
            }
        }

        Self {
            lease: Some(lease),
            journal_dir,
            session_id,
            path,
            tmp_path,
            fs,
            clock,
            io_lock: Mutex::new(()),
            state: Mutex::new(JournalWriterInner {
                entries,
                degraded,
                degraded_permanent: degraded,
                next_record_seq: 1,
            }),
        }
    }

    /// Creates an inert, degraded writer without a gate lease when the gate or journal directory
    /// is unavailable. Performs zero filesystem operations.
    #[cfg(any(windows, test))]
    pub fn open_unavailable(
        session_id: Option<u32>,
        fs: Arc<dyn JournalFs>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::new_degraded(
            None,
            PathBuf::new(),
            session_id,
            PathBuf::new(),
            PathBuf::new(),
            fs,
            clock,
        )
    }

    fn new_degraded(
        lease: Option<Box<dyn GateLease>>,
        journal_dir: PathBuf,
        session_id: Option<u32>,
        path: PathBuf,
        tmp_path: PathBuf,
        fs: Arc<dyn JournalFs>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            lease,
            journal_dir,
            session_id,
            path,
            tmp_path,
            fs,
            clock,
            io_lock: Mutex::new(()),
            state: Mutex::new(JournalWriterInner {
                entries: Vec::new(),
                degraded: true,
                degraded_permanent: true,
                next_record_seq: 1,
            }),
        }
    }

    /// Returns whether this writer holds an active per-user gate lease.
    pub fn holds_gate(&self) -> bool {
        self.lease.is_some()
    }

    /// Returns the journal directory path.
    pub fn journal_dir(&self) -> &Path {
        &self.journal_dir
    }

    /// Returns the session ID associated with this writer (`None` for `session-unknown.json`).
    pub const fn session_id(&self) -> Option<u32> {
        self.session_id
    }

    /// Returns the backing filesystem adapter.
    pub fn fs(&self) -> &Arc<dyn JournalFs> {
        &self.fs
    }

    /// Returns the backing clock adapter.
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// Returns whether the journal is degraded (failing closed and blocking DDC writes).
    pub fn is_degraded(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .degraded
    }

    /// Marks the journal permanently degraded (used when quarantine/migration encounters an
    /// unrecoverable error).
    pub fn mark_degraded(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.degraded = true;
        state.degraded_permanent = true;
    }

    /// Attempts to recover from a transient runtime degradation by saving the in-memory records
    /// again: the last committed ones, with any later loss of ownership.
    ///
    /// Returns `true` when the journal is healthy (already healthy or successfully reconciled),
    /// and `false` when degradation is permanent (startup, quarantine, unavailable, or no gate)
    /// or persisting fails again.
    pub fn try_reconcile_degraded(&self, logger: &Logger) -> bool {
        {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !state.degraded {
                return true;
            }
            if self.lease.is_none() || state.degraded_permanent {
                return false;
            }
        }
        let _io = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let entries = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !state.degraded {
                return true;
            }
            if self.lease.is_none() || state.degraded_permanent {
                return false;
            }
            state.entries.clone()
        };
        match persist_with_backoff(&*self.fs, &self.path, &self.tmp_path, &entries) {
            Ok(()) => {
                {
                    let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                    if state.degraded_permanent {
                        return false;
                    }
                    state.degraded = false;
                }
                drop(_io);
                logger.info(
                    "journal_degraded_reconciled",
                    &[("entry_count", FieldValue::U64(entries.len() as u64))],
                );
                true
            }
            Err(err) => {
                drop(_io);
                logger.warn(
                    "journal_degraded_reconcile_failed",
                    &[(
                        "os_error",
                        FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                    )],
                );
                false
            }
        }
    }

    /// Returns a snapshot of all entries currently in the active session journal.
    pub fn entries(&self) -> Vec<JournalEntry> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .clone()
    }

    pub fn has_relinquished_record(&self, resource_id: &str) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .iter()
            .any(|entry| {
                entry.phase == EntryPhase::Relinquished
                    && entry.resource_id.eq_ignore_ascii_case(resource_id)
            })
    }

    /// Generates a unique, machine-agnostic `record_id` for a new off mutation lineage.
    pub fn next_record_id(&self) -> String {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let seq = state.next_record_seq;
        state.next_record_seq = state.next_record_seq.saturating_add(1);
        drop(state);
        let now_ms = self.clock.now_utc_ms();
        format!("rec-{now_ms:013x}-{seq:04x}")
    }

    /// Returns the highest persisted `generation` among entries for `resource_id`, or `0` if none.
    pub fn max_generation_for_resource(&self, resource_id: &str) -> u64 {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .entries
            .iter()
            .filter(|e| e.resource_id.eq_ignore_ascii_case(resource_id))
            .map(|e| e.generation)
            .max()
            .unwrap_or(0)
    }

    /// Durably writes `intent` **before** calling `SetVCPFeature`.
    ///
    /// If writing fails, leaves the in-memory map unchanged so the unexecuted intent is not
    /// retained and returns `Err(JournalWriteError::IoFailed)` (caller must NOT touch hardware).
    pub fn persist_intent(
        &self,
        entry: JournalEntry,
        logger: &Logger,
    ) -> Result<(), JournalWriteError> {
        self.persist_intents(std::slice::from_ref(&entry), logger)
    }

    /// Durably writes a batch of `intent` entries **before** calling `SetVCPFeature`.
    ///
    /// If writing fails, leaves the in-memory map unchanged without marking the journal degraded.
    pub fn persist_intents(
        &self,
        entries: &[JournalEntry],
        logger: &Logger,
    ) -> Result<(), JournalWriteError> {
        self.persist_intents_if(entries, logger, |_| true)
            .map(|_| ())
    }

    /// Checks the committed journal under its I/O lock before persisting write-ahead intents.
    pub fn persist_intents_if(
        &self,
        entries: &[JournalEntry],
        logger: &Logger,
        allowed: impl FnOnce(&[JournalEntry]) -> bool,
    ) -> Result<bool, JournalWriteError> {
        if self.lease.is_none() {
            return Err(JournalWriteError::Degraded);
        }
        if entries.is_empty() {
            return Ok(true);
        }
        let _io = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut candidate = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.degraded {
                return Err(JournalWriteError::Degraded);
            }
            state.entries.clone()
        };
        if !allowed(&candidate) {
            return Ok(false);
        }
        for entry in entries {
            upsert_entry(&mut candidate, entry.clone());
        }
        // One refused save must not keep a monitor dark. An Off can simply wait for its next turn.
        let save = if entries[0].operation == Operation::Restore {
            persist_with_backoff
        } else {
            persist_entries
        };
        match save(&*self.fs, &self.path, &self.tmp_path, &candidate) {
            Ok(()) => {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.entries = candidate;
                Ok(true)
            }
            Err(err) => {
                drop(_io);
                let rhash = resource_hash(&entries[0].resource_id);
                logger.error(
                    "journal_intent_persist_failed",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        (
                            "os_error",
                            FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                        ),
                    ],
                );
                Err(JournalWriteError::IoFailed)
            }
        }
    }

    /// Durably writes a post-hardware outcome.
    ///
    /// On failure, marks the writer `degraded = true` while keeping the last committed `intent`
    /// intact on disk so recovery remains safe and conflicting writes are blocked.
    pub fn persist_outcome(
        &self,
        entry: JournalEntry,
        logger: &Logger,
    ) -> Result<(), JournalWriteError> {
        self.persist_outcomes(std::slice::from_ref(&entry), logger)
    }

    /// Durably writes a batch of post-hardware outcomes.
    ///
    /// A record marked `relinquished` stays so: the console can be lost after the caller chose its
    /// outcome, and that record must not authorize an automatic write again (ADR 0005 §1).
    ///
    /// On failure, marks the writer `degraded = true` while keeping the last committed `intent`
    /// intact on disk.
    pub fn persist_outcomes(
        &self,
        entries: &[JournalEntry],
        logger: &Logger,
    ) -> Result<(), JournalWriteError> {
        if self.lease.is_none() {
            return Err(JournalWriteError::Degraded);
        }
        if entries.is_empty() {
            return Ok(());
        }
        let _io = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut candidate = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.entries.clone()
        };
        for entry in entries {
            let mut entry = entry.clone();
            if candidate.iter().any(|current| {
                current.record_id == entry.record_id && current.phase == EntryPhase::Relinquished
            }) {
                entry.phase = EntryPhase::Relinquished;
            }
            upsert_entry(&mut candidate, entry);
        }
        match persist_with_backoff(&*self.fs, &self.path, &self.tmp_path, &candidate) {
            Ok(()) => {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.entries = candidate;
                Ok(())
            }
            Err(err) => {
                {
                    let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                    state.degraded = true;
                    // A monitor given up stays given up, saved or not (ADR 0005 §1).
                    for given_up in candidate
                        .iter()
                        .filter(|entry| entry.phase == EntryPhase::Relinquished)
                    {
                        if let Some(entry) = state
                            .entries
                            .iter_mut()
                            .find(|entry| entry.record_id == given_up.record_id)
                        {
                            entry.clone_from(given_up);
                        }
                    }
                }
                drop(_io);
                let rhash = resource_hash(&entries[0].resource_id);
                logger.error(
                    "journal_outcome_persist_failed",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("record_id", FieldValue::Str(&entries[0].record_id)),
                        (
                            "os_error",
                            FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                        ),
                    ],
                );
                Err(JournalWriteError::IoFailed)
            }
        }
    }

    /// Removes `record_id` from the journal durably (e.g., after verified `On` restore).
    pub fn remove_record(&self, record_id: &str, logger: &Logger) -> Result<(), JournalWriteError> {
        self.remove_records(&[record_id], logger)
    }

    /// Removes all matching `record_ids` from the journal durably in one atomic write.
    pub fn remove_records<S: AsRef<str>>(
        &self,
        record_ids: &[S],
        logger: &Logger,
    ) -> Result<(), JournalWriteError> {
        if self.lease.is_none() {
            return Err(JournalWriteError::Degraded);
        }
        if record_ids.is_empty() {
            return Ok(());
        }
        let _io = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut candidate = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.entries.clone()
        };
        let before_len = candidate.len();
        candidate.retain(|e| !record_ids.iter().any(|id| id.as_ref() == e.record_id));
        if candidate.len() == before_len {
            return Ok(());
        }
        match persist_entries(&*self.fs, &self.path, &self.tmp_path, &candidate) {
            Ok(()) => {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.entries = candidate;
                Ok(())
            }
            Err(err) => {
                {
                    let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                    state.degraded = true;
                }
                drop(_io);
                logger.error(
                    "journal_remove_persist_failed",
                    &[
                        ("record_id", FieldValue::Str(record_ids[0].as_ref())),
                        (
                            "os_error",
                            FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                        ),
                    ],
                );
                Err(JournalWriteError::IoFailed)
            }
        }
    }

    /// Applies an atomic batch mutation to the journal entries and persists if modified.
    pub fn mutate_batch<F>(&self, mutator: F, logger: &Logger) -> Result<(), JournalWriteError>
    where
        F: FnOnce(&mut Vec<JournalEntry>) -> bool,
    {
        self.mutate_records(mutator, false, logger)
    }

    /// Gives up records after a loss of ownership (ADR 0005 §1).
    ///
    /// Unlike [`Self::mutate_batch`], the change holds in memory even when it cannot be saved, or
    /// while the journal is degraded: a monitor given up must never be written to again because a
    /// later save of the older records succeeded.
    pub fn relinquish_batch<F>(&self, mutator: F, logger: &Logger) -> Result<(), JournalWriteError>
    where
        F: FnOnce(&mut Vec<JournalEntry>) -> bool,
    {
        self.mutate_records(mutator, true, logger)
    }

    fn mutate_records<F>(
        &self,
        mutator: F,
        keep_unsaved: bool,
        logger: &Logger,
    ) -> Result<(), JournalWriteError>
    where
        F: FnOnce(&mut Vec<JournalEntry>) -> bool,
    {
        if self.lease.is_none() {
            return Err(JournalWriteError::Degraded);
        }
        let _io = self.io_lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut candidate = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.degraded && !keep_unsaved {
                return Err(JournalWriteError::Degraded);
            }
            state.entries.clone()
        };
        if !mutator(&mut candidate) {
            return Ok(());
        }
        {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.degraded {
                state.entries = candidate;
                return Err(JournalWriteError::Degraded);
            }
        }
        // A loss of ownership left unsaved would let a restart restore a monitor given up.
        let save = if keep_unsaved {
            persist_with_backoff
        } else {
            persist_entries
        };
        match save(&*self.fs, &self.path, &self.tmp_path, &candidate) {
            Ok(()) => {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.entries = candidate;
                Ok(())
            }
            Err(err) => {
                {
                    let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                    state.degraded = true;
                    if keep_unsaved {
                        state.entries = candidate;
                    }
                }
                drop(_io);
                logger.error(
                    "journal_batch_persist_failed",
                    &[(
                        "os_error",
                        FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                    )],
                );
                Err(JournalWriteError::IoFailed)
            }
        }
    }

    /// Removes `session-<id>.json` on clean exit if the gate is held and the journal is healthy and empty.
    ///
    /// Uses `try_lock()` on `io_lock` so a stalled background write never blocks shutdown; if I/O is
    /// currently busy, skips deletion and preserves the journal file cleanly on disk.
    pub fn close_clean(&self, logger: &Logger) {
        if self.lease.is_none() {
            return;
        }
        let _io = match self.io_lock.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        let should_remove = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            !state.degraded && state.entries.is_empty()
        };
        if !should_remove {
            return;
        }
        if let Err(err) = self.fs.remove_file_if_exists(&self.path) {
            drop(_io);
            logger.warn(
                "journal_cleanup_failed",
                &[(
                    "os_error",
                    FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                )],
            );
        }
    }
}

/// Reads and parses the journal at `path`, or returns `Ok(None)` if there is none.
///
/// Bytes that are not text make a corrupt journal, to set aside like any other. `Err` is a file that
/// could not be read at all, so nothing is known about its content.
pub(crate) fn read_journal(
    fs: &dyn JournalFs,
    path: &Path,
) -> io::Result<Option<Result<JournalFile, CodecError>>> {
    match fs.read_to_string(path) {
        Ok(text) => Ok(text.map(|text| parse_journal(&text))),
        Err(err) if err.kind() == io::ErrorKind::InvalidData && err.raw_os_error().is_none() => {
            Ok(Some(Err(CodecError::Corrupt("not_utf8"))))
        }
        Err(err) => Err(err),
    }
}

pub(crate) fn temp_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

pub(crate) fn quarantine_path_for(path: &Path, err: &CodecError, utc_compact: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    match err {
        CodecError::Corrupt(_) => os.push(format!(".corrupt-{utc_compact}")),
        CodecError::UnsupportedVersion(v) => os.push(format!(".unsupported-v{v}-{utc_compact}")),
    }
    PathBuf::from(os)
}

fn upsert_entry(entries: &mut Vec<JournalEntry>, entry: JournalEntry) {
    if let Some(existing) = entries.iter_mut().find(|e| e.record_id == entry.record_id) {
        *existing = entry;
    } else {
        entries.push(entry);
    }
}

/// Waits between save attempts, for callers that are never on the window thread.
const PERSIST_BACKOFF_MS: [u64; 3] = [50, 200, 750];

fn persist_with_backoff(
    fs: &dyn JournalFs,
    target: &Path,
    tmp: &Path,
    entries: &[JournalEntry],
) -> io::Result<()> {
    let doc = JournalFile {
        schema_version: 1,
        entries: entries.to_vec(),
    };
    let encoded = serialize_journal(&doc);
    let mut backoff = PERSIST_BACKOFF_MS.into_iter();
    loop {
        match fs.write_atomic_replace(target, tmp, encoded.as_bytes()) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let Some(delay_ms) = backoff.next() else {
                    return Err(err);
                };
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
        }
    }
}

fn persist_entries(
    fs: &dyn JournalFs,
    target: &Path,
    tmp: &Path,
    entries: &[JournalEntry],
) -> io::Result<()> {
    let doc = JournalFile {
        schema_version: 1,
        entries: entries.to_vec(),
    };
    let encoded = serialize_journal(&doc);
    fs.write_atomic_replace(target, tmp, encoded.as_bytes())
}

/// Deterministic in-memory filesystem fake for journal failure-injection tests.
#[cfg(test)]
pub mod test_support {
    use super::{
        JournalFs, SessionFileEntry, SetAsideFile, parse_session_filename, parse_set_aside_filename,
    };
    use std::collections::{HashMap, VecDeque};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeFsState {
        files: HashMap<PathBuf, Vec<u8>>,
        fail_writes: VecDeque<bool>,
        fail_all_writes: bool,
        fail_quarantine: bool,
        fail_reads: bool,
        fail_session_list: bool,
        fail_set_aside_list: bool,
        fail_removals: bool,
        ops: Vec<String>,
    }

    /// Controllable in-memory `JournalFs`.
    #[derive(Default)]
    pub struct FakeJournalFs {
        state: Mutex<FakeFsState>,
    }

    impl FakeJournalFs {
        /// Creates an empty in-memory filesystem.
        pub fn new() -> Self {
            Self::default()
        }

        /// Seeds a file at `path` with UTF-8 `contents`.
        pub fn seed_file(&self, path: &Path, contents: &str) {
            self.seed_bytes(path, contents.as_bytes());
        }

        /// Seeds a file at `path` with any bytes.
        pub fn seed_bytes(&self, path: &Path, contents: &[u8]) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .files
                .insert(path.to_path_buf(), contents.to_vec());
        }

        /// Reads a file from the in-memory filesystem as UTF-8.
        pub fn read_raw(&self, path: &Path) -> Option<String> {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .files
                .get(path)
                .map(|b| String::from_utf8_lossy(b).into_owned())
        }

        /// Lists all file paths currently present in the in-memory filesystem.
        pub fn all_paths(&self) -> Vec<PathBuf> {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .files
                .keys()
                .cloned()
                .collect()
        }

        /// Queues the next write attempt outcomes (`true` = fail, `false` = succeed).
        pub fn queue_write_failures(&self, outcomes: &[bool]) {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            for &fail in outcomes {
                state.fail_writes.push_back(fail);
            }
        }

        /// Forces all subsequent atomic writes to fail (or succeed).
        pub fn set_fail_all_writes(&self, fail: bool) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .fail_all_writes = fail;
        }

        /// Forces quarantine moves to fail.
        pub fn set_fail_quarantine(&self, fail: bool) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .fail_quarantine = fail;
        }

        /// Forces all reads to fail, as without access to the file.
        pub fn set_fail_reads(&self, fail: bool) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .fail_reads = fail;
        }

        /// Forces listing the session journals to fail, as in a folder that cannot be listed.
        pub fn set_fail_session_list(&self, fail: bool) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .fail_session_list = fail;
        }

        /// Forces listing the files set aside to fail.
        pub fn set_fail_set_aside_list(&self, fail: bool) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .fail_set_aside_list = fail;
        }

        /// Forces deletions to fail.
        pub fn set_fail_removals(&self, fail: bool) {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .fail_removals = fail;
        }

        /// Returns recorded filesystem operations in order (for verifying flush-before-delete).
        pub fn ops(&self) -> Vec<String> {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .ops
                .clone()
        }
    }

    impl JournalFs for FakeJournalFs {
        fn ensure_dir(&self, _dir: &Path) -> io::Result<()> {
            Ok(())
        }

        fn read_to_string(&self, path: &Path) -> io::Result<Option<String>> {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.fail_reads {
                return Err(io::Error::other("injected_read_error"));
            }
            state
                .files
                .get(path)
                .map(|bytes| {
                    String::from_utf8(bytes.clone())
                        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not_utf8"))
                })
                .transpose()
        }

        fn list_session_files(&self, dir: &Path) -> io::Result<Vec<SessionFileEntry>> {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.fail_session_list {
                return Err(io::Error::from_raw_os_error(5));
            }
            let mut out = Vec::new();
            for path in state.files.keys() {
                if path.parent() == Some(dir)
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && let Some(parsed) = parse_session_filename(name, path.clone())
                {
                    out.push(parsed);
                }
            }
            out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
            Ok(out)
        }

        fn list_set_aside_files(&self, dir: &Path) -> io::Result<Vec<SetAsideFile>> {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.fail_set_aside_list {
                return Err(io::Error::from_raw_os_error(5));
            }
            Ok(state
                .files
                .keys()
                .filter(|path| path.parent() == Some(dir))
                .filter_map(|path| {
                    parse_set_aside_filename(path.file_name()?.to_str()?, path.clone())
                })
                .collect())
        }

        fn write_atomic_replace(
            &self,
            target: &Path,
            _tmp: &Path,
            contents: &[u8],
        ) -> io::Result<()> {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let queued_fail = state.fail_writes.pop_front().unwrap_or(false);
            if state.fail_all_writes || queued_fail {
                state.ops.push(format!("write_fail:{}", target.display()));
                return Err(io::Error::other("injected_write_error"));
            }
            state.files.insert(target.to_path_buf(), contents.to_vec());
            state.ops.push(format!("write_ok:{}", target.display()));
            Ok(())
        }

        fn quarantine_file(&self, src: &Path, dst: &Path) -> io::Result<()> {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.fail_quarantine {
                return Err(io::Error::other("injected_quarantine_error"));
            }
            let bytes = state
                .files
                .remove(src)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))?;
            state.files.insert(dst.to_path_buf(), bytes);
            state.ops.push(format!("quarantine:{}", dst.display()));
            Ok(())
        }

        fn remove_file_if_exists(&self, path: &Path) -> io::Result<()> {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.fail_removals {
                return Err(io::Error::from_raw_os_error(5));
            }
            state.files.remove(path);
            state.ops.push(format!("remove:{}", path.display()));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::test_support::FakeClock;
    use crate::gate::MutationGate;
    use crate::gate::test_support::FakeGate;
    use crate::journal::model::{Confidence, EntryPhase, MutationKind, PolicyLayer};
    use test_support::FakeJournalFs;

    fn test_logger(name: &str) -> (Logger, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "powertamer-journal-store-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let logger = Logger::open(&dir).expect("open test logger");
        (logger, dir)
    }

    fn fake_lease() -> (FakeGate, Box<dyn GateLease>) {
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire fake gate");
        (gate, lease)
    }

    #[test]
    fn verification_never_initializes_quarantines_or_cleans_the_journal() {
        let fs = Arc::new(FakeJournalFs::new());
        let dir = PathBuf::from("journal");
        let open = || {
            let (_gate, lease) = fake_lease();
            JournalWriter::open_verifying(
                lease,
                dir.clone(),
                Some(1),
                fs.clone(),
                Arc::new(FakeClock::new(1_709_210_096_789)),
            )
        };
        assert!(open().is_some());
        let file = dir.join("session-1.json");
        assert!(fs.read_raw(&file).is_none());
        fs.seed_file(&file, "{corrupt");
        assert!(open().is_none());
        assert_eq!(fs.read_raw(&file).as_deref(), Some("{corrupt"));
        let tmp = temp_path_for(&file);
        fs.seed_file(&tmp, "partial");
        assert!(open().is_none());
        assert_eq!(fs.read_raw(&tmp).as_deref(), Some("partial"));
    }

    #[test]
    fn the_real_folder_lists_only_journals_set_aside_and_reads_non_text_as_corrupt() {
        let (logger, log_dir) = test_logger("set_aside_names");
        let dir = log_dir.join("journal");
        assert_eq!(RealJournalFs.list_set_aside_files(&dir).unwrap(), []);
        std::fs::create_dir_all(&dir).unwrap();
        let expected = [
            ("session-1.json.corrupt-20240229T123456Z", Some(1)),
            ("session-22.json.unsupported-v7-20240229T123456Z", Some(22)),
            ("session-unknown.json.corrupt-20240229T123456Z", None),
        ];
        let similar = [
            "session-1.json",
            "session-1.json.tmp",
            "session-1.json.corrupt-",
            "session-1.json.corrupt-20240229T123456Z.bak",
            "session-1.json.corrupt-20240229T1234Z",
            "session-1.json.corrupt-20240229-123456Z",
            "session-1.json.tmp.corrupt-20240229T123456Z",
            "session-1.json.unsupported-v-20240229T123456Z",
            "session-1.json.unsupported-20240229T123456Z",
            "session-x.json.corrupt-20240229T123456Z",
            "my-session-1.json.corrupt-20240229T123456Z",
            "monitors.json.corrupt-20240229T123456Z",
            "monitor.lock",
        ];
        for name in expected.iter().map(|(name, _)| *name).chain(similar) {
            std::fs::write(dir.join(name), b"{\xff").unwrap();
        }
        let mut found = RealJournalFs.list_set_aside_files(&dir).unwrap();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(
            found,
            expected.map(|(name, session_id)| SetAsideFile {
                path: dir.join(name),
                session_id,
            })
        );

        // The names that this writer gives are the names that it recognizes.
        for err in [
            CodecError::Corrupt("not_utf8"),
            CodecError::UnsupportedVersion(12),
        ] {
            let time = FakeClock::new(1_709_210_096_789).now_utc_compact();
            let path = quarantine_path_for(&dir.join("session-3.json"), &err, &time);
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(parse_set_aside_filename(name, path.clone()).is_some());
        }

        assert_eq!(
            read_journal(&RealJournalFs, &dir.join("session-1.json")).unwrap(),
            Some(Err(CodecError::Corrupt("not_utf8")))
        );
        // Neither a folder nor a journal: an error, never "none" or "corrupt".
        assert!(
            RealJournalFs
                .list_set_aside_files(&dir.join("monitor.lock"))
                .is_err()
        );
        assert!(read_journal(&RealJournalFs, &dir).is_err());

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn quarantines_corrupt_and_unsupported_journals_and_removes_orphan_tmp() {
        let (logger, log_dir) = test_logger("quarantine");
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        fs.seed_file(&jdir.join("session-1.json"), "{corrupt_json");
        fs.seed_file(&jdir.join("session-1.json.tmp"), "partial");

        let (_g1, l1) = fake_lease();
        let writer = JournalWriter::open(
            l1,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        );
        assert!(writer.holds_gate());
        assert!(!writer.is_degraded());
        assert!(writer.entries().is_empty());
        assert!(
            fs.all_paths()
                .iter()
                .any(|p| p.to_string_lossy().contains(".corrupt-20240229T123456Z"))
        );
        assert!(!fs.all_paths().contains(&jdir.join("session-1.json.tmp")));

        // A leftover that is not text goes too.
        fs.seed_bytes(&jdir.join("session-1.json.tmp"), b"{\xff");
        let (_g, lease) = fake_lease();
        let again = JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        );
        assert!(!again.is_degraded());
        assert!(!fs.all_paths().contains(&jdir.join("session-1.json.tmp")));

        // Unsupported version is also quarantined cleanly.
        fs.seed_file(
            &jdir.join("session-2.json"),
            r#"{"schema_version":99,"entries":[]}"#,
        );
        let (_g2, l2) = fake_lease();
        let writer2 = JournalWriter::open(
            l2,
            jdir.clone(),
            Some(2),
            fs.clone(),
            clock.clone(),
            &logger,
        );
        assert!(!writer2.is_degraded());
        assert!(
            fs.all_paths()
                .iter()
                .any(|p| p.to_string_lossy().contains(".unsupported-v99-"))
        );

        // Failed quarantine fails closed (`degraded == true`).
        let fs_fail = Arc::new(FakeJournalFs::new());
        fs_fail.seed_file(&jdir.join("session-3.json"), "{broken");
        fs_fail.set_fail_quarantine(true);
        let (_g3, l3) = fake_lease();
        let writer3 = JournalWriter::open(l3, jdir, Some(3), fs_fail, clock, &logger);
        assert!(writer3.is_degraded());

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn outcome_persist_failure_keeps_committed_intent_and_marks_degraded() {
        let (logger, log_dir) = test_logger("outcome_fail");
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        let (_g, lease) = fake_lease();
        let writer = JournalWriter::open(lease, jdir.clone(), Some(1), fs.clone(), clock, &logger);
        let intent = JournalEntry {
            record_id: "rec-1".to_string(),
            resource_id:
                r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
                    .to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };
        writer
            .persist_intent(intent.clone(), &logger)
            .expect("intent ok");

        // Now fail outcome persistence.
        fs.set_fail_all_writes(true);
        let mut applied = intent;
        applied.phase = EntryPhase::Applied;
        applied.confidence = Confidence::Presumed;
        assert_eq!(
            writer.persist_outcome(applied, &logger),
            Err(JournalWriteError::IoFailed)
        );
        assert!(writer.is_degraded());

        // On-disk file still holds the last committed intent!
        let on_disk = fs.read_raw(&jdir.join("session-1.json")).expect("on disk");
        let parsed = parse_journal(&on_disk).expect("valid json");
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].phase, EntryPhase::Intent);

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn open_unavailable_performs_zero_filesystem_operations_across_all_mutators() {
        let (logger, log_dir) = test_logger("unavailable");
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        // Pre-seed corrupt and temp files; open_unavailable must never touch them.
        fs.seed_file(&jdir.join("session-1.json"), "{corrupt");
        fs.seed_file(&jdir.join("session-1.json.tmp"), "partial");

        let writer = JournalWriter::open_unavailable(Some(1), fs.clone(), clock);
        assert!(!writer.holds_gate());
        assert!(writer.is_degraded());
        assert!(writer.entries().is_empty());

        let sample = JournalEntry {
            record_id: "rec-1".to_string(),
            resource_id:
                r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
                    .to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };

        assert_eq!(
            writer.persist_intent(sample.clone(), &logger),
            Err(JournalWriteError::Degraded)
        );
        assert_eq!(
            writer.persist_outcome(sample, &logger),
            Err(JournalWriteError::Degraded)
        );
        assert_eq!(
            writer.remove_record("rec-1", &logger),
            Err(JournalWriteError::Degraded)
        );
        assert_eq!(
            writer.mutate_batch(|_| true, &logger),
            Err(JournalWriteError::Degraded)
        );
        writer.close_clean(&logger);

        assert!(fs.ops().is_empty());
        assert_eq!(
            fs.read_raw(&jdir.join("session-1.json")).as_deref(),
            Some("{corrupt")
        );
        assert_eq!(
            fs.read_raw(&jdir.join("session-1.json.tmp")).as_deref(),
            Some("partial")
        );

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn entries_and_is_degraded_do_not_block_behind_stalled_disk_io() {
        use std::sync::Barrier;

        struct StallingFs {
            inner: FakeJournalFs,
            entered: Barrier,
            release: Barrier,
        }

        impl JournalFs for StallingFs {
            fn ensure_dir(&self, dir: &Path) -> io::Result<()> {
                self.inner.ensure_dir(dir)
            }

            fn read_to_string(&self, path: &Path) -> io::Result<Option<String>> {
                self.inner.read_to_string(path)
            }

            fn list_session_files(&self, dir: &Path) -> io::Result<Vec<SessionFileEntry>> {
                self.inner.list_session_files(dir)
            }

            fn list_set_aside_files(&self, dir: &Path) -> io::Result<Vec<SetAsideFile>> {
                self.inner.list_set_aside_files(dir)
            }

            fn write_atomic_replace(
                &self,
                target: &Path,
                tmp: &Path,
                contents: &[u8],
            ) -> io::Result<()> {
                if !self.inner.ops().is_empty() {
                    self.entered.wait();
                    self.release.wait();
                }
                self.inner.write_atomic_replace(target, tmp, contents)
            }

            fn quarantine_file(&self, src: &Path, dst: &Path) -> io::Result<()> {
                self.inner.quarantine_file(src, dst)
            }

            fn remove_file_if_exists(&self, path: &Path) -> io::Result<()> {
                self.inner.remove_file_if_exists(path)
            }
        }

        let (logger, log_dir) = test_logger("split_lock");
        let fs = Arc::new(StallingFs {
            inner: FakeJournalFs::new(),
            entered: Barrier::new(2),
            release: Barrier::new(2),
        });
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        let (_g, lease) = fake_lease();
        let writer = Arc::new(JournalWriter::open(
            lease,
            jdir,
            Some(1),
            fs.clone(),
            clock,
            &logger,
        ));

        let entry = JournalEntry {
            record_id: "rec-stall".to_string(),
            resource_id:
                r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
                    .to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 3,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };

        let writer_bg = Arc::clone(&writer);
        let logger_bg = Arc::new(logger);
        let logger_for_thread = Arc::clone(&logger_bg);
        let handle = std::thread::spawn(move || {
            writer_bg
                .persist_intent(entry, &logger_for_thread)
                .expect("persist after release");
        });

        fs.entered.wait();
        // While disk write is stalled, read accessors return immediately without blocking on io_lock.
        assert!(!writer.is_degraded());
        assert!(writer.entries().is_empty());
        assert_eq!(writer.max_generation_for_resource("none"), 0);
        fs.release.wait();

        handle.join().expect("join writer thread");
        assert_eq!(writer.entries().len(), 1);
        drop(logger_bg);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn close_clean_returns_immediately_and_preserves_journal_when_io_lock_is_held() {
        use std::sync::Barrier;
        use std::time::{Duration, Instant};

        struct StallingCloseFs {
            inner: FakeJournalFs,
            entered: Barrier,
            release: Barrier,
        }

        impl JournalFs for StallingCloseFs {
            fn ensure_dir(&self, dir: &Path) -> io::Result<()> {
                self.inner.ensure_dir(dir)
            }

            fn read_to_string(&self, path: &Path) -> io::Result<Option<String>> {
                self.inner.read_to_string(path)
            }

            fn list_session_files(&self, dir: &Path) -> io::Result<Vec<SessionFileEntry>> {
                self.inner.list_session_files(dir)
            }

            fn list_set_aside_files(&self, dir: &Path) -> io::Result<Vec<SetAsideFile>> {
                self.inner.list_set_aside_files(dir)
            }

            fn write_atomic_replace(
                &self,
                target: &Path,
                tmp: &Path,
                contents: &[u8],
            ) -> io::Result<()> {
                if !self.inner.ops().is_empty() {
                    self.entered.wait();
                    self.release.wait();
                }
                self.inner.write_atomic_replace(target, tmp, contents)
            }

            fn quarantine_file(&self, src: &Path, dst: &Path) -> io::Result<()> {
                self.inner.quarantine_file(src, dst)
            }

            fn remove_file_if_exists(&self, path: &Path) -> io::Result<()> {
                self.inner.remove_file_if_exists(path)
            }
        }

        let (logger, log_dir) = test_logger("close_clean_nonblocking");
        let logger = Arc::new(logger);
        let fs = Arc::new(StallingCloseFs {
            inner: FakeJournalFs::new(),
            entered: Barrier::new(2),
            release: Barrier::new(2),
        });
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        let (_g, lease) = fake_lease();
        let writer = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock,
            &logger,
        ));
        assert!(fs.inner.read_raw(&jdir.join("session-1.json")).is_some());

        let entry = JournalEntry {
            record_id: "rec-stall-close".to_string(),
            resource_id:
                r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
                    .to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };

        let writer_bg = Arc::clone(&writer);
        let logger_bg = Arc::clone(&logger);
        let handle = std::thread::spawn(move || {
            writer_bg
                .persist_intent(entry, &logger_bg)
                .expect("persist after release");
        });

        fs.entered.wait();

        let t0 = Instant::now();
        writer.close_clean(&logger);
        assert!(
            t0.elapsed() < Duration::from_millis(100),
            "close_clean blocked on io_lock: {:?}",
            t0.elapsed()
        );
        // Journal file was NOT deleted while io_lock was held.
        assert!(fs.inner.read_raw(&jdir.join("session-1.json")).is_some());

        fs.release.wait();
        handle.join().expect("join writer thread");
        let on_disk = fs
            .inner
            .read_raw(&jdir.join("session-1.json"))
            .expect("journal preserved");
        assert_eq!(
            parse_journal(&on_disk).expect("valid json").entries.len(),
            1
        );

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    fn sample_intent(record_id: &str) -> JournalEntry {
        JournalEntry {
            record_id: record_id.to_string(),
            resource_id:
                r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
                    .to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        }
    }

    #[test]
    fn outcome_persist_retries_transient_failures_before_degrading() {
        let (logger, log_dir) = test_logger("outcome_retry_ok");
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        let (_g, lease) = fake_lease();
        let writer = JournalWriter::open(lease, jdir, Some(1), fs.clone(), clock, &logger);
        let intent = sample_intent("rec-retry");
        writer
            .persist_intent(intent.clone(), &logger)
            .expect("intent ok");

        // 3 failures followed by 1 success (attempt 4) recovers without degrading.
        fs.queue_write_failures(&[true, true, true, false]);
        let mut applied = intent;
        applied.phase = EntryPhase::Applied;
        applied.confidence = Confidence::Presumed;
        assert_eq!(writer.persist_outcome(applied, &logger), Ok(()));
        assert!(!writer.is_degraded());
        assert_eq!(writer.entries()[0].phase, EntryPhase::Applied);

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn transient_degradation_reconciles_but_startup_and_quarantine_failures_stay_permanent() {
        let (logger, log_dir) = test_logger("reconcile_permanence");
        let jdir = PathBuf::from("journal");
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));

        // 1. Runtime persist_outcome failure is transient and reconciles once writes work again.
        let fs = Arc::new(FakeJournalFs::new());
        let (_g, lease) = fake_lease();
        let writer = JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        );
        let intent = sample_intent("rec-transient");
        writer
            .persist_intent(intent.clone(), &logger)
            .expect("intent ok");
        fs.queue_write_failures(&[true, true, true, true]);
        let mut applied = intent;
        applied.phase = EntryPhase::Applied;
        assert_eq!(
            writer.persist_outcome(applied, &logger),
            Err(JournalWriteError::IoFailed)
        );
        assert!(writer.is_degraded());
        assert!(writer.try_reconcile_degraded(&logger));
        assert!(!writer.is_degraded());
        assert_eq!(writer.entries()[0].phase, EntryPhase::Intent);

        // 2. Startup read failure is permanent even after reads and writes succeed again.
        let fs_unreadable = Arc::new(FakeJournalFs::new());
        fs_unreadable.set_fail_reads(true);
        let (_g2, lease2) = fake_lease();
        let writer_unreadable = JournalWriter::open(
            lease2,
            jdir.clone(),
            Some(2),
            fs_unreadable.clone(),
            clock.clone(),
            &logger,
        );
        assert!(writer_unreadable.is_degraded());
        fs_unreadable.set_fail_reads(false);
        assert!(!writer_unreadable.try_reconcile_degraded(&logger));
        assert!(writer_unreadable.is_degraded());

        // 3. Quarantine failure is permanent even after quarantine is unblocked.
        let fs_q = Arc::new(FakeJournalFs::new());
        fs_q.seed_file(&jdir.join("session-3.json"), "{broken");
        fs_q.set_fail_quarantine(true);
        let (_g3, lease3) = fake_lease();
        let writer_q =
            JournalWriter::open(lease3, jdir, Some(3), fs_q.clone(), clock.clone(), &logger);
        assert!(writer_q.is_degraded());
        fs_q.set_fail_quarantine(false);
        assert!(!writer_q.try_reconcile_degraded(&logger));
        assert!(writer_q.is_degraded());

        // 4. open_unavailable (no gate lease) is permanent.
        let fs_unavail = Arc::new(FakeJournalFs::new());
        let writer_unavail = JournalWriter::open_unavailable(Some(4), fs_unavail.clone(), clock);
        assert!(!writer_unavail.try_reconcile_degraded(&logger));
        assert!(writer_unavail.is_degraded());
        assert!(fs_unavail.ops().is_empty());

        logger.flush();
        let log_contents =
            std::fs::read_to_string(log_dir.join("core.log")).expect("read test log");
        assert!(log_contents.contains(r#""event":"journal_degraded_reconciled""#));

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[cfg(windows)]
    #[test]
    fn replace_file_durably_retries_while_target_is_temporarily_locked() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::sync::mpsc;
        use std::time::Duration;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        let (logger, log_dir) = test_logger("replace_retry_windows");
        let jdir = log_dir.join("journal");
        let fs = Arc::new(RealJournalFs);
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (_g, lease) = fake_lease();
        let writer = JournalWriter::open(lease, jdir.clone(), Some(1), fs, clock, &logger);
        let target = jdir.join("session-1.json");
        assert!(target.exists());

        // Hold the target open without FILE_SHARE_DELETE so MoveFileExW is refused
        // (ERROR_ACCESS_DENIED or ERROR_SHARING_VIOLATION).
        let lock_handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&target)
            .expect("open target with sharing lock");
        let (ready_tx, ready_rx) = mpsc::channel();
        let releaser = std::thread::spawn(move || {
            let _ = ready_tx.send(());
            std::thread::sleep(Duration::from_millis(30));
            drop(lock_handle);
        });
        ready_rx.recv().expect("releaser ready");

        writer
            .persist_intent(sample_intent("rec-win-retry"), &logger)
            .expect("replace succeeds after sharing lock clears");
        releaser.join().expect("join releaser");
        assert!(!writer.is_degraded());
        assert_eq!(writer.entries().len(), 1);

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }
}
