//! Embedded Fluent messages for native core surfaces.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use powertamer_contracts::catalog_files;
pub(crate) use powertamer_contracts::language::Catalog;
use powertamer_contracts::language::CatalogFiles;
#[cfg(windows)]
pub use powertamer_contracts::language::windows_ui_language;
#[cfg(any(windows, test))]
use unic_langid::LanguageIdentifier;

const CLI_HELP: &str = "cli-help";
const CLI: CatalogFiles = catalog_files!("cli.ftl");
#[cfg(any(windows, test))]
const KEEP_AWAKE_REASON: &str = "keep-awake-reason";
#[cfg(any(windows, test))]
const KEEP_AWAKE: CatalogFiles = catalog_files!("keep-awake.ftl");
#[cfg(any(windows, test))]
const TRAY: CatalogFiles = catalog_files!("tray.ftl");
#[cfg(all(powertamer_mock, any(windows, test)))]
const TRAY_MOCK: CatalogFiles = catalog_files!("tray-mock.ftl");

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LocalePreference(Option<Catalog>);

#[cfg(any(windows, test))]
impl LocalePreference {
    pub(crate) fn from_saved(saved: Option<&str>) -> Self {
        Self(
            saved
                .filter(|&tag| tag != "system")
                .filter(|tag| tag.parse::<LanguageIdentifier>().is_ok())
                .map(|tag| Catalog::or_english(Some(tag))),
        )
    }

    pub(crate) fn effective(
        self,
        system_language: impl FnOnce() -> Option<String>,
    ) -> &'static str {
        self.0
            .unwrap_or_else(|| Catalog::or_english(system_language().as_deref()))
            .tag()
    }
}

pub fn cli_help(tag: Option<&str>) -> String {
    resolve(CLI_HELP, Catalog::or_english(tag), &CLI, |_, _| {})
}

#[cfg(any(windows, test))]
pub fn keep_awake_reason(tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    resolve(
        KEEP_AWAKE_REASON,
        Catalog::or_english(tag),
        &KEEP_AWAKE,
        report,
    )
}

#[cfg(any(windows, test))]
pub fn tray_text(key: &str, tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    tray_text_with_monitor(key, tag, None, report)
}

#[cfg(any(windows, test))]
pub fn tray_text_with_monitor(
    key: &str,
    tag: Option<&str>,
    monitor: Option<&str>,
    report: impl FnMut(&str, &str),
) -> String {
    let catalog = Catalog::or_english(tag);
    let mut report = report;
    // An empty name means the monitor is unnamed: use the localized label instead.
    let unnamed = monitor
        .filter(|monitor| monitor.is_empty())
        .map(|_| resolve_args("tray-monitor-unnamed", catalog, &TRAY, None, &mut report));
    let monitor = unnamed.as_deref().or(monitor);
    let args = monitor.map(|monitor| {
        let mut args = FluentArgs::new();
        args.set("monitor", monitor);
        args
    });
    resolve_args(key, catalog, &TRAY, args.as_ref(), report)
}

#[cfg(all(powertamer_mock, any(windows, test)))]
pub fn tray_mock_text(key: &str, tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    resolve_args(key, Catalog::or_english(tag), &TRAY_MOCK, None, report)
}

#[cfg(all(powertamer_mock, any(windows, test)))]
pub fn tray_mock_product_tagged(
    exploratory: bool,
    pipe_tag: &str,
    locale_tag: Option<&str>,
    report: impl FnMut(&str, &str),
) -> String {
    let key = if exploratory {
        "tray-mock-product-exploratory-tagged"
    } else {
        "tray-mock-product-tagged"
    };
    let mut args = FluentArgs::new();
    args.set("tag", pipe_tag);
    resolve_args(
        key,
        Catalog::or_english(locale_tag),
        &TRAY_MOCK,
        Some(&args),
        report,
    )
}

fn resolve(
    key: &str,
    catalog: Catalog,
    files: &CatalogFiles,
    report: impl FnMut(&str, &str),
) -> String {
    resolve_args(key, catalog, files, None, report)
}

