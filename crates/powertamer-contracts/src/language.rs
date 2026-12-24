//! The languages of PowerTamer, read from `locales/` at build time, and the one rule that picks one.

mod shipped {
    use super::{Entry, Likely};
    include!(concat!(env!("OUT_DIR"), "/languages.rs"));
}

struct Entry {
    tag: &'static str,
    language: &'static str,
    script: &'static str,
}

/// The script a language is written in when its tag does not say, and the regions that differ.
struct Likely {
    language: &'static str,
    script: &'static str,
    regions: &'static [(&'static str, &'static str)],
}

/// One file of every catalog, from [`catalog_files!`](crate::catalog_files).
pub type CatalogFiles = [&'static str; Catalog::COUNT];

/// A language with a catalog. English is the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catalog(usize);

impl Catalog {
    pub const COUNT: usize = shipped::ENTRIES.len();
    pub const ENGLISH: Self = Self(0);

    pub fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self)
    }

    /// The catalog of a language tag: the same tag, else the same language and script.
    pub fn matching(tag: &str) -> Option<Self> {
        find(tag, &shipped::ENTRIES, shipped::LIKELY).map(Self)
    }

    /// Whether a text is a language tag, with a catalog or not.
    pub fn is_tag(text: &str) -> bool {
        subtags(text).is_some()
    }

    pub fn or_english(tag: Option<&str>) -> Self {
        tag.and_then(Self::matching).unwrap_or(Self::ENGLISH)
    }

    /// The next language, back to English after the last one.
    pub const fn following(self) -> Self {
        Self((self.0 + 1) % Self::COUNT)
    }

    pub const fn tag(self) -> &'static str {
        shipped::ENTRIES[self.0].tag
    }

    pub const fn text(self, files: &CatalogFiles) -> &'static str {
        files[self.0]
    }
}

fn find(tag: &str, entries: &[Entry], likely: &[Likely]) -> Option<usize> {
    let Subtags {
        base,
        language,
        script,
        region,
    } = subtags(tag)?;
    if let Some(exact) = entries
        .iter()
        .position(|entry| entry.tag.eq_ignore_ascii_case(&base))
    {
        return Some(exact);
    }
    let script = script.or_else(|| {
        let likely = likely
            .iter()
            .find(|likely| likely.language.eq_ignore_ascii_case(language))?;
        let exception = likely
            .regions
            .iter()
            .find(|(other, _)| region.is_some_and(|region| region.eq_ignore_ascii_case(other)));
        Some(exception.map_or(likely.script, |&(_, script)| script))
    })?;
    entries.iter().position(|entry| {
        entry.language.eq_ignore_ascii_case(language) && entry.script.eq_ignore_ascii_case(script)
    })
}

struct Subtags<'a> {
    /// The tag without its extensions, which do not change the catalog.
    base: String,
    language: &'a str,
    script: Option<&'a str>,
    region: Option<&'a str>,
}

/// Reads a BCP 47 tag, written with `-` or `_`. It refuses what the window's `Intl.Locale` refuses,
/// but does not look inside an extension.
fn subtags(tag: &str) -> Option<Subtags<'_>> {
    let alphabetic = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphabetic());
    let numeric = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let all: Vec<_> = tag.split(['-', '_']).collect();
    if !all
        .iter()
        .all(|part| part.len() <= 8 && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    {
        return None;
    }
    // The first one-character part starts the extensions.
    let end = all.iter().position(|part| part.len() == 1);
    let (base, extensions) = all.split_at(end.unwrap_or(all.len()));
    if !are_extensions(extensions) {
        return None;
    }
    let mut parts = base.iter().copied().peekable();
    let language = parts.next_if(|part| matches!(part.len(), 2 | 3 | 5..=8) && alphabetic(part))?;
    let script = parts.next_if(|part| part.len() == 4 && alphabetic(part));
    let region = parts
        .next_if(|part| part.len() == 2 && alphabetic(part) || part.len() == 3 && numeric(part));
    let variants: Vec<_> = parts.map(str::to_ascii_lowercase).collect();
    let well_formed = variants.iter().enumerate().all(|(index, part)| {
        (part.len() >= 5 || part.len() == 4 && part.as_bytes()[0].is_ascii_digit())
            && !variants[..index].contains(part)
    });
    well_formed.then(|| Subtags {
        base: base.join("-"),
        language,
        script,
        region,
    })
}

