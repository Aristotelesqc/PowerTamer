//! Per-user logon task policy, independent of Win32 process execution.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    On,
    Off,
    Status,
}

#[cfg(any(windows, test))]
pub use task::*;

#[cfg(any(windows, test))]
mod task {
    use super::Action;
    use crate::log::{FieldValue, Logger};
    use std::borrow::Cow;
    use std::time::{Duration, SystemTime};

    pub const PATH_CONTAINS_PERCENT: &str = "executable_path_contains_percent";
    pub const BUSY_OR_BLOCKED: &str = "autostart_busy_or_blocked";
    pub const PENDING_MUTATION_BOUND: Duration = Duration::from_secs(120);
    const ERROR_INVALID_NAME: u32 = 123;

    impl Action {
        pub const fn code(self) -> &'static str {
            match self {
                Self::On => "on",
                Self::Off => "off",
                Self::Status => "status",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Status {
        On,
        Off,
        PointsElsewhere,
        Modified,
    }

    impl Status {
        pub const fn code(self) -> &'static str {
            match self {
                Self::On => "on",
                Self::Off => "off",
                Self::PointsElsewhere => "points_elsewhere",
                Self::Modified => "modified",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Failure {
        pub stage: &'static str,
        code_kind: &'static str,
        code: u32,
        uncertain: bool,
    }

    impl Failure {
        pub const fn schtasks(stage: &'static str, code: u32) -> Self {
            Self {
                stage,
                code_kind: "schtasks_exit_code",
                code,
                uncertain: false,
            }
        }

        pub const fn os(stage: &'static str, code: u32) -> Self {
            Self {
                stage,
                code_kind: "os_error",
                code,
                uncertain: false,
            }
        }

        pub const fn uncertain(stage: &'static str, code: u32) -> Self {
            Self::os(stage, code).with_uncertain_outcome()
        }

        pub const fn with_uncertain_outcome(self) -> Self {
            Self {
                uncertain: true,
                ..self
            }
        }

        pub const fn is_uncertain(self) -> bool {
            self.uncertain
        }

        pub fn line(self) -> String {
            format!(
                "status={} reason={} {}={}{}",
                if self.uncertain {
                    "uncertain"
                } else {
                    "failed"
                },
                self.stage,
                self.code_kind,
                self.code,
                if self.uncertain { " retry=later" } else { "" },
            )
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PendingMutation {
        Create(String),
        Remove,
    }

    impl PendingMutation {
        fn observed(&self, xml: Option<&str>) -> bool {
            match self {
                Self::Create(id) => xml
                    .and_then(|xml| element(element(xml, "Task")?, "RegistrationInfo"))
                    .and_then(|info| element(info, "Source"))
                    .is_some_and(|source| source.trim() == id),
                Self::Remove => xml.is_none(),
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PendingRecord {
        pub mutation: PendingMutation,
        pub recorded_at: SystemTime,
    }

    pub struct SchedulerTime {
        pub now: SystemTime,
        pub boot: Option<SystemTime>,
    }

    impl PendingRecord {
        fn expired(&self, time: SchedulerTime) -> bool {
            time.boot.is_some_and(|boot| boot > self.recorded_at)
                || time
                    .now
                    .duration_since(self.recorded_at)
                    .is_ok_and(|age| age > PENDING_MUTATION_BOUND)
        }
    }

    pub trait Scheduler {
        fn query(&self, name: &str) -> Result<Option<String>, Failure>;
        fn create_or_replace(&self, name: &str, xml: &str) -> Result<(), Failure>;
        /// Returns the scheduler exit code for a removed or already absent task.
        fn remove(&self, name: &str) -> Result<u32, Failure>;
        fn pending_mutation(&self) -> Result<Option<PendingRecord>, Failure>;
        fn scheduler_time(&self) -> SchedulerTime;
        fn record_mutation(&self, action: Action) -> Result<PendingMutation, Failure>;
        fn note_uncertain_mutation(&self) -> Result<(), Failure>;
        fn clear_mutation(&self) -> Result<(), Failure>;
        /// Resolves an account name as the scheduler stores it, such as `COMPUTER\user` in a
        /// logon trigger, to its string SID. Returns `None` when the name does not resolve.
        fn account_sid(&self, account: &str) -> Option<String>;
    }

    pub struct Task<'a> {
        sid: &'a str,
        name: String,
    }

    impl<'a> Task<'a> {
        pub fn new(sid: &'a str) -> Self {
            Self {
                sid,
                name: format!(r"\PowerTamer\PowerTamer ({sid})"),
            }
        }

        pub fn execute(
            &self,
            scheduler: &impl Scheduler,
            action: Action,
            executable: impl FnOnce() -> Result<String, Failure>,
        ) -> Result<(Status, u32), Failure> {
            match action {
                Action::On => {
                    let executable = executable()?;
                    if executable.contains('%') {
                        return Err(Failure::os(PATH_CONTAINS_PERCENT, ERROR_INVALID_NAME));
                    }
                    self.reconcile(scheduler)?;
                    let PendingMutation::Create(id) = scheduler.record_mutation(Action::On)? else {
                        unreachable!("recorded the wrong scheduler mutation");
                    };
                    let xml = task_xml(self.sid, &executable, &id);
                    let write = scheduler.create_or_replace(&self.name, &xml);
                    Self::finish_mutation(scheduler, write)?;
                    if self.status(scheduler, || Ok(executable))? != Status::On {
                        return Err(Failure::schtasks("verify_task_enabled", 0));
                    }
                    Ok((Status::On, 0))
                }
                Action::Off => {
                    let before = self.reconcile(scheduler)?;
                    let removal = if before.is_some() {
                        scheduler.record_mutation(Action::Off)?;
                        Self::finish_mutation(scheduler, scheduler.remove(&self.name))
                    } else {
                        Ok(0x8007_0002)
                    };
                    let after = scheduler.query(&self.name);
                    let code = removal?;
                    if after?.is_some() {
                        return Err(Failure::schtasks("verify_task_absent", code));
                    }
                    Ok((Status::Off, code))
                }
                Action::Status => self.status(scheduler, executable).map(|status| (status, 0)),
            }
        }

        fn reconcile(&self, scheduler: &impl Scheduler) -> Result<Option<String>, Failure> {
            let pending = scheduler.pending_mutation()?;
            // If the record has expired, start a new query after sampling that evidence.
            let expired = pending
                .as_ref()
                .is_some_and(|record| record.expired(scheduler.scheduler_time()));
            let xml = scheduler.query(&self.name)?;
            if let Some(pending) = pending {
                if !pending.mutation.observed(xml.as_deref()) && !expired {
                    return Err(Failure::uncertain("autostart_mutation_pending", 0));
                }
                scheduler.clear_mutation()?;
            }
            Ok(xml)
        }

        fn finish_mutation<T>(
            scheduler: &impl Scheduler,
            result: Result<T, Failure>,
        ) -> Result<T, Failure> {
            if result.as_ref().is_err_and(|failure| failure.is_uncertain()) {
                scheduler
                    .note_uncertain_mutation()
                    .map_err(Failure::with_uncertain_outcome)?;
                return result;
            }
            scheduler.clear_mutation()?;
            result
        }

        fn status(
            &self,
            scheduler: &impl Scheduler,
            executable: impl FnOnce() -> Result<String, Failure>,
        ) -> Result<Status, Failure> {
            match self.reconcile(scheduler)? {
                Some(xml) => read_status(&xml, self.sid, &executable()?, |account| {
                    scheduler.account_sid(account)
                }),
                None => Ok(Status::Off),
            }
        }
    }

    pub fn logged(
        action: Action,
        logger: &Logger,
        execute: impl FnOnce() -> Result<(Status, u32), Failure>,
    ) -> Result<Status, Failure> {
        match execute() {
            Ok((status, code)) => {
                if action != Action::Status {
                    logger.info(
                        if code == 0 {
                            "autostart_changed"
                        } else {
                            "autostart_unchanged"
                        },
                        &[
                            ("action", FieldValue::Str(action.code())),
                            ("schtasks_exit_code", FieldValue::U64(u64::from(code))),
                        ],
                    );
                }
                Ok(status)
            }
            Err(failure) => {
                logger.warn(
                    if failure.is_uncertain() {
                        "autostart_uncertain"
                    } else {
                        "autostart_failed"
                    },
                    &[
                        ("action", FieldValue::Str(action.code())),
                        ("stage", FieldValue::Str(failure.stage)),
                        (failure.code_kind, FieldValue::U64(u64::from(failure.code))),
                    ],
                );
                Err(failure)
            }
        }
    }

    fn task_xml(sid: &str, executable: &str, mutation_id: &str) -> String {
        let command = executable
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Source>{mutation_id}</Source></RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="User">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <Enabled>true</Enabled>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>
  </Settings>
  <Actions Context="User">
    <Exec><Command>&quot;{command}&quot;</Command><Arguments>--background</Arguments></Exec>
  </Actions>
</Task>
"#
        )
    }

    // schtasks exports a Task Scheduler-serialized document. Read only the elements used
    // for status, accepting absent default settings and both forms of an empty element.
    fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
        find_element(xml, tag).map(|(_, body, _)| body)
    }

    fn find_element<'a>(xml: &'a str, tag: &str) -> Option<(&'a str, &'a str, &'a str)> {
        let opener = format!("<{tag}");
        xml.match_indices(&opener)
            .find_map(|(index, _)| take_element(&xml[index..], tag))
    }

    fn take_element<'a>(xml: &'a str, tag: &str) -> Option<(&'a str, &'a str, &'a str)> {
        let after_name = xml.trim_start().strip_prefix('<')?.strip_prefix(tag)?;
        if !after_name.starts_with(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/')) {
            return None;
        }
        let (attributes, body) = after_name.split_once('>')?;
        if let Some(attributes) = attributes.strip_suffix('/') {
            return Some((attributes, "", body));
        }
        let closer = format!("</{tag}>");
        let (body, rest) = body.split_once(closer.as_str())?;
        Some((attributes, body, rest))
    }

    fn only_child<'a>(xml: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
        let (attributes, body, rest) = take_element(xml, tag)?;
        rest.trim().is_empty().then_some((attributes, body))
    }

    fn attribute<'a>(mut attributes: &'a str, name: &str) -> Option<&'a str> {
        while let Some((key, rest)) = attributes.split_once('=') {
            let value = rest.trim_start();
            let quote = value.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            let (value, remaining) = value[1..].split_once(quote)?;
            if key.trim() == name {
                return Some(value);
            }
            attributes = remaining;
        }
        None
    }

