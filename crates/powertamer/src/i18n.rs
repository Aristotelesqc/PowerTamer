//! Embedded Fluent messages for native core surfaces.

#[cfg(all(powertamer_mock, any(windows, test)))]
use fluent_bundle::FluentArgs;
use fluent_bundle::{FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

const CLI_HELP: &str = "cli-help";
#[cfg(any(windows, test))]
const KEEP_AWAKE_REASON: &str = "keep-awake-reason";
#[cfg(any(windows, test))]
const EN: &str = include_str!("../../../locales/en/keep-awake.ftl");
#[cfg(any(windows, test))]
const FR: &str = include_str!("../../../locales/fr/keep-awake.ftl");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Catalog {
    English,
    French,
}

impl Catalog {
    fn for_locale(requested: &LanguageIdentifier) -> Self {
        match requested.language.as_str() {
            "fr" => Self::French,
            _ => Self::English,
        }
    }

    const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
        }
    }

    #[cfg(any(windows, test))]
    const fn source(self) -> &'static str {
        match self {
            Self::English => EN,
            Self::French => FR,
        }
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LocalePreference(Option<Catalog>);

#[cfg(any(windows, test))]
impl LocalePreference {
    pub(crate) fn from_saved(saved: Option<&str>) -> Self {
        Self(
            saved
                .filter(|&tag| tag != "system")
                .and_then(|tag| tag.parse().ok())
                .as_ref()
                .map(Catalog::for_locale),
        )
    }

    pub(crate) fn effective(
        self,
        system_language: impl FnOnce() -> Option<String>,
    ) -> &'static str {
        self.0
            .unwrap_or_else(|| catalog_for(system_language().as_deref()))
            .tag()
    }
}

pub fn cli_help(tag: Option<&str>) -> String {
    resolve(CLI_HELP, catalog_for(tag), cli_source, |_, _| {})
}

fn cli_source(catalog: Catalog) -> &'static str {
    match catalog {
        Catalog::English => include_str!("../../../locales/en/cli.ftl"),
        Catalog::French => include_str!("../../../locales/fr/cli.ftl"),
    }
}

#[cfg(any(windows, test))]
pub fn keep_awake_reason(tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    resolve(KEEP_AWAKE_REASON, catalog_for(tag), Catalog::source, report)
}

#[cfg(any(windows, test))]
pub fn tray_text(key: &str, tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    resolve(key, catalog_for(tag), tray_source, report)
}

#[cfg(any(windows, test))]
fn tray_source(catalog: Catalog) -> &'static str {
    match catalog {
        Catalog::English => include_str!("../../../locales/en/tray.ftl"),
        Catalog::French => include_str!("../../../locales/fr/tray.ftl"),
    }
}

#[cfg(all(powertamer_mock, any(windows, test)))]
pub fn tray_mock_text(key: &str, tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    resolve_with_args(key, catalog_for(tag), tray_mock_source, None, report)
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
    resolve_with_args(
        key,
        catalog_for(locale_tag),
        tray_mock_source,
        Some(&args),
        report,
    )
}

#[cfg(all(powertamer_mock, any(windows, test)))]
fn tray_mock_source(catalog: Catalog) -> &'static str {
    match catalog {
        Catalog::English => include_str!("../../../locales/en/tray-mock.ftl"),
        Catalog::French => include_str!("../../../locales/fr/tray-mock.ftl"),
    }
}

fn catalog_for(tag: Option<&str>) -> Catalog {
    // Keep the requested regional identifier separate from the catalog's plural rules.
    let requested: Option<LanguageIdentifier> = tag.and_then(|tag| tag.parse().ok());
    requested
        .as_ref()
        .map_or(Catalog::English, Catalog::for_locale)
}

fn resolve(
    key: &str,
    catalog: Catalog,
    source: impl Fn(Catalog) -> &'static str,
    report: impl FnMut(&str, &str),
) -> String {
    resolve_with_args(key, catalog, source, None, report)
}

