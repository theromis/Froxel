//! Froxel Space's App Store listing (`packaging/visionos/store/<locale>.json`,
//! `docs/releasing.md`): one file per App Store locale of the studio's 33
//! store languages, within App Store Connect's limits, and in the words Apple
//! asks visionOS apps to use.

use serde_json::Value;

const DIR: &str = "packaging/visionos/store";
/// English and the studio's store languages in App Store Connect's codes
/// (the App Store has no Bulgarian; Latin American Spanish is es-MX).
const LOCALES: [&str; 33] = [
    "ar-SA", "cs", "da", "de-DE", "el", "en-US", "es-ES", "es-MX", "fi", "fr-CA", "fr-FR", "he",
    "hi", "hu", "id", "it", "ja", "ko", "nl-NL", "no", "pl", "pt-BR", "pt-PT", "ro", "ru", "sk",
    "sv", "th", "tr", "uk", "vi", "zh-Hans", "zh-Hant",
];
/// Words Apple asks a visionOS listing not to use (it is a spatial computing
/// app on Apple Vision Pro, not AR, VR, XR, or MR on a headset), and other
/// platforms (guideline 2.3.10), in English and in the listing's languages.
const AVOID: [&str; 24] = [
    "AR",
    "VR",
    "XR",
    "MR",
    "augmented reality",
    "virtual reality",
    "mixed reality",
    "extended reality",
    "headset",
    "helmet",
    "goggles",
    "Windows",
    "Linux",
    "Android",
    "FreeBSD",
    "шлем",
    "гарнитур",
    "шолом",
    "гарнітур",
    "Quest",
    "ヘッドセット",
    "헤드셋",
    "头显",
    "頭戴",
];

fn listings() -> Vec<(String, serde_json::Map<String, Value>)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(DIR);
    let mut out: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let locale = path.file_stem().unwrap().to_string_lossy().into_owned();
            assert_eq!(path.extension().unwrap(), "json", "{}", path.display());
            let text = std::fs::read_to_string(&path).unwrap();
            let value: Value =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{locale}: {e}"));
            (locale, value.as_object().unwrap().clone())
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Whether `word` appears in `text` as a whole word (any case; exact case
/// for the two-letter ones, so "ar" in a word of another language is not one).
fn has_word(text: &str, word: &str) -> bool {
    let short = word.len() <= 2;
    let (hay, needle) = if short {
        (text.to_string(), word.to_string())
    } else {
        (text.to_lowercase(), word.to_lowercase())
    };
    hay.match_indices(&needle).any(|(at, _)| {
        let before = hay[..at].chars().next_back();
        let after = hay[at + needle.len()..].chars().next();
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        // A stem like "гарнитур" counts inside a longer word too.
        edge(before) && (edge(after) || !needle.is_ascii())
    })
}

#[test]
fn the_vision_pro_listing_covers_every_locale_within_the_store_limits() {
    let listings = listings();
    let locales: Vec<_> = listings.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(locales, LOCALES);
    for (locale, listing) in &listings {
        let field = |key: &str| {
            listing[key]
                .as_str()
                .unwrap_or_else(|| panic!("{locale}: no {key}"))
        };
        let keys: Vec<_> = listing.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "description",
                "keywords",
                "name",
                "promotionalText",
                "subtitle"
            ],
            "{locale}"
        );
        assert_eq!(field("name"), "Froxel Space", "{locale}");
        for (key, limit) in [
            ("subtitle", 30),
            ("promotionalText", 170),
            ("description", 4000),
            ("keywords", 100),
        ] {
            // App Store Connect counts the keywords in UTF-8 bytes and the other fields in characters.
            let text = field(key);
            let length = if key == "keywords" {
                text.len()
            } else {
                text.chars().count()
            };
            assert!(
                length > 0 && length <= limit,
                "{locale} {key}: {length} of {limit}"
            );
        }
        assert!(
            !field("keywords").contains(", "),
            "{locale}: keywords are comma-separated without spaces"
        );
        for key in ["subtitle", "promotionalText", "description", "keywords"] {
            let text = field(key);
            for word in AVOID {
                assert!(!has_word(text, word), "{locale} {key} says {word}");
            }
            // Apple Vision Pro is always named in full, with no ending or
            // possessive on it ("on Apple Vision Pro", not "Vision Pro'da").
            for (at, _) in text.match_indices("Vision Pro") {
                assert!(
                    text[..at].ends_with("Apple "),
                    "{locale} {key}: \"Vision Pro\" without Apple"
                );
                let next = text[at + "Vision Pro".len()..].chars().next();
                assert!(
                    next.is_none_or(|c| !c.is_alphanumeric() && c != '\'' && c != '’'),
                    "{locale} {key}: an ending on Apple Vision Pro"
                );
            }
        }
        assert!(
            field("description").contains("Apple Vision Pro"),
            "{locale}"
        );
    }
}

#[test]
fn a_word_is_found_whole_and_a_stem_inside_a_word() {
    assert!(has_word("an AR app", "AR"));
    assert!(!has_word("an ARt app", "AR"));
    assert!(!has_word("par", "AR"));
    assert!(has_word("A VR Headset", "headset"));
    assert!(has_word("гарнитуры", "гарнитур"));
    assert!(!has_word("forehead set", "headset"));
}