    fn unescape_xml(text: &str) -> Option<Cow<'_, str>> {
        if !text.contains('&') {
            return Some(Cow::Borrowed(text));
        }
        let mut remaining = text;
        let mut decoded = String::with_capacity(text.len());
        while let Some((prefix, entity)) = remaining.split_once('&') {
            decoded.push_str(prefix);
            let (entity, suffix) = entity.split_once(';')?;
            decoded.push(match entity {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                numeric => {
                    let number = numeric.strip_prefix('#')?;
                    let scalar = match number.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(scalar)?
                }
            });
            remaining = suffix;
        }
        decoded.push_str(remaining);
        Some(Cow::Owned(decoded))
    }

    fn read_status(
        xml: &str,
        sid: &str,
        executable: &str,
        account_sid: impl Fn(&str) -> Option<String>,
    ) -> Result<Status, Failure> {
        let invalid = || Failure::schtasks("task_xml_invalid", 0);
        let task = element(xml, "Task").ok_or_else(invalid)?;
        let field = |body, tag| element(body, tag).map(str::trim);
        // Task Scheduler stores the logon trigger's user as `COMPUTER\user` even when it was
        // registered by SID, so accept any account name that resolves to this SID.
        let is_this_user = |user: Option<&str>| {
            user.is_some_and(|user| {
                user == sid
                    || unescape_xml(user)
                        .filter(|account| !account.is_empty())
                        .and_then(|account| account_sid(&account))
                        .is_some_and(|resolved| resolved == sid)
            })
        };
        let disabled = |body| matches!(field(body, "Enabled"), Some("false" | "0"));
        if element(task, "Settings").is_some_and(disabled) {
            return Ok(Status::Off);
        }
        let Some((_, trigger)) =
            element(task, "Triggers").and_then(|triggers| only_child(triggers, "LogonTrigger"))
        else {
            return Ok(Status::Modified);
        };
        if disabled(trigger) {
            return Ok(Status::Off);
        }
        let Some((actions, exec)) =
            find_element(task, "Actions").and_then(|(attributes, actions, _)| {
                only_child(actions, "Exec").map(|(_, exec)| (attributes, exec))
            })
        else {
            return Ok(Status::Modified);
        };
        let Some(command) = field(exec, "Command") else {
            return Ok(Status::Modified);
        };
        let command = unescape_xml(command).ok_or_else(invalid)?;
        let path = command
            .strip_prefix('"')
            .and_then(|path| path.strip_suffix('"'))
            .unwrap_or(&command);
        let principal =
            element(task, "Principals").and_then(|principals| only_child(principals, "Principal"));
        let expected_principal = principal.is_some_and(|(attributes, principal)| {
            is_this_user(field(principal, "UserId"))
                && field(principal, "GroupId").is_none()
                && field(principal, "LogonType") == Some("InteractiveToken")
                && field(principal, "RunLevel").is_none_or(|level| level == "LeastPrivilege")
                && attribute(actions, "Context")
                    .is_none_or(|context| attribute(attributes, "id") == Some(context))
        });
        let expected_trigger = is_this_user(field(trigger, "UserId"))
            && field(trigger, "Delay").is_none_or(|delay| delay == "PT0S")
            && ["Repetition", "StartBoundary", "EndBoundary"]
                .iter()
                .all(|tag| element(trigger, tag).is_none());
        // Older registrations omitted Arguments. Recognize them only after
        // the same principal, trigger and executable checks as current tasks.
        let unexpected = |tag, allowed: &str| {
            find_element(exec, tag).is_some_and(|(_, body, rest)| {
                element(rest, tag).is_some()
                    || unescape_xml(body)
                        .is_none_or(|value| !value.trim().is_empty() && value != allowed)
            })
        };
        let has_extra_exec_fields =
            unexpected("Arguments", "--background") || unexpected("WorkingDirectory", "");
        Ok(
            if !expected_principal
                || !expected_trigger
                || has_extra_exec_fields
                || path.contains('%')
            {
                Status::Modified
            } else if same_executable(path, executable) {
                Status::On
            } else {
                Status::PointsElsewhere
            },
        )
    }