fn resolve_with_args(
    key: &str,
    catalog: Catalog,
    source: impl Fn(Catalog) -> &'static str,
    args: Option<&fluent_bundle::FluentArgs<'_>>,
    mut report: impl FnMut(&str, &str),
) -> String {
    let mut attempt =
        |catalog: Catalog| match render_with_args(key, catalog.tag(), source(catalog), args) {
            Ok(text) => Some(text),
            Err(code) => {
                report(catalog.tag(), code);
                None
            }
        };
    if let Some(text) = attempt(catalog) {
        return text;
    }
    if catalog != Catalog::English
        && let Some(text) = attempt(Catalog::English)
    {
        return text;
    }
    key.to_owned()
}

#[cfg(test)]
fn render(key: &str, tag: &str, source: &str) -> Result<String, &'static str> {
    render_with_args(key, tag, source, None)
}

fn render_with_args(
    key: &str,
    tag: &str,
    source: &str,
    args: Option<&fluent_bundle::FluentArgs<'_>>,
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

#[cfg(windows)]
pub fn windows_ui_language() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

    let mut count = 0;
    let mut len = 0;
    // SAFETY: A null buffer and zero length query the required buffer size.
    let ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut len,
        )
    };
    if ok == 0 || len == 0 {
        return None;
    }
    let mut languages = vec![0; len as usize];
    // SAFETY: The buffer holds the requested number of UTF-16 code units.
    let ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            languages.as_mut_ptr(),
            &mut len,
        )
    };
    if ok == 0 || count == 0 {
        return None;
    }
    preferred_supported_language(languages.get(..len as usize)?)
}

