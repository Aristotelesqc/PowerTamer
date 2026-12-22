use std::ptr::null_mut;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

#[cfg(powertamer_mock)]
const EN: &str = concat!(
    include_str!("../../../../locales/en/ui.ftl"),
    "\n",
    include_str!("../../../../locales/en/ui-mock.ftl")
);
#[cfg(powertamer_mock)]
const FR: &str = concat!(
    include_str!("../../../../locales/fr/ui.ftl"),
    "\n",
    include_str!("../../../../locales/fr/ui-mock.ftl")
);
#[cfg(not(powertamer_mock))]
const EN: &str = include_str!("../../../../locales/en/ui.ftl");
#[cfg(not(powertamer_mock))]
const FR: &str = include_str!("../../../../locales/fr/ui.ftl");

pub fn display_language() -> String {
    preferred_ui_language().unwrap_or_else(|| "en".to_owned())
}

fn preferred_ui_language() -> Option<String> {
    let mut count = 0;
    let mut length = 0;
    // SAFETY: With a null buffer, Windows only writes the count and required UTF-16 length.
    let result = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, null_mut(), &mut length)
    };
    if result == 0 || length == 0 {
        return None;
    }

    let mut languages = vec![0; length as usize];
    // SAFETY: The buffer has the number of writable UTF-16 elements given to Windows.
    let result = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            languages.as_mut_ptr(),
            &mut length,
        )
    };
    if result == 0 || count == 0 {
        return None;
    }

    preferred_supported_language(languages.get(..length as usize)?)
}

fn preferred_supported_language(languages: &[u16]) -> Option<String> {
    languages
        .split(|&unit| unit == 0)
        .take_while(|language| !language.is_empty())
        .filter_map(|language| String::from_utf16(language).ok())
        .find(|tag| {
            let primary = tag.split('-').next().unwrap_or_default();
            primary.eq_ignore_ascii_case("en") || primary.eq_ignore_ascii_case("fr")
        })
}

pub struct Catalog {
    english: Option<FluentBundle<FluentResource>>,
    french: Option<FluentBundle<FluentResource>>,
}

impl Catalog {
    pub fn new(language: &str) -> Self {
        let french = language
            .split('-')
            .next()
            .filter(|primary| primary.eq_ignore_ascii_case("fr"))
            .and_then(|_| bundle("fr", FR));
        Self {
            english: bundle("en", EN),
            french,
        }
    }

    pub fn format(&self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        [&self.french, &self.english]
            .into_iter()
            .flatten()
            .find_map(|bundle| {
                let value = bundle.get_message(key)?.value()?;
                let mut errors = Vec::new();
                let text = bundle.format_pattern(value, args, &mut errors);
                if errors.is_empty() {
                    return Some(text.into_owned());
                }
                eprintln!("UI_MESSAGE_INVALID: {key}");
                None
            })
            .unwrap_or_else(|| key.to_owned())
    }
}