    #[cfg(windows)]
    fn same_executable(left: &str, right: &str) -> bool {
        use windows_sys::Win32::Foundation::TRUE;
        use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

        let left: Vec<_> = left.encode_utf16().collect();
        let right: Vec<_> = right.encode_utf16().collect();
        // SAFETY: Both slices remain live and their lengths are bounded by Windows path
        // length and the scheduler XML capture limit.
        unsafe {
            CompareStringOrdinal(
                left.as_ptr(),
                left.len() as i32,
                right.as_ptr(),
                right.len() as i32,
                TRUE,
            ) == CSTR_EQUAL
        }
    }

    #[cfg(not(windows))]
    fn same_executable(left: &str, right: &str) -> bool {
        left.to_lowercase() == right.to_lowercase()
    }
}

#[cfg(test)]
pub mod test_support {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::time::{Duration, SystemTime};

    #[derive(Default)]
    pub struct FakeScheduler {
        pub tasks: RefCell<HashMap<String, String>>,
        pub queries: Cell<usize>,
        pub removals: Cell<usize>,
        pub defer_next_create: Cell<bool>,
        pub ignore_removal: Cell<bool>,
        pub timeout_after_removal: Cell<bool>,
        /// Account names by SID. A logon trigger registered for one of these SIDs is stored
        /// under its account name, as Task Scheduler does.
        pub accounts: RefCell<HashMap<String, String>>,
        deferred_create: RefCell<Option<(String, String)>>,
        pending: RefCell<Option<PendingRecord>>,
        next_id: Cell<usize>,
        elapsed: Cell<Duration>,
        boot: Cell<Option<SystemTime>>,
    }

