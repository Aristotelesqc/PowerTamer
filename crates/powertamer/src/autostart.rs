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

    impl Action {
        const fn code(self) -> &'static str {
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
    }

    impl Status {
        pub const fn code(self) -> &'static str {
            match self {
                Self::On => "on",
                Self::Off => "off",
                Self::PointsElsewhere => "points elsewhere",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Failure {
        pub stage: &'static str,
        code_kind: &'static str,
        code: u32,
    }

    impl Failure {
        pub const fn schtasks(stage: &'static str, code: u32) -> Self {
            Self {
                stage,
                code_kind: "schtasks_exit_code",
                code,
            }
        }

        pub const fn os(stage: &'static str, code: u32) -> Self {
            Self {
                stage,
                code_kind: "os_error",
                code,
            }
        }

        pub fn line(self) -> String {
            format!(
                "status=failed reason={} {}={}",
                self.stage, self.code_kind, self.code
            )
        }
    }

    pub trait Scheduler {
        fn query(&self, name: &str) -> Result<Option<String>, Failure>;
        fn create_or_replace(&self, name: &str, xml: &str) -> Result<(), Failure>;
        /// Returns the scheduler exit code for a removed or already absent task.
        fn remove(&self, name: &str) -> Result<u32, Failure>;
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
                    let xml = task_xml(self.sid, &executable()?);
                    scheduler.create_or_replace(&self.name, &xml)?;
                    Ok((Status::On, 0))
                }
                Action::Off => scheduler.remove(&self.name).map(|code| (Status::Off, code)),
                Action::Status => match scheduler.query(&self.name)? {
                    Some(xml) => read_status(&xml, &executable()?).map(|status| (status, 0)),
                    None => Ok((Status::Off, 0)),
                },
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
                    "autostart_failed",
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

    fn task_xml(sid: &str, executable: &str) -> String {
        let command = executable
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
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
    <Exec><Command>&quot;{command}&quot;</Command></Exec>
  </Actions>
</Task>
"#
        )
    }

    // schtasks exports a Task Scheduler-serialized document. Read only the elements used
    // for status, accepting absent default settings and both forms of an empty element.
    fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
        let opener = format!("<{tag}");
        let closer = format!("</{tag}>");
        for (index, _) in xml.match_indices(&opener) {
            let after_name = &xml[index + opener.len()..];
            if !after_name.starts_with(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
            {
                continue;
            }
            let (attributes, body) = after_name.split_once('>')?;
            if attributes.ends_with('/') {
                return Some("");
            }
            return body.split_once(closer.as_str()).map(|(value, _)| value);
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

    fn read_status(xml: &str, executable: &str) -> Result<Status, Failure> {
        let invalid = || Failure::schtasks("task_xml_invalid", 0);
        let task = element(xml, "Task").ok_or_else(invalid)?;
        let trigger =
            element(task, "Triggers").and_then(|triggers| element(triggers, "LogonTrigger"));
        let disabled =
            |body| matches!(element(body, "Enabled").map(str::trim), Some("false" | "0"));
        if element(task, "Settings").is_some_and(disabled) || trigger.is_none_or(disabled) {
            return Ok(Status::Off);
        }
        let command = element(task, "Actions")
            .and_then(|actions| element(actions, "Exec"))
            .and_then(|exec| element(exec, "Command"))
            .and_then(|command| unescape_xml(command.trim()))
            .ok_or_else(invalid)?;
        let path = command
            .strip_prefix('"')
            .and_then(|path| path.strip_suffix('"'))
            .unwrap_or(&command);
        Ok(if path == executable {
            Status::On
        } else {
            Status::PointsElsewhere
        })
    }
}

#[cfg(test)]
pub mod test_support {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    #[derive(Default)]
    pub struct FakeScheduler {
        pub tasks: RefCell<HashMap<String, String>>,
        pub queries: Cell<usize>,
        pub removals: Cell<usize>,
    }

    impl Scheduler for FakeScheduler {
        fn query(&self, name: &str) -> Result<Option<String>, Failure> {
            self.queries.set(self.queries.get() + 1);
            Ok(self.tasks.borrow().get(name).cloned())
        }

        fn create_or_replace(&self, name: &str, xml: &str) -> Result<(), Failure> {
            self.tasks
                .borrow_mut()
                .insert(name.to_owned(), xml.to_owned());
            Ok(())
        }

        fn remove(&self, name: &str) -> Result<u32, Failure> {
            self.removals.set(self.removals.get() + 1);
            let existed = self.tasks.borrow_mut().remove(name).is_some();
            Ok(if existed { 0 } else { 0x8007_0002 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::FakeScheduler;
    use super::*;
    use crate::log::Logger;
    use crate::tray::AutostartItem;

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
            r"<Exec><Command>&quot;C:\Example &amp; co\Démarrage\PowerTamer.exe&quot;</Command></Exec>",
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
        let definition = r"<Task><Triggers><LogonTrigger /></Triggers><Actions Context='User'><Exec><Command>C:\Example &#38; co\D&#xE9;marrage\PowerTamer.exe</Command></Exec></Actions></Task>";
        fake.create_or_replace(NAME, definition).unwrap();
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
            &definition.replace(
                "<LogonTrigger />",
                "<LogonTrigger><Enabled>0</Enabled></LogonTrigger>",
            ),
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
        assert_eq!(fake.queries.get(), 4);

        let failure = AutostartItem::on_menu_open(|| Err(Failure::os("query_task", 5)));
        assert!(!failure.checked());
        assert_eq!(failure.action(), None);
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
}