fn bundle(locale: &str, source: &str) -> Option<FluentBundle<FluentResource>> {
    let mut bundle = FluentBundle::new(vec![locale.parse().ok()?]);
    bundle.set_use_isolating(false);
    let resource = FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, _)| {
        eprintln!("UI_CATALOG_INVALID: {locale}");
        resource
    });
    if bundle.add_resource(resource).is_err() {
        eprintln!("UI_CATALOG_INVALID: {locale}");
    }
    Some(bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_syntax::ast;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn preferred_language_skips_unsupported_catalogs() {
        let languages: Vec<_> = "de-DE\0fr-CA\0\0".encode_utf16().collect();
        assert_eq!(
            preferred_supported_language(&languages).as_deref(),
            Some("fr-CA")
        );
    }

    #[test]
    fn preferred_language_preserves_supported_order() {
        let languages: Vec<_> = "EN-GB\0fr-CA\0\0".encode_utf16().collect();
        assert_eq!(
            preferred_supported_language(&languages).as_deref(),
            Some("EN-GB")
        );
    }

    #[test]
    fn preferred_language_returns_none_without_a_supported_catalog() {
        let languages: Vec<_> = "de-DE\0ja-JP\0\0".encode_utf16().collect();
        assert_eq!(preferred_supported_language(&languages), None);
    }

    type Signature<'a> = BTreeMap<(&'a str, Option<&'a str>), Option<BTreeSet<&'a str>>>;

    fn collect_inline<'a>(
        expression: &ast::InlineExpression<&'a str>,
        vars: &mut BTreeSet<&'a str>,
    ) {
        let arguments = match expression {
            ast::InlineExpression::VariableReference { id } => {
                vars.insert(id.name);
                return;
            }
            ast::InlineExpression::Placeable { expression } => {
                collect_expression(expression, vars);
                return;
            }
            ast::InlineExpression::FunctionReference { arguments, .. }
            | ast::InlineExpression::TermReference {
                arguments: Some(arguments),
                ..
            } => arguments,
            _ => return,
        };
        for argument in &arguments.positional {
            collect_inline(argument, vars);
        }
        for argument in &arguments.named {
            collect_inline(&argument.value, vars);
        }
    }

    fn collect_expression<'a>(expression: &ast::Expression<&'a str>, vars: &mut BTreeSet<&'a str>) {
        match expression {
            ast::Expression::Inline(inline) => collect_inline(inline, vars),
            ast::Expression::Select { selector, variants } => {
                collect_inline(selector, vars);
                for variant in variants {
                    collect_pattern(&variant.value, vars);
                }
            }
        }
    }

    fn collect_pattern<'a>(pattern: &ast::Pattern<&'a str>, vars: &mut BTreeSet<&'a str>) {
        for element in &pattern.elements {
            if let ast::PatternElement::Placeable { expression } = element {
                collect_expression(expression, vars);
            }
        }
    }

    fn placeholders<'a>(pattern: &ast::Pattern<&'a str>) -> BTreeSet<&'a str> {
        let mut vars = BTreeSet::new();
        collect_pattern(pattern, &mut vars);
        vars
    }

    fn signature<'a>(locale: &str, source: &'a str) -> Signature<'a> {
        let resource = fluent_syntax::parser::parse(source)
            .unwrap_or_else(|(_, errors)| panic!("{locale} UI catalog: {errors:?}"));
        let mut result = BTreeMap::new();
        for entry in resource.body {
            let ast::Entry::Message(message) = entry else {
                continue;
            };
            let key = message.id.name;
            assert!(
                result
                    .insert((key, None), message.value.as_ref().map(placeholders))
                    .is_none(),
                "{locale} UI catalog: duplicate key {key}"
            );
            for attribute in message.attributes {
                let name = attribute.id.name;
                assert!(
                    result
                        .insert((key, Some(name)), Some(placeholders(&attribute.value)))
                        .is_none(),
                    "{locale} UI catalog: duplicate attribute {key}.{name}"
                );
            }
        }
        result
    }

    #[test]
    fn mock_window_identity_matches_the_build_channel() {
        let key = "ui-window-title-simulated";
        for locale in ["en", "fr"] {
            assert_eq!(
                Catalog::new(locale).format(key, None) != key,
                cfg!(powertamer_mock)
            );
        }
    }

    #[test]
    fn english_and_french_share_ui_keys_and_placeholders() {
        let english = signature("en", EN);
        assert_eq!(english, signature("fr", FR));
        assert_eq!(
            english.get(&("ui-webview-unsupported", None)),
            Some(&Some(BTreeSet::from(["minimum"])))
        );
        assert_eq!(
            english.get(&("ui-startup-failed", None)),
            Some(&Some(BTreeSet::from(["code"])))
        );
    }

    /// The Dev build merges its own settings into this file, so the languages set here reach it.
    /// NSIS takes the first language when Windows uses one the installer does not have.
    #[test]
    fn installer_has_every_shipped_language_with_english_first() {
        let locales = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../locales");
        let mut tags: Vec<_> = std::fs::read_dir(locales)
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.file_type().unwrap().is_dir())
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        tags.sort_by_key(|tag| (tag != "en", tag.clone()));
        let expected: Vec<_> = tags
            .iter()
            .map(|tag| match tag.as_str() {
                "en" => "English",
                "fr" => "French",
                _ => panic!("name the NSIS language of locales/{tag} here and in tauri.conf.json"),
            })
            .collect();
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            config["bundle"]["windows"]["nsis"]["languages"],
            serde_json::json!(expected)
        );
    }
}