    impl FakeScheduler {
        pub fn advance_time(&self, duration: Duration) {
            self.elapsed.set(self.elapsed.get() + duration);
        }

        pub fn reboot(&self) {
            self.boot.set(Some(self.scheduler_time().now));
            self.deferred_create.take();
        }

        fn stored_form(&self, xml: &str) -> String {
            let accounts = self.accounts.borrow();
            let Some((head, rest)) = xml.split_once("<LogonTrigger>") else {
                return xml.to_owned();
            };
            let Some((trigger, tail)) = rest.split_once("</LogonTrigger>") else {
                return xml.to_owned();
            };
            let trigger = accounts
                .iter()
                .fold(trigger.to_owned(), |trigger, (sid, account)| {
                    trigger.replace(
                        &format!("<UserId>{sid}</UserId>"),
                        &format!("<UserId>{account}</UserId>"),
                    )
                });
            format!("{head}<LogonTrigger>{trigger}</LogonTrigger>{tail}")
        }

        pub fn land_deferred_create(&self) {
            let (name, xml) = self.deferred_create.take().expect("deferred create");
            self.tasks.borrow_mut().insert(name, xml);
        }
    }

    impl Scheduler for FakeScheduler {
        fn query(&self, name: &str) -> Result<Option<String>, Failure> {
            self.queries.set(self.queries.get() + 1);
            Ok(self.tasks.borrow().get(name).cloned())
        }

        fn create_or_replace(&self, name: &str, xml: &str) -> Result<(), Failure> {
            let xml = self.stored_form(xml);
            if self.defer_next_create.replace(false) {
                self.deferred_create.replace(Some((name.to_owned(), xml)));
                // Distinguish the write-ahead timestamp from the timeout timestamp.
                self.advance_time(Duration::from_secs(1));
                return Err(Failure::uncertain("create_task", 1460));
            }
            self.tasks.borrow_mut().insert(name.to_owned(), xml);
            Ok(())
        }

        fn remove(&self, name: &str) -> Result<u32, Failure> {
            self.removals.set(self.removals.get() + 1);
            if self.ignore_removal.get() {
                return Ok(0);
            }
            let existed = self.tasks.borrow_mut().remove(name).is_some();
            if self.timeout_after_removal.replace(false) {
                return Err(Failure::uncertain("delete_task", 1460));
            }
            Ok(if existed { 0 } else { 0x8007_0002 })
        }

        fn pending_mutation(&self) -> Result<Option<PendingRecord>, Failure> {
            Ok(self.pending.borrow().clone())
        }

        fn scheduler_time(&self) -> SchedulerTime {
            SchedulerTime {
                now: SystemTime::UNIX_EPOCH + self.elapsed.get(),
                boot: self.boot.get(),
            }
        }

        fn record_mutation(&self, action: Action) -> Result<PendingMutation, Failure> {
            let pending = match action {
                Action::On => {
                    let id = self.next_id.get() + 1;
                    self.next_id.set(id);
                    PendingMutation::Create(format!("test-mutation-{id}"))
                }
                Action::Off => PendingMutation::Remove,
                Action::Status => unreachable!(),
            };
            self.pending.replace(Some(PendingRecord {
                mutation: pending.clone(),
                recorded_at: self.scheduler_time().now,
            }));
            Ok(pending)
        }

        fn note_uncertain_mutation(&self) -> Result<(), Failure> {
            self.pending
                .borrow_mut()
                .as_mut()
                .expect("pending mutation")
                .recorded_at = self.scheduler_time().now;
            Ok(())
        }

        fn clear_mutation(&self) -> Result<(), Failure> {
            self.pending.replace(None);
            Ok(())
        }