#[cfg(any(windows, test))]
fn preferred_supported_language(languages: &[u16]) -> Option<String> {
    languages
        .split(|&unit| unit == 0)
        .take_while(|language| !language.is_empty())
        .filter_map(|language| String::from_utf16(language).ok())
        .find(|tag| {
            tag.parse::<LanguageIdentifier>()
                .is_ok_and(|locale| matches!(locale.language.as_str(), "en" | "fr"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_syntax::ast::{Entry, PatternElement};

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

    #[test]
    fn windows_preferences_use_the_first_supported_base_language() {
        for (list, expected) in [
            ("de-DE\0fr-CA\0en-US\0\0", Some("fr-CA")),
            ("de-DE\0en-GB\0fr-FR\0\0", Some("en-GB")),
            ("invalid!\0FR-Latn-CA\0\0", Some("FR-Latn-CA")),
            ("de-DE\0ja-JP\0\0", None),
            ("de-DE\0\0fr-FR\0", None),
        ] {
            let wide: Vec<_> = list.encode_utf16().collect();
            assert_eq!(preferred_supported_language(&wide).as_deref(), expected);
        }
    }

    /// Native keys have a value, zero attributes and an empty argument signature.
    /// Reject any placeable in this contract, including nested expressions and references.
    fn validate(source: &str) -> Result<(), &'static str> {
        validate_native(source, &[KEEP_AWAKE_REASON])
    }

    fn validate_native(source: &str, keys: &[&str]) -> Result<(), &'static str> {
        use std::collections::HashSet;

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
            if !message.attributes.is_empty()
                || value.elements.iter().any(|element| matches!(element, PatternElement::Placeable { .. }))
                || value.elements.iter().any(|element| {
                    matches!(element, PatternElement::TextElement { value } if value.contains('\0'))
                })
            {
                return Err("signature");
            }
        }
        (found.len() == keys.len())
            .then_some(())
            .ok_or("missing_id")
    }

    #[test]
    fn embedded_catalogs_match_the_native_signature() {
        for catalog in [Catalog::English, Catalog::French] {
            assert_eq!(
                validate(catalog.source()),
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
        for catalog in [Catalog::English, Catalog::French] {
            assert_eq!(validate_native(cli_source(catalog), &[CLI_HELP]), Ok(()));
        }
        let english = cli_help(None);
        let french = cli_help(Some("fr-CA"));
        assert_ne!(english, french);
        assert_eq!(flags(&english), flags(&french));
        assert!(flags(&english).contains(&"--help".to_owned()));
    }

    #[test]
    fn embedded_tray_catalogs_match_the_native_signature_and_use_distinct_mnemonics() {
        use crate::tray::MenuAction;
        use std::collections::HashSet;

        let mut keys = vec![
            "tray-product",
            "tray-status-ready",
            "tray-status-keep-awake",
            "tray-status-monitor-attention",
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
        ]);
        let status_count = keys.len();
        keys.extend(MenuAction::all(false).map(MenuAction::key));
        keys.push("tray-restore-monitors-journal-degraded");
        for catalog in [Catalog::English, Catalog::French] {
            let tag = catalog.tag();
            assert_eq!(
                validate_native(tray_source(catalog), &keys),
                Ok(()),
                "locales/{tag}/tray.ftl"
            );
            let mut mnemonics = HashSet::new();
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
                assert!(access_key.is_ascii_alphabetic());
                assert!(mnemonics.insert(access_key.to_ascii_lowercase()));
            }
            let text = |key| tray_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
            let unavailable = text("tray-restore-monitors-journal-degraded");
            assert_eq!(unavailable.matches('&').count(), 1, "{tag}: {unavailable}");
            let ordinary = text(MenuAction::RestoreMonitors.key());
            assert_eq!(
                unavailable.split_once('&').unwrap().1.chars().next(),
                ordinary.split_once('&').unwrap().1.chars().next(),
            );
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
    }

    #[test]
    fn windows_language_uses_the_matching_base_catalog_or_english() {
        let no_error = |locale: &str, code: &str| panic!("{locale}: {code}");
        let french = render(KEEP_AWAKE_REASON, "fr", FR).unwrap();
        let english = render(KEEP_AWAKE_REASON, "en", EN).unwrap();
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
            let source = |catalog| {
                if catalog == Catalog::French {
                    broken
                } else {
                    EN
                }
            };
            let mut errors = Vec::new();
            let text = resolve(
                KEEP_AWAKE_REASON,
                Catalog::French,
                source,
                |locale, error| {
                    errors.push((locale.to_owned(), error.to_owned()));
                },
            );
            assert_eq!(text, render(KEEP_AWAKE_REASON, "en", EN).unwrap());
            assert_eq!(errors, [("fr".to_owned(), code.to_owned())]);
            assert_eq!(
                resolve(KEEP_AWAKE_REASON, Catalog::French, |_| broken, |_, _| {}),
                KEEP_AWAKE_REASON
            );
        }
    }

    #[test]
    fn win32_text_has_no_fluent_isolation_marks() {
        let source = "keep-awake-reason = Texte { 12 } ici";
        assert_eq!(
            render(KEEP_AWAKE_REASON, "fr", source).unwrap(),
            "Texte 12 ici",
        );
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn embedded_mock_tray_catalogs_match_placeholders_and_use_distinct_mnemonics() {
        use crate::tray::MenuAction;
        use std::collections::HashSet;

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

        for catalog in [Catalog::English, Catalog::French] {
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
                assert!(access_key.is_ascii_alphabetic(), "{tag}: {text}");
                assert!(
                    mnemonics.insert(access_key.to_ascii_lowercase()),
                    "{tag}: duplicate mnemonic {access_key} in {text}"
                );
            }
            for key in shared_commands {
                let text = tray_text(key, Some(tag), |locale, code| panic!("{locale}: {code}"));
                let access_key = text.split_once('&').unwrap().1.chars().next().unwrap();
                assert!(
                    mnemonics.insert(access_key.to_ascii_lowercase()),
                    "{tag}: mock mnemonic collision with {text}"
                );
            }
        }
    }
}
