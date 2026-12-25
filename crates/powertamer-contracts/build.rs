//! Writes the list of languages from the folders of `locales/`, so that no code names them (#484).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

use unic_langid::LanguageIdentifier;

const CASES: &str = "tests/language-cases.txt";

/// ADR 0003 leaves right-to-left languages out: the tray menu is drawn from the left.
const RIGHT_TO_LEFT: &[&str] = &[
    "Adlm", "Arab", "Hebr", "Mand", "Mend", "Nkoo", "Rohg", "Samr", "Syrc", "Thaa", "Yezi",
];

struct Catalog {
    tag: String,
    language: String,
    script: String,
    /// Among catalogs that fit equally: no region, then the likely region, then the others.
    rank: u8,
}

fn main() {
    let crate_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let locales = crate_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("locales");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={CASES}");
    println!("cargo:rerun-if-changed={}", locales.display());

    let folders = fs::read_dir(&locales)
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().unwrap().is_dir())
        .map(|entry| entry.file_name().into_string().unwrap());
    let shipped = catalogs(folders);
    for catalog in &shipped {
        assert!(
            !RIGHT_TO_LEFT.contains(&catalog.script.as_str()),
            "locales/{} is written from right to left, which ADR 0003 leaves out",
            catalog.tag
        );
    }
    let cases = fs::read_to_string(crate_dir.join(CASES)).unwrap();
    let examples = cases
        .lines()
        .find_map(|line| line.strip_prefix("catalogs: "))
        .unwrap();
    let examples = catalogs(examples.split_whitespace().map(str::to_owned));

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("languages.rs"),
        table(&shipped) + &catalog_files(&shipped, &locales),
    )
    .unwrap();
    fs::write(out.join("example_languages.rs"), table(&examples)).unwrap();
}

fn catalogs(tags: impl Iterator<Item = String>) -> Vec<Catalog> {
    let mut catalogs: Vec<_> = tags
        .map(|tag| {
            let id: LanguageIdentifier = tag
                .parse()
                .unwrap_or_else(|_| panic!("locales/{tag} is not a language tag"));
            assert_eq!(id.to_string(), tag, "write the language tag as {id}");
            let likely = maximized(id.clone());
            let base = LanguageIdentifier::from_parts(id.language, id.script, None, &[]);
            let rank = match id.region {
                None => 0,
                region if region == maximized(base).region => 1,
                _ => 2,
            };
            Catalog {
                language: id.language.to_string(),
                script: likely
                    .script
                    .unwrap_or_else(|| panic!("no known script for locales/{tag}"))
                    .to_string(),
                rank,
                tag,
            }
        })
        .collect();
    catalogs.sort_by(|a, b| (a.tag != "en", a.rank, &a.tag).cmp(&(b.tag != "en", b.rank, &b.tag)));
    assert_eq!(catalogs.first().map(|first| first.tag.as_str()), Some("en"));
    catalogs
}

fn maximized(mut id: LanguageIdentifier) -> LanguageIdentifier {
    id.maximize();
    id
}

/// The catalogs, and the likely scripts of their languages only.
fn table(catalogs: &[Catalog]) -> String {
    let mut code = format!(
        "pub(super) const ENTRIES: [Entry; {}] = [\n",
        catalogs.len()
    );
    for Catalog {
        tag,
        language,
        script,
        ..
    } in catalogs
    {
        writeln!(
            code,
            "    Entry {{ tag: {tag:?}, language: {language:?}, script: {script:?} }},"
        )
        .unwrap();
    }
    code += "];\npub(super) const LIKELY: &[Likely] = &[\n";
    let languages: BTreeMap<_, _> = catalogs
        .iter()
        .map(|catalog| (&catalog.language, ()))
        .collect();
    for language in languages.keys() {
        let id: LanguageIdentifier = language.parse().unwrap();
        let script = maximized(id.clone()).script.unwrap();
        let regions: Vec<_> = regions()
            .filter_map(|region| {
                let mut id = id.clone();
                id.region = Some(region.parse().unwrap());
                let other = maximized(id).script?;
                (other != script).then(|| (region, other.to_string()))
            })
            .collect();
        writeln!(
            code,
            "    Likely {{ language: {language:?}, script: {:?}, regions: &{regions:?} }},",
            script.to_string()
        )
        .unwrap();
    }
    code + "];\n"
}

fn regions() -> impl Iterator<Item = String> {
    ('A'..='Z').flat_map(|first| ('A'..='Z').map(move |second| format!("{first}{second}")))
}

fn catalog_files(catalogs: &[Catalog], locales: &Path) -> String {
    let mut code = String::from(
        "/// The text of one catalog file in every language, for [`Catalog::text`].\n\
         #[macro_export]\nmacro_rules! catalog_files {\n    ($file:literal) => {\n        [\n",
    );
    for Catalog { tag, .. } in catalogs {
        let folder = locales.join(tag).join("");
        let folder = folder.to_str().unwrap();
        writeln!(
            code,
            "            include_str!(concat!({folder:?}, $file)),"
        )
        .unwrap();
    }
    code + "        ]\n    };\n}\n"
}
