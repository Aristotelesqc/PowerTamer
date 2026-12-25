use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use powertamer_contracts::catalog_files;
use powertamer_contracts::language::{Catalog as Language, CatalogFiles, windows_ui_language};

const UI: CatalogFiles = catalog_files!("ui.ftl");
#[cfg(powertamer_mock)]
const UI_MOCK: CatalogFiles = catalog_files!("ui-mock.ftl");

pub fn display_language() -> String {
    windows_ui_language().unwrap_or_else(|| Language::ENGLISH.tag().to_owned())
}

pub struct Catalog {
    chosen: Option<FluentBundle<FluentResource>>,
    english: Option<FluentBundle<FluentResource>>,
}

impl Catalog {
    pub fn new(language: &str) -> Self {
        Self {
            chosen: Language::matching(language)
                .filter(|&language| language != Language::ENGLISH)
                .and_then(bundle),
            english: bundle(Language::ENGLISH),
        }
    }

    pub fn format(&self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        [&self.chosen, &self.english]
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

fn source(language: Language) -> String {
    let source = language.text(&UI).to_owned();
    #[cfg(powertamer_mock)]
    let source = source + "\n" + language.text(&UI_MOCK);
    source
}

fn bundle(language: Language) -> Option<FluentBundle<FluentResource>> {
    let locale = language.tag();
    let mut bundle = FluentBundle::new(vec![locale.parse().ok()?]);
    bundle.set_use_isolating(false);
    let resource = FluentResource::try_new(source(language)).unwrap_or_else(|(resource, _)| {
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
        for language in Language::all() {
            assert_eq!(
                Catalog::new(language.tag()).format(key, None) != key,
                cfg!(powertamer_mock)
            );
        }
    }

    #[test]
    fn every_catalog_has_the_ui_keys_and_placeholders_of_english() {
        let source_text = source(Language::ENGLISH);
        let english = signature("en", &source_text);
        for language in Language::all() {
            assert_eq!(
                english,
                signature(language.tag(), &source(language)),
                "{}",
                language.tag()
            );
        }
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
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let languages = config["bundle"]["windows"]["nsis"]["languages"]
            .as_array()
            .unwrap();
        assert_eq!(languages[0], "English");
        assert_eq!(languages[1], "French");
        let names: BTreeSet<&str> = languages
            .iter()
            .map(|name| name.as_str().unwrap().trim())
            .collect();
        assert!(!names.contains(""), "a language has no name");
        assert_eq!(names.len(), languages.len(), "a language is listed twice");
        assert_eq!(
            languages.len(),
            Language::COUNT,
            "add the NSIS name of the new language to tauri.conf.json"
        );
    }

    /// NSIS shows an empty message when a language misses one, and only warns while it builds.
    #[test]
    fn installer_strings_exist_in_every_language() {
        let mut keys = BTreeMap::<&str, BTreeSet<&str>>::new();
        for line in include_str!("../installer-strings.nsh").lines() {
            let Some(line) = line.strip_prefix("LangString ") else {
                continue;
            };
            let mut words = line.splitn(3, ' ');
            let (key, language) = (words.next().unwrap(), words.next().unwrap());
            let text = words.next().unwrap();
            assert!(text.len() > 2 && text.starts_with('"') && text.ends_with('"'));
            assert!(keys.entry(key).or_default().insert(language), "{line}");
        }
        assert!(!keys.is_empty());
        for (key, languages) in keys {
            assert_eq!(languages, BTreeSet::from(["1033", "1036"]), "{key}");
        }
    }
}
