//! Embedded Fluent messages for native core surfaces.

use fluent_bundle::{FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

const KEEP_AWAKE_REASON: &str = "keep-awake-reason";
const EN: &str = include_str!("../../../locales/en/keep-awake.ftl");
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

    const fn source(self) -> &'static str {
        match self {
            Self::English => EN,
            Self::French => FR,
        }
    }
}

pub fn keep_awake_reason(tag: Option<&str>, report: impl FnMut(&str, &str)) -> String {
    // Keep the requested regional identifier separate from the catalog's plural rules.
    let requested: Option<LanguageIdentifier> = tag.and_then(|tag| tag.parse().ok());
    let catalog = requested
        .as_ref()
        .map_or(Catalog::English, Catalog::for_locale);
    resolve(KEEP_AWAKE_REASON, catalog, Catalog::source, report)
}

fn resolve(
    key: &str,
    catalog: Catalog,
    source: impl Fn(Catalog) -> &'static str,
    mut report: impl FnMut(&str, &str),
) -> String {
    let mut attempt = |catalog: Catalog| match render(key, catalog.tag(), source(catalog)) {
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

fn render(key: &str, tag: &str, source: &str) -> Result<String, &'static str> {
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
    let formatted = bundle.format_pattern(value, None, &mut errors);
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

    /// The sole native key has a value, zero attributes and an empty argument signature.
    /// Reject any placeable in this contract, including nested expressions and references.
    fn validate(source: &str) -> Result<(), &'static str> {
        let resource = FluentResource::try_new(source.to_owned()).map_err(|_| "syntax")?;
        let mut found = false;
        for entry in resource.entries() {
            let message = match entry {
                Entry::Message(message) if message.id.name == KEEP_AWAKE_REASON => message,
                Entry::Comment(_) | Entry::GroupComment(_) | Entry::ResourceComment(_) => continue,
                _ => return Err("extra_id"),
            };
            if found {
                return Err("duplicate_id");
            }
            found = true;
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
        found.then_some(()).ok_or("missing_id")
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
}
