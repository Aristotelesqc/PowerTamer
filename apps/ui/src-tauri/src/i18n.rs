use std::ptr::null_mut;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

const EN: &str = include_str!("../../../../locales/en/ui.ftl");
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

    let first = languages.split(|unit| *unit == 0).next()?;
    String::from_utf16(first).ok().filter(|tag| !tag.is_empty())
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