/// Each extension has its own letter or digit, then parts of two characters or more; `x` takes
/// everything after it.
fn are_extensions(mut parts: &[&str]) -> bool {
    let mut seen = Vec::new();
    while let [singleton, rest @ ..] = parts {
        let singleton = singleton.to_ascii_lowercase();
        if singleton == "x" {
            return !rest.is_empty() && rest.iter().all(|part| !part.is_empty());
        }
        let length = rest.iter().take_while(|part| part.len() > 1).count();
        if singleton.is_empty() || length == 0 || seen.contains(&singleton) {
            return false;
        }
        seen.push(singleton);
        parts = &rest[length..];
    }
    true
}

/// The first language of a Windows list (UTF-16, each ended by a zero) that has a catalog.
pub fn first_supported(languages: &[u16]) -> Option<String> {
    languages
        .split(|&unit| unit == 0)
        .take_while(|language| !language.is_empty())
        .filter_map(|language| String::from_utf16(language).ok())
        .find(|tag| Catalog::matching(tag).is_some())
}

/// The preferred Windows display language that has a catalog, with its region.
#[cfg(all(windows, feature = "windows-pipe"))]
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
    first_supported(languages.get(..len as usize)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod examples {
        use super::{Entry, Likely};
        include!(concat!(env!("OUT_DIR"), "/example_languages.rs"));
    }

    #[test]
    fn the_shared_cases_pick_the_expected_catalog() {
        let mut count = 0;
        for line in include_str!("../tests/language-cases.txt").lines() {
            let Some((list, expected)) = line.split_once(" = ").filter(|_| !line.starts_with('#'))
            else {
                continue;
            };
            let picked = list
                .split(' ')
                .find_map(|tag| find(tag, &examples::ENTRIES, examples::LIKELY))
                .map_or("none", |index| examples::ENTRIES[index].tag);
            assert_eq!(picked, expected, "{list}");
            count += 1;
        }
        assert!(count > 25, "read {count} cases");
    }

    #[test]
    fn english_is_first_and_every_catalog_matches_its_own_tag() {
        assert_eq!(Catalog::ENGLISH.tag(), "en");
        for catalog in Catalog::all() {
            assert_eq!(Catalog::matching(catalog.tag()), Some(catalog));
        }
        assert_eq!(Catalog::or_english(None), Catalog::ENGLISH);
        assert_eq!(Catalog::or_english(Some("???")), Catalog::ENGLISH);
    }

    #[test]
    fn every_folder_of_locales_is_a_language() {
        let mut folders: Vec<_> =
            std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../locales"))
                .unwrap()
                .map(Result::unwrap)
                .filter(|entry| entry.file_type().unwrap().is_dir())
                .map(|entry| entry.file_name().into_string().unwrap())
                .collect();
        let mut tags: Vec<_> = Catalog::all().map(Catalog::tag).collect();
        folders.sort();
        tags.sort_unstable();
        assert_eq!(tags, folders);
    }

    #[test]
    fn a_windows_list_gives_its_first_supported_language_with_its_region() {
        for (list, expected) in [
            ("en-GB\0fr-FR\0\0", Some("en-GB")),
            ("invalid!\0FR-Latn-CA\0\0", Some("FR-Latn-CA")),
            ("invalid!\0\0fr-FR\0", None),
            ("", None),
        ] {
            let wide: Vec<_> = list.encode_utf16().collect();
            assert_eq!(first_supported(&wide).as_deref(), expected, "{list:?}");
        }
    }
}