        fn account_sid(&self, account: &str) -> Option<String> {
            self.accounts
                .borrow()
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(account))
                .map(|(sid, _)| sid.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::FakeScheduler;
    use super::*;
    use crate::log::Logger;
    use crate::tray::AutostartItem;
    use std::time::Duration;

    const SID: &str = "S-1-5-21-100-200-300-1001";
    const NAME: &str = r"\PowerTamer\PowerTamer (S-1-5-21-100-200-300-1001)";
    const EXE: &str = r"C:\Example & co\Démarrage\PowerTamer.exe";
    const MOVED: &str = r"C:\New PowerTamer\PowerTamer.exe";

    #[test]
    fn registers_a_limited_per_user_logon_task_with_the_exact_quoted_path() {
        let fake = FakeScheduler::default();
        Task::new(SID)
            .execute(&fake, Action::On, || Ok(EXE.to_owned()))
            .unwrap();
        let tasks = fake.tasks.borrow();
        let xml = &tasks[NAME];
        let logon = xml
            .split_once("<LogonTrigger>")
            .unwrap()
            .1
            .split_once("</LogonTrigger>")
            .unwrap()
            .0;
        let principal = xml
            .split_once("<Principal id=\"User\">")
            .unwrap()
            .1
            .split_once("</Principal>")
            .unwrap()
            .0;
        for section in [logon, principal] {
            assert!(section.contains(&format!("<UserId>{SID}</UserId>")));
        }
        for setting in [
            "<LogonType>InteractiveToken</LogonType>",
            "<RunLevel>LeastPrivilege</RunLevel>",
            "<Enabled>true</Enabled>",
            "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
            "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
            "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
            "<RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>",
            r"<Exec><Command>&quot;C:\Example &amp; co\Démarrage\PowerTamer.exe&quot;</Command><Arguments>--background</Arguments></Exec>",
        ] {
            assert!(xml.contains(setting), "missing {setting}");
        }
        assert!(logon.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert_eq!(
            xml.matches("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>")
                .count(),
            2
        );
    }

    #[test]
    fn reads_off_on_elsewhere_and_repairs_the_task_for_only_this_sid() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let other = Task::new("S-1-5-21-100-200-300-1002");
        let run = |action, exe: &str| {
            task.execute(&fake, action, || Ok(exe.to_owned()))
                .unwrap()
                .0
        };
        assert_eq!(run(Action::Status, EXE), Status::Off);
        assert_eq!(run(Action::On, EXE), Status::On);
        assert_eq!(run(Action::Status, EXE), Status::On);
        assert_eq!(run(Action::Status, MOVED), Status::PointsElsewhere);
        other
            .execute(&fake, Action::On, || Ok(EXE.to_owned()))
            .unwrap();
        assert_eq!(run(Action::On, MOVED), Status::On);
        assert_eq!(run(Action::Status, MOVED), Status::On);
        assert_eq!(run(Action::Status, EXE), Status::PointsElsewhere);
        assert_eq!(fake.tasks.borrow().len(), 2);
        assert_eq!(run(Action::Off, MOVED), Status::Off);
        assert_eq!(run(Action::Off, MOVED), Status::Off);
        assert_eq!(run(Action::Status, MOVED), Status::Off);
        assert_eq!(
            other
                .execute(&fake, Action::Status, || Ok(EXE.to_owned()))
                .unwrap()
                .0,
            Status::On
        );
    }

    #[test]
    fn reads_native_xml_defaults_and_disablement() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let status = || task.execute(&fake, Action::Status, || Ok(EXE.to_owned()));
        let definition = format!(
            r"<Task><Triggers><LogonTrigger><UserId>{SID}</UserId></LogonTrigger></Triggers><Principals><Principal id='User'><UserId>{SID}</UserId><LogonType>InteractiveToken</LogonType></Principal></Principals><Actions Context='User'><Exec><Command>C:\Example &#38; co\D&#xE9;marrage\PowerTamer.exe</Command><Arguments /></Exec></Actions></Task>"
        );
        fake.create_or_replace(NAME, &definition).unwrap();
        assert_eq!(status(), Ok((Status::On, 0)));
        fake.create_or_replace(
            NAME,
            &definition.replace(
                "</Task>",
                "<Settings><Enabled>false</Enabled></Settings></Task>",
            ),
        )
        .unwrap();
        assert_eq!(status(), Ok((Status::Off, 0)));
        fake.create_or_replace(
            NAME,
            &definition.replace("<LogonTrigger>", "<LogonTrigger><Enabled>0</Enabled>"),
        )
        .unwrap();
        assert_eq!(status(), Ok((Status::Off, 0)));
        fake.create_or_replace(NAME, &definition.replace("&#38;", "&broken;"))
            .unwrap();
        assert_eq!(status(), Err(Failure::schtasks("task_xml_invalid", 0)));
    }

    #[test]
    fn menu_open_reads_external_changes_and_repairs_a_moved_task_when_selected() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let execute = |action| {
            task.execute(&fake, action, || Ok(EXE.to_owned()))
                .map(|(status, _)| status)
        };
        let open = || AutostartItem::on_menu_open(|| execute(Action::Status));
        let first = open();
        assert!(!first.checked());
        assert_eq!(first.action(), Some(Action::On));

