use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use fluent_syntax::ast;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use unic_langid::LanguageIdentifier;

const EN_FTL: &str = include_str!("../../locales/en/proto.ftl");
const FR_FTL: &str = include_str!("../../locales/fr/proto.ftl");

pub type CatalogChecks = BTreeMap<String, CatalogCheck>;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct CatalogCheck {
    pub resolved: Vec<String>,
    pub errors: BTreeMap<String, Vec<String>>,
}

pub struct I18nCatalogs {
    en: FluentBundle<FluentResource>,
    fr: FluentBundle<FluentResource>,
}

fn build_bundle(lang: &str, source: &'static str) -> FluentBundle<FluentResource> {
    let langid: LanguageIdentifier = lang.parse().expect("valid static language identifier");
    let mut bundle = FluentBundle::new_concurrent(vec![langid]);
    bundle.set_use_isolating(false);
    let resource = FluentResource::try_new(source.to_owned()).expect("valid static FTL resource");
    bundle
        .add_resource(resource)
        .expect("static FTL resource has no duplicate keys");
    bundle
}

impl I18nCatalogs {
    pub fn new() -> Self {
        Self {
            en: build_bundle("en", EN_FTL),
            fr: build_bundle("fr", FR_FTL),
        }
    }

    pub fn normalize_locale(locale: Option<&str>) -> &'static str {
        match locale.map(|s| s.to_ascii_lowercase()) {
            Some(ref s) if s == "fr" || s.starts_with("fr-") => "fr",
            _ => "en",
        }
    }

    pub fn check_catalogs(&self) -> CatalogChecks {
        let keys: BTreeSet<_> = [EN_FTL, FR_FTL]
            .into_iter()
            .flat_map(|source| {
                fluent_syntax::parser::parse(source)
                    .expect("valid embedded FTL")
                    .body
                    .into_iter()
                    .filter_map(|entry| match entry {
                        ast::Entry::Message(message) => Some(message.id.name),
                        _ => None,
                    })
            })
            .collect();

        [("en", &self.en), ("fr", &self.fr)]
            .into_iter()
            .map(|(locale, bundle)| {
                let mut check = CatalogCheck::default();
                let mut args = FluentArgs::new();
                args.set("locale", locale);
                args.set("seconds", 5);
                args.set("detail", "self-check");
                args.set("current", "146.0.0.0");
                args.set("minimum", crate::webview_check::MIN_WEBVIEW2_VERSION);
                args.set("cpu", "18.5");
                args.set("gpu", "11.0");
                args.set("tier", "active");

                for &key in &keys {
                    let Some(pattern) = bundle.get_message(key).and_then(|msg| msg.value()) else {
                        check
                            .errors
                            .insert(key.to_owned(), vec!["missing value".to_owned()]);
                        continue;
                    };
                    let mut errors = Vec::new();
                    for count in [1, 2] {
                        args.set("count", count);
                        bundle.format_pattern(pattern, Some(&args), &mut errors);
                    }
                    if errors.is_empty() {
                        check.resolved.push(key.to_owned());
                    } else {
                        check.errors.insert(
                            key.to_owned(),
                            errors.into_iter().map(|error| error.to_string()).collect(),
                        );
                    }
                }
                (locale.to_owned(), check)
            })
            .collect()
    }

    pub fn format(&self, locale: Option<&str>, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        let normalized = Self::normalize_locale(locale);
        let primary = if normalized == "fr" {
            &self.fr
        } else {
            &self.en
        };

        if let Some(formatted) = Self::format_with_bundle(primary, key, args) {
            return formatted;
        }
        if normalized != "en"
            && let Some(formatted) = Self::format_with_bundle(&self.en, key, args)
        {
            return formatted;
        }
        key.to_owned()
    }

    fn format_with_bundle(
        bundle: &FluentBundle<FluentResource>,
        key: &str,
        args: Option<&FluentArgs<'_>>,
    ) -> Option<String> {
        let msg = bundle.get_message(key)?;
        let pattern = msg.value()?;
        let mut errors = Vec::new();
        let value = bundle.format_pattern(pattern, args, &mut errors);
        Some(value.into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_syntax::ast;
    use std::collections::{BTreeMap, BTreeSet};

    fn collect_inline_vars(expr: &ast::InlineExpression<&str>, out: &mut BTreeSet<String>) {
        if let ast::InlineExpression::VariableReference { id } = expr {
            out.insert(id.name.to_owned());
        }
    }

    fn collect_expr_vars(expr: &ast::Expression<&str>, out: &mut BTreeSet<String>) {
        match expr {
            ast::Expression::Select { selector, variants } => {
                collect_inline_vars(selector, out);
                for variant in variants {
                    collect_pattern_vars(&variant.value, out);
                }
            }
            ast::Expression::Inline(inline) => collect_inline_vars(inline, out),
        }
    }

    fn collect_pattern_vars(pattern: &ast::Pattern<&str>, out: &mut BTreeSet<String>) {
        for element in &pattern.elements {
            if let ast::PatternElement::Placeable { expression } = element {
                collect_expr_vars(expression, out);
            }
        }
    }

    fn extract_messages(source: &str) -> BTreeMap<String, BTreeSet<String>> {
        let resource = fluent_syntax::parser::parse(source).expect("FTL parses without errors");
        let mut map = BTreeMap::new();
        for entry in resource.body {
            if let ast::Entry::Message(msg) = entry {
                let mut vars = BTreeSet::new();
                if let Some(pattern) = msg.value {
                    collect_pattern_vars(&pattern, &mut vars);
                }
                map.insert(msg.id.name.to_owned(), vars);
            }
        }
        map
    }

    #[test]
    fn en_and_fr_catalogs_have_exact_key_and_placeholder_parity() {
        let en = extract_messages(EN_FTL);
        let fr = extract_messages(FR_FTL);

        let en_keys: BTreeSet<_> = en.keys().cloned().collect();
        let fr_keys: BTreeSet<_> = fr.keys().cloned().collect();
        assert_eq!(en_keys, fr_keys, "EN and FR FTL key sets must match");

        for (key, en_vars) in &en {
            let fr_vars = fr.get(key).expect("key exists in FR");
            assert_eq!(
                en_vars, fr_vars,
                "Placeholder mismatch for key `{key}` between EN and FR"
            );
        }
    }

    #[test]
    fn plural_rules_evaluate_in_both_locales() {
        let catalogs = I18nCatalogs::new();

        let mut args_one = FluentArgs::new();
        args_one.set("locale", "en");
        args_one.set("count", 1_i64);
        assert_eq!(
            catalogs.format(Some("en"), "status-rust-banner", Some(&args_one)),
            "Rust core (en): 1 telemetry sample streamed"
        );

        let mut args_two = FluentArgs::new();
        args_two.set("locale", "fr");
        args_two.set("count", 2_i64);
        assert_eq!(
            catalogs.format(Some("fr"), "status-rust-banner", Some(&args_two)),
            "Cœur Rust (fr) : 2 échantillons de télémétrie diffusés"
        );
    }
}