fn resolve_args(
    key: &str,
    catalog: Catalog,
    files: &CatalogFiles,
    args: Option<&FluentArgs<'_>>,
    mut report: impl FnMut(&str, &str),
) -> String {
    let mut attempt = |catalog: Catalog| match render(key, catalog.tag(), catalog.text(files), args)
    {
        Ok(text) => Some(text),
        Err(code) => {
            report(catalog.tag(), code);
            None
        }
    };
    if let Some(text) = attempt(catalog) {
        return text;
    }
    if catalog != Catalog::ENGLISH
        && let Some(text) = attempt(Catalog::ENGLISH)
    {
        return text;
    }
    key.to_owned()
}

fn render(
    key: &str,
    tag: &str,
    source: &str,
    args: Option<&FluentArgs<'_>>,
) -> Result<String, &'static str> {
    let language = tag.parse().map_err(|_| "locale_invalid")?;
    let resource = FluentResource::try_new(source.to_owned()).map_err(|_| "catalog_syntax")?;
    let mut bundle = FluentBundle::new(vec![language]);
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .map_err(|_| "catalog_duplicate_id")?;
    let message = bundle.get_message(key).ok_or("message_missing")?;
    let value = message.value().ok_or("message_value_missing")?;
    let mut errors = Vec::new();
    let formatted = bundle.format_pattern(value, args, &mut errors);
    if !errors.is_empty() || formatted.contains('\0') {
        return Err("message_resolution_failed");
    }
    Ok(formatted.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
    use std::collections::{BTreeSet, HashSet};

    const MONITOR_MESSAGES: [&str; 5] = [
        "tray-status-monitor-lost",
        "tray-status-monitor-failed",
        "tray-status-monitor-unknown",
        "tray-status-monitor-restore-unverified",
        "tray-balloon-monitor-lost",
    ];

    /// Letters below the East Asian scripts: those need a Latin letter after the label.
    fn is_typed_with_one_key(access_key: char) -> bool {
        access_key.is_alphabetic() && access_key < '\u{1100}'
    }

    fn french() -> Catalog {
        Catalog::matching("fr").unwrap()
    }

    #[test]
    fn empty_monitor_name_renders_the_localized_unnamed_label() {
        let no_error = |locale: &str, code: &str| panic!("{locale}: {code}");
        let english =
            tray_text_with_monitor("tray-status-monitor-lost", Some("en"), Some(""), no_error);
        assert!(english.contains("Unnamed monitor"), "{english}");
        let french =
            tray_text_with_monitor("tray-status-monitor-lost", Some("fr"), Some(""), no_error);
        assert!(french.contains("sans nom"), "{french}");
    }

    #[test]
    fn effective_locale_uses_windows_for_system_and_catalog_fallback_for_pinned_tags() {
        for saved in [None, Some("system"), Some("invalid!")] {
            let preference = LocalePreference::from_saved(saved);
            assert_eq!(preference.effective(|| Some("fr-CA".into())), "fr");
            assert_eq!(preference.effective(|| Some("en-US".into())), "en");
            assert_eq!(preference.effective(|| None), "en");
        }
        for (saved, expected) in [("fr", "fr"), ("fr-CA", "fr"), ("de-DE", "en")] {
            let preference = LocalePreference::from_saved(Some(saved));
            assert_eq!(preference.effective(|| Some("en-US".into())), expected);
            assert_eq!(
                preference.effective(|| panic!("pinned locale queried Windows")),
                expected
            );
        }
    }

    /// Native keys have a value, zero attributes and only their declared arguments, whatever plural
    /// or select forms the language needs.
    fn validate(source: &str) -> Result<(), &'static str> {
        validate_native(source, &[KEEP_AWAKE_REASON])
    }

    fn validate_native(source: &str, keys: &[&str]) -> Result<(), &'static str> {
        let resource = FluentResource::try_new(source.to_owned()).map_err(|_| "syntax")?;
        let mut found = HashSet::new();
        for entry in resource.entries() {
            let message = match entry {
                Entry::Message(message) if keys.contains(&message.id.name) => message,
                Entry::Comment(_) | Entry::GroupComment(_) | Entry::ResourceComment(_) => continue,
                _ => return Err("extra_id"),
            };
            if !found.insert(message.id.name) {
                return Err("duplicate_id");
            }
            let value = message.value.as_ref().ok_or("missing_value")?;
            let mut arguments = BTreeSet::new();
            collect_pattern(value, &mut arguments).ok_or("signature")?;
            let expected = MONITOR_MESSAGES
                .contains(&message.id.name)
                .then_some("monitor");
            if !message.attributes.is_empty() || arguments != BTreeSet::from_iter(expected) {
                return Err("signature");
            }
        }
        (found.len() == keys.len())
            .then_some(())
            .ok_or("missing_id")
    }

    /// The arguments of a pattern in all its variants, or `None` for what no native text may hold.
    fn collect_pattern<'a>(
        pattern: &Pattern<&'a str>,
        arguments: &mut BTreeSet<&'a str>,
    ) -> Option<()> {
        for element in &pattern.elements {
            match element {
                PatternElement::TextElement { value } if value.contains('\0') => return None,
                PatternElement::TextElement { .. } => {}
                PatternElement::Placeable { expression } => match expression {
                    Expression::Inline(InlineExpression::VariableReference { id }) => {
                        arguments.insert(id.name);
                    }
                    Expression::Select {
                        selector: InlineExpression::VariableReference { id },
                        variants,
                    } => {
                        arguments.insert(id.name);
                        for variant in variants {
                            collect_pattern(&variant.value, arguments)?;
                        }
                    }
                    _ => return None,
                },
            }
        }
        Some(())
    }

    #[test]
    fn embedded_catalogs_match_the_native_signature() {
        for catalog in Catalog::all() {
            assert_eq!(
                validate(catalog.text(&KEEP_AWAKE)),
                Ok(()),
                "locales/{}/keep-awake.ftl ({KEEP_AWAKE_REASON})",
                catalog.tag()
            );
        }
    }

    #[test]
    fn cli_help_catalogs_match_and_list_the_same_flags() {
        let flags = |text: &str| {
            text.split_whitespace()
                .filter(|token| token.starts_with("--"))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        for catalog in Catalog::all() {
            assert_eq!(validate_native(catalog.text(&CLI), &[CLI_HELP]), Ok(()));
        }
        let english = cli_help(None);
        assert_ne!(english, cli_help(Some("fr-CA")));
        for catalog in Catalog::all() {
            assert_eq!(flags(&english), flags(&cli_help(Some(catalog.tag()))));
        }
        assert!(flags(&english).contains(&"--help".to_owned()));
    }

    #[test]
    fn embedded_tray_catalogs_match_the_native_signature_and_use_distinct_mnemonics() {
        use crate::tray::MenuAction;

        let mut keys = vec![
            "tray-product",
            "tray-status-ready",
            "tray-status-keep-awake",
            "tray-status-monitor-attention",
            "tray-monitor-unnamed",
            "tray-status-journal-degraded",
            "tray-status-readonly",
            "tray-status-paused",
        ];
        keys.extend([
            "tray-status-keep-awake-toggle-failed",
            "tray-status-keep-awake-apply-failed",
            "tray-status-keep-awake-inactive",
            "tray-status-keep-awake-release-pending",
            "tray-status-autostart-unknown",
            "tray-status-autostart-modified",
            "tray-status-autostart-points-elsewhere",
            "tray-status-autostart-pending",
            "tray-status-autostart-failed",
            "tray-status-autostart-uncertain",
            "tray-status-autostart-uninstall-retry",
            "tray-status-autostart-busy-or-blocked",
            "tray-status-autostart-path-percent",
            "tray-status-ui-launch-failed",
        ]);
        let status_count = keys.len();
        keys.extend(MenuAction::all(false).map(MenuAction::key));
        keys.extend(MONITOR_MESSAGES);
        for catalog in Catalog::all() {
            let tag = catalog.tag();
            assert_eq!(
                validate_native(catalog.text(&TRAY), &keys),
                Ok(()),
                "locales/{tag}/tray.ftl"
            );
            let mut mnemonics = HashSet::new();
            for key in MONITOR_MESSAGES {
                let message =
                    tray_text_with_monitor(key, Some(tag), Some("Panel X"), |locale, code| {
                        panic!("{locale}: {code}")
                    });
                assert!(message.contains("Panel X"));
                assert!(!message.contains(['&', '\n']));
            }
            for key in keys.iter().take(status_count) {
                let text = tray_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
                assert!(!text.contains(['&', '\n']));
            }
            for item in MenuAction::all(false) {
                let text = tray_text(item.key(), Some(tag), |locale, code| {
                    panic!("{locale}: {code}")
                });
                assert_eq!(text.matches('&').count(), 1, "{tag}: {text}");
                let access_key = text.split_once('&').unwrap().1.chars().next().unwrap();
                assert!(is_typed_with_one_key(access_key));
                assert!(mnemonics.insert(access_key.to_lowercase().to_string()));
            }
        }
    }

    #[test]
    fn catalog_check_rejects_syntax_keys_duplicates_and_signature_drift() {
        let fixtures = [
            ("keep-awake-reason = {", "syntax"),
            ("", "missing_id"),
            ("keep-awake-reason = Text\nother = Extra", "extra_id"),
            (
                "keep-awake-reason = A\nkeep-awake-reason = B",
                "duplicate_id",
            ),
            ("keep-awake-reason =\n    .label = Label", "missing_value"),
            ("keep-awake-reason = Text\n    .label = Label", "signature"),
            ("keep-awake-reason = { $name }", "signature"),
            (
                "keep-awake-reason = { $count ->\n    *[other] { $nested }\n}",
                "signature",
            ),
            ("keep-awake-reason = { other }", "signature"),
        ];
        for (source, code) in fixtures {
            assert_eq!(validate(source), Err(code), "{source}");
        }
        // Forms that English does not have are not a different signature.
        let plural =
            "tray-status-monitor-lost = { $monitor ->\n    [few] A { $monitor }\n    *[other] B\n}";
        assert_eq!(
            validate_native(plural, &["tray-status-monitor-lost"]),
            Ok(())
        );
    }

    #[test]
    fn windows_language_uses_the_matching_base_catalog_or_english() {
        let no_error = |locale: &str, code: &str| panic!("{locale}: {code}");
        let french = render(KEEP_AWAKE_REASON, "fr", french().text(&KEEP_AWAKE), None).unwrap();
        let english = render(
            KEEP_AWAKE_REASON,
            "en",
            Catalog::ENGLISH.text(&KEEP_AWAKE),
            None,
        )
        .unwrap();
        assert_ne!(french, english);
        for tag in ["FR-ca", "fr-FR", "fr-Latn-CA"] {
            assert_eq!(keep_awake_reason(Some(tag), no_error), french);
        }
        for tag in [Some("en-GB"), Some("de-DE"), Some("???"), None] {
            assert_eq!(keep_awake_reason(tag, no_error), english);
        }
    }

    #[test]
    fn runtime_falls_back_on_missing_or_broken_messages_then_to_the_key() {
        for (broken, code) in [
            ("other = Text", "message_missing"),
            (
                "keep-awake-reason =\n    .label = Label",
                "message_value_missing",
            ),
            ("keep-awake-reason = { $arg }", "message_resolution_failed"),
            ("keep-awake-reason = { other }", "message_resolution_failed"),
            ("keep-awake-reason = {", "catalog_syntax"),
        ] {
            let mut files = [broken; Catalog::COUNT];
            files[0] = Catalog::ENGLISH.text(&KEEP_AWAKE);
            let mut errors = Vec::new();
            let text = resolve(KEEP_AWAKE_REASON, french(), &files, |locale, error| {
                errors.push((locale.to_owned(), error.to_owned()));
            });
            assert_eq!(
                text,
                render(
                    KEEP_AWAKE_REASON,
                    "en",
                    Catalog::ENGLISH.text(&KEEP_AWAKE),
                    None
                )
                .unwrap()
            );
            assert_eq!(errors, [("fr".to_owned(), code.to_owned())]);
            assert_eq!(
                resolve(
                    KEEP_AWAKE_REASON,
                    french(),
                    &[broken; Catalog::COUNT],
                    |_, _| {}
                ),
                KEEP_AWAKE_REASON
            );
        }
    }

    #[test]
    fn win32_text_has_no_fluent_isolation_marks() {
        let source = "keep-awake-reason = Texte { 12 } ici";
        assert_eq!(
            render(KEEP_AWAKE_REASON, "fr", source, None).unwrap(),
            "Texte 12 ici",
        );
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn embedded_mock_tray_catalogs_match_placeholders_and_use_distinct_mnemonics() {
        use crate::tray::MenuAction;

        let plain_keys = [
            "tray-mock-product",
            "tray-mock-product-exploratory",
            "tray-mock-tier-active",
            "tray-mock-tier-away",
            "tray-mock-tier-drowsy",
        ];
        let tagged_keys = [
            "tray-mock-product-tagged",
            "tray-mock-product-exploratory-tagged",
        ];
        let mock_commands = [
            "tray-mock-pause",
            "tray-mock-away",
            "tray-mock-drowsy",
            "tray-mock-switch-language",
            "tray-mock-settings",
        ];
        let shared_commands = [
            MenuAction::SetKeepAwake(false).key(),
            MenuAction::OpenLogs.key(),
            MenuAction::ToggleAutostart.key(),
            MenuAction::Quit.key(),
        ];

        for catalog in Catalog::all() {
            let tag = catalog.tag();
            let mut mnemonics = HashSet::new();
            for key in plain_keys {
                let text =
                    tray_mock_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
                assert!(!text.contains(['&', '\n']), "{tag}: {key}");
            }
            for exploratory in [false, true] {
                let text = tray_mock_product_tagged(exploratory, "preview-a", Some(tag), |l, c| {
                    panic!("{l}: {c}");
                });
                assert!(text.contains("preview-a"), "{tag}: {text}");
                assert!(!text.contains(['&', '\n']), "{tag}: {text}");
                let _ = tagged_keys;
            }
            for key in mock_commands {
                let text =
                    tray_mock_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
                assert_eq!(text.matches('&').count(), 1, "{tag}: {text}");
                let access_key = text.split_once('&').unwrap().1.chars().next().unwrap();
                assert!(is_typed_with_one_key(access_key), "{tag}: {text}");
                assert!(
                    mnemonics.insert(access_key.to_lowercase().to_string()),
                    "{tag}: duplicate mnemonic {access_key} in {text}"
                );
            }
            for key in shared_commands {
                let text = tray_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
                let access_key = text.split_once('&').unwrap().1.chars().next().unwrap();
                assert!(
                    mnemonics.insert(access_key.to_lowercase().to_string()),
                    "{tag}: mock mnemonic collision with {text}"
                );
            }
        }
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn real_tray_mock_launchers_use_distinct_mnemonics_and_valid_notices() {
        use crate::tray::MenuAction;

        let status_keys = [
            "tray-mock-status-launch-failed",
            "tray-mock-status-launch-timeout",
            "tray-mock-status-launch-unverified",
            "tray-mock-status-launch-updating",
            "tray-mock-status-breakaway-limited",
        ];

        for catalog in Catalog::all() {
            let tag = catalog.tag();
            let mut mnemonics = HashSet::new();
            for item in MenuAction::all(false) {
                let text = tray_text(item.key(), Some(tag), |locale, code| {
                    panic!("{locale}: {code}")
                });
                let access_key = text.split_once('&').unwrap().1.chars().next().unwrap();
                assert!(mnemonics.insert(access_key.to_lowercase().to_string()));
            }
            for item in MenuAction::mock_launch_actions() {
                let text = tray_mock_text(item.key(), Some(tag), |locale, code| {
                    panic!("{locale}: {code}")
                });
                assert_eq!(text.matches('&').count(), 1, "{tag}: {text}");
                let access_key = text.split_once('&').unwrap().1.chars().next().unwrap();
                assert!(is_typed_with_one_key(access_key), "{tag}: {text}");
                assert!(
                    mnemonics.insert(access_key.to_lowercase().to_string()),
                    "{tag}: duplicate mnemonic {access_key} in {text}"
                );
            }
            for key in status_keys {
                let text =
                    tray_mock_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
                assert!(!text.contains(['&', '\n']), "{tag}: {key}");
            }
        }
    }
}