        execute(Action::On).unwrap();
        let second = open();
        assert!(second.checked());
        assert_eq!(second.action(), Some(Action::Off));

        task.execute(&fake, Action::On, || Ok(MOVED.to_owned()))
            .unwrap();
        let moved = open();
        assert!(!moved.checked());
        execute(moved.action().unwrap()).unwrap();
        assert!(open().checked());
        assert_eq!(fake.queries.get(), 10);

        let failure = AutostartItem::on_menu_open(|| Err(Failure::os("query_task", 5)));
        assert!(!failure.checked());
        assert_eq!(failure.action(), None);
    }

    #[test]
    fn moved_task_has_an_explanation_and_an_enable_action_in_the_tray() {
        let item = AutostartItem::on_menu_open(|| Ok(Status::PointsElsewhere));
        assert!(!item.checked());
        assert_eq!(item.action(), Some(Action::On));
        assert_eq!(
            item.status_key(),
            Some("tray-status-autostart-points-elsewhere")
        );
    }

    #[test]
    fn reports_scheduler_failures_with_the_full_numeric_code() {
        let logger = Logger::open_or_degraded(None);
        let failure = Failure::schtasks("create_task", 0x8007_0005);
        assert_eq!(logged(Action::On, &logger, || Err(failure)), Err(failure));
        assert_eq!(
            failure.line(),
            "status=failed reason=create_task schtasks_exit_code=2147942405"
        );
    }

    #[test]
    fn disable_waits_for_the_timed_out_create_before_reporting_off() {
        for existing in [false, true] {
            let fake = FakeScheduler::default();
            let executable = || Ok(EXE.to_owned());
            if existing {
                Task::new(SID)
                    .execute(&fake, Action::On, executable)
                    .unwrap();
            }
            fake.defer_next_create.set(true);
            let failure = Task::new(SID)
                .execute(&fake, Action::On, executable)
                .unwrap_err();
            assert_eq!(
                failure.line(),
                "status=uncertain reason=create_task os_error=1460 retry=later"
            );
            let off = || Task::new(SID).execute(&fake, Action::Off, executable);
            fake.advance_time(PENDING_MUTATION_BOUND - Duration::from_secs(1));
            assert_eq!(
                off(),
                Err(Failure::uncertain("autostart_mutation_pending", 0))
            );
            assert_eq!(fake.removals.get(), 0);
            fake.land_deferred_create();
            assert_eq!(off(), Ok((Status::Off, 0)));
            assert!(!fake.tasks.borrow().contains_key(NAME));
        }
    }

    #[test]
    fn disable_retires_an_unobserved_create_after_the_bound_when_the_task_is_absent() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        fake.defer_next_create.set(true);
        assert_eq!(
            task.execute(&fake, Action::On, executable),
            Err(Failure::uncertain("create_task", 1460))
        );
        fake.advance_time(PENDING_MUTATION_BOUND + Duration::from_millis(1));
        assert_eq!(
            task.execute(&fake, Action::Off, executable)
                .map(|(status, _)| status),
            Ok(Status::Off)
        );
        assert_eq!(fake.pending_mutation(), Ok(None));
        assert_eq!(fake.removals.get(), 0);
        assert!(!fake.tasks.borrow().contains_key(NAME));
    }

    #[test]
    fn disable_keeps_an_unobserved_create_at_the_bound_even_when_the_task_is_absent() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        fake.defer_next_create.set(true);
        assert_eq!(
            task.execute(&fake, Action::On, executable),
            Err(Failure::uncertain("create_task", 1460))
        );
        let pending = fake.pending_mutation().unwrap().unwrap();
        fake.advance_time(PENDING_MUTATION_BOUND);
        assert_eq!(
            task.execute(&fake, Action::Off, executable),
            Err(Failure::uncertain("autostart_mutation_pending", 0))
        );
        assert_eq!(fake.pending_mutation(), Ok(Some(pending)));
        assert_eq!(fake.removals.get(), 0);
    }

    #[test]
    fn disable_retires_an_unobserved_create_after_a_reboot_within_the_bound() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        fake.defer_next_create.set(true);
        assert_eq!(
            task.execute(&fake, Action::On, executable),
            Err(Failure::uncertain("create_task", 1460))
        );
        fake.advance_time(Duration::from_secs(1));
        fake.reboot();
        assert_eq!(
            task.execute(&fake, Action::Off, executable)
                .map(|(status, _)| status),
            Ok(Status::Off)
        );
        assert_eq!(fake.pending_mutation(), Ok(None));
    }

    #[test]
    fn disable_queries_at_the_end_but_reports_a_delete_timeout_as_uncertain() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        task.execute(&fake, Action::On, executable).unwrap();
        fake.timeout_after_removal.set(true);
        let queries = fake.queries.get();
        assert_eq!(
            task.execute(&fake, Action::Off, executable),
            Err(Failure::uncertain("delete_task", 1460))
        );
        assert_eq!(fake.queries.get(), queries + 2);
        assert_eq!(
            task.execute(&fake, Action::Status, executable),
            Ok((Status::Off, 0))
        );
    }

    #[test]
    fn reads_legacy_registrations_without_mutating_them_and_marks_explicit_re_registration() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let run = |action| {
            task.execute(&fake, action, || Ok(EXE.to_owned()))
                .unwrap()
                .0
        };
        let marker = "<Arguments>--background</Arguments>";
        assert_eq!(run(Action::On), Status::On);
        let legacy = fake.tasks.borrow()[NAME].replace(marker, "");
        for (definition, expected) in [
            (
                legacy.replace("<Enabled>true</Enabled>", "<Enabled>false</Enabled>"),
                Status::Off,
            ),
            (legacy, Status::On),
        ] {
            fake.tasks
                .borrow_mut()
                .insert(NAME.to_owned(), definition.clone());
            assert_eq!(run(Action::Status), expected);
            assert_eq!(fake.tasks.borrow()[NAME], definition);
        }
        assert_eq!(run(Action::On), Status::On);
        assert_eq!(fake.tasks.borrow()[NAME].matches(marker).count(), 1);
    }

    #[test]
    fn status_reports_case_insensitive_paths_and_stable_codes() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        task.execute(&fake, Action::On, || Ok(EXE.to_owned()))
            .unwrap();
        for (executable, code) in [
            (r"c:\example & CO\DÉMARRAGE\powertamer.EXE", "on"),
            (MOVED, "points_elsewhere"),
        ] {
            let (status, _) = task
                .execute(&fake, Action::Status, || Ok(executable.to_owned()))
                .unwrap();
            assert_eq!(status.code(), code);
        }
    }

    #[test]
    fn status_marks_changes_to_the_principal_trigger_or_action_as_modified() {
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        task.execute(&fake, Action::On, executable).unwrap();
        let definition = fake.tasks.borrow()[NAME].clone();
        for (field, replacement) in [
            ("LeastPrivilege", "HighestAvailable"),
            ("InteractiveToken", "Password"),
            ("<Principal id=\"User\">", "<Principal id=\"Other\">"),
            ("</LogonTrigger>", "</LogonTrigger><BootTrigger />"),
            ("<LogonTrigger>", "<LogonTrigger><Delay>PT2M</Delay>"),
            (
                "</Exec>",
                "</Exec><Exec><Command>other.exe</Command></Exec>",
            ),
            ("--background", "--background --uninstall"),
            ("--background", "--uninstall"),
            ("--background", "--background "),
            ("</Exec>", "<Arguments>--uninstall</Arguments></Exec>"),
        ] {
            let edited = definition.replace(field, replacement);
            fake.create_or_replace(NAME, &edited).unwrap();
            let (status, _) = task.execute(&fake, Action::Status, executable).unwrap();
            assert_eq!(status.code(), "modified", "{field}");
            let item = AutostartItem::on_menu_open(|| Ok(status));
            assert!(!item.checked());
            assert_eq!(item.action(), Some(Action::On));
            assert_eq!(item.status_key(), Some("tray-status-autostart-modified"));
        }
        let other_sid = "S-1-5-21-100-200-300-1002";
        for from_trigger in [true, false] {
            let edited = if from_trigger {
                definition.replacen(SID, other_sid, 1)
            } else {
                definition.replace(
                    &format!("<Principal id=\"User\">\n      <UserId>{SID}"),
                    &format!("<Principal id=\"User\">\n      <UserId>{other_sid}"),
                )
            };
            assert_ne!(edited, definition);
            fake.create_or_replace(NAME, &edited).unwrap();
            assert_eq!(
                task.execute(&fake, Action::Status, executable),
                Ok((Status::Modified, 0))
            );
        }
    }

    #[test]
    fn enable_accepts_a_trigger_user_stored_by_account_name() {
        let fake = FakeScheduler::default();
        fake.accounts
            .borrow_mut()
            .insert(SID.to_owned(), r"EXAMPLE-PC\example".to_owned());
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        assert_eq!(
            task.execute(&fake, Action::On, executable),
            Ok((Status::On, 0))
        );
        let definition = fake.tasks.borrow()[NAME].clone();
        assert!(definition.contains(r"<UserId>EXAMPLE-PC\example</UserId>"));
        let (status, _) = task.execute(&fake, Action::Status, executable).unwrap();
        let item = AutostartItem::on_menu_open(|| Ok(status));
        assert!(item.checked());
        assert_eq!(item.status_key(), None);
        assert_eq!(item.action(), Some(Action::Off));

        fake.accounts.borrow_mut().insert(
            "S-1-5-21-100-200-300-1002".to_owned(),
            r"EXAMPLE-PC\other".to_owned(),
        );
        for account in [r"EXAMPLE-PC\other", r"EXAMPLE-PC\unknown", ""] {
            fake.tasks.borrow_mut().insert(
                NAME.to_owned(),
                definition.replace(
                    r"<UserId>EXAMPLE-PC\example</UserId>",
                    &format!("<UserId>{account}</UserId>"),
                ),
            );
            assert_eq!(
                task.execute(&fake, Action::Status, executable),
                Ok((Status::Modified, 0)),
                "{account}"
            );
        }
    }

    #[test]
    fn accepts_a_principal_user_stored_by_account_name() {
        let fake = FakeScheduler::default();
        fake.accounts
            .borrow_mut()
            .insert(SID.to_owned(), r"EXAMPLE-PC\example".to_owned());
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        assert_eq!(
            task.execute(&fake, Action::On, executable),
            Ok((Status::On, 0))
        );
        let definition = fake.tasks.borrow()[NAME].clone();
        let principal = format!("<UserId>{SID}</UserId>");
        assert!(
            definition.contains(&principal),
            "only the principal still holds the SID"
        );
        fake.tasks.borrow_mut().insert(
            NAME.to_owned(),
            definition.replacen(&principal, r"<UserId>EXAMPLE-PC\example</UserId>", 1),
        );
        assert_eq!(
            task.execute(&fake, Action::Status, executable),
            Ok((Status::On, 0))
        );
    }

    #[test]
    fn reads_a_task_scheduler_export_of_its_own_task_as_on() {
        // Shape of `schtasks /Query /XML` for a task this module registered: defaults dropped,
        // settings reordered, and the trigger's user rewritten to its account name.
        let export = format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Source>PowerTamer-00000000-0000-0000-0000000000000000</Source>
    <URI>{NAME}</URI>
  </RegistrationInfo>
  <Principals>
    <Principal id="User">
      <UserId>{SID}</UserId>
      <LogonType>InteractiveToken</LogonType>
    </Principal>
  </Principals>
  <Settings>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <RestartOnFailure>
      <Count>3</Count>
      <Interval>PT1M</Interval>
    </RestartOnFailure>
    <IdleSettings>
      <StopOnIdleEnd>true</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
  </Settings>
  <Triggers>
    <LogonTrigger>
      <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
      <UserId>EXAMPLE-PC\example</UserId>
    </LogonTrigger>
  </Triggers>
  <Actions Context="User">
    <Exec>
      <Command>"C:\Example &amp; co\Démarrage\PowerTamer.exe"</Command>
    </Exec>
  </Actions>
</Task>
"#
        );
        let fake = FakeScheduler::default();
        let task = Task::new(SID);
        let status = || task.execute(&fake, Action::Status, || Ok(EXE.to_owned()));
        fake.tasks.borrow_mut().insert(NAME.to_owned(), export);
        assert_eq!(status(), Ok((Status::Modified, 0)));
        fake.accounts
            .borrow_mut()
            .insert(SID.to_owned(), r"example-pc\EXAMPLE".to_owned());
        assert_eq!(status(), Ok((Status::On, 0)));
    }

    #[test]
    fn registration_refuses_percent_paths_before_contacting_the_scheduler() {
        let fake = FakeScheduler::default();
        let result = Task::new(SID).execute(&fake, Action::On, || {
            Ok(r"C:\Example\%USERNAME%\powertamer.exe".to_owned())
        });
        assert_eq!(result.unwrap_err().stage, PATH_CONTAINS_PERCENT);
        assert!(fake.tasks.borrow().is_empty());
        assert_eq!(fake.queries.get(), 0);
    }

    #[test]
    fn task_changes_fail_when_readback_does_not_match_the_write() {
        #[derive(Default)]
        struct IgnoredWrites(FakeScheduler);

        impl Scheduler for IgnoredWrites {
            fn query(&self, name: &str) -> Result<Option<String>, Failure> {
                self.0.query(name)
            }

            fn create_or_replace(&self, _name: &str, _xml: &str) -> Result<(), Failure> {
                Ok(())
            }

            fn remove(&self, _name: &str) -> Result<u32, Failure> {
                Ok(0)
            }

            fn pending_mutation(&self) -> Result<Option<PendingRecord>, Failure> {
                self.0.pending_mutation()
            }

            fn scheduler_time(&self) -> SchedulerTime {
                self.0.scheduler_time()
            }

            fn record_mutation(&self, action: Action) -> Result<PendingMutation, Failure> {
                self.0.record_mutation(action)
            }

            fn clear_mutation(&self) -> Result<(), Failure> {
                self.0.clear_mutation()
            }

            fn note_uncertain_mutation(&self) -> Result<(), Failure> {
                self.0.note_uncertain_mutation()
            }

            fn account_sid(&self, account: &str) -> Option<String> {
                self.0.account_sid(account)
            }
        }

        let scheduler = IgnoredWrites::default();
        let task = Task::new(SID);
        let executable = || Ok(EXE.to_owned());
        assert_eq!(
            task.execute(&scheduler, Action::On, executable),
            Err(Failure::schtasks("verify_task_enabled", 0))
        );
        task.execute(&scheduler.0, Action::On, executable).unwrap();
        assert_eq!(
            task.execute(&scheduler, Action::Off, executable),
            Err(Failure::schtasks("verify_task_absent", 0))
        );
        assert_eq!(scheduler.0.queries.get(), 6);
    }
}
