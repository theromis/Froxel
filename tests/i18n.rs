//! The interface catalogs: every string the window shows has a translation
//! in every language, with the same `{0}` placeholders, in a font every
//! platform has.
//!
//! After adding or changing a `tr!` string or a panel label or hint:
//!
//! ```sh
//! cargo test --offline --bin froxel -- --ignored sync_catalogs
//! ```
//!
//! adds the new strings to every `locales/*.tsv` with an empty translation
//! and drops the ones no longer used; then fill in the empty translations.

use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Every string a catalog must translate, by [`key`]: the literals of
/// `tr!`, `trf!`, `tr_fmt!`, `trc!`, and `tr_mark!` in the sources, and the panel
/// labels and hints of the registry.
fn required() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in rust_files(&root) {
        let text = std::fs::read_to_string(&file).unwrap();
        if file.ends_with("i18n.rs") {
            continue;
        }
        for literal in literals(&text) {
            found.insert(literal);
        }
    }
    found.extend(crate::ops::panel_strings());
    found.retain(|text| !text.trim().is_empty());
    found
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// The catalog key of each `tr!(`, `trf!(`, `tr_fmt!(`, `tr_mark!(`, and `trc!(` call
/// in `text`: the literal right after it, or for `trc!` its context and
/// text.
fn literals(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for marker in ["tr!(", "trf!(", "tr_fmt!(", "tr_mark!(", "trc!("] {
        let mut rest = text;
        while let Some(at) = rest.find(marker) {
            // Skip a longer name ending in the marker, such as `xtr!(`.
            let before = rest[..at].chars().next_back();
            rest = &rest[at + marker.len()..];
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let body = rest.trim_start();
            let Some(first) = body.strip_prefix('"').and_then(unescape) else {
                continue;
            };
            if marker != "trc!(" {
                found.push(first);
                continue;
            }
            // The text after the context: skip the context literal's end.
            let after = body[1..]
                .char_indices()
                .scan(false, |escaped, (at, c)| {
                    let end = !*escaped && c == '"';
                    *escaped = !*escaped && c == '\\';
                    Some((at, end))
                })
                .find(|(_, end)| *end)
                .map(|(at, _)| &body[at + 2..]);
            let text = after
                .and_then(|after| after.trim_start().strip_prefix(','))
                .and_then(|after| after.trim_start().strip_prefix('"'))
                .and_then(unescape);
            if let Some(text) = text {
                found.push(key(&first, &text));
            }
        }
    }
    found
}

/// A Rust string literal's value, read up to its closing quote.
fn unescape(body: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                '0' => out.push('\0'),
                // A line continuation drops the next line's indent.
                '\n' => {
                    while chars.peek().is_some_and(|c| c.is_whitespace()) {
                        chars.next();
                    }
                }
                'u' => {
                    let mut code = String::new();
                    for c in chars.by_ref() {
                        match c {
                            '{' => {}
                            '}' => break,
                            c => code.push(c),
                        }
                    }
                    out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

fn locales_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("locales")
}

fn placeholders(text: &str) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if after[..close].parse::<usize>().is_ok() => {
                *found.entry(after[..close].to_owned()).or_insert(0) += 1;
                rest = &after[close + 1..];
            }
            _ => rest = after,
        }
    }
    found
}

#[test]
fn literals_read_escapes_and_continuations() {
    let source = r#"tr!("Plain") trf!("{0} \"cells\"", n) str!("no") tr!(
        "Long \
         line") trc!("profile", "Smooth")"#;
    assert_eq!(
        literals(source),
        vec![
            "Plain".to_owned(),
            "Long line".to_owned(),
            "{0} \"cells\"".to_owned(),
            key("profile", "Smooth"),
        ]
    );
}

#[test]
fn fill_puts_arguments_where_the_template_says() {
    assert_eq!(fill("{1} of {0}", &[&3, &"cells"]), "cells of 3");
    assert_eq!(fill("{x} {0} {", &[&1]), "{x} 1 {");
}

/// `text`, a status in English, as the window shows it in `code`.
fn shown_in(code: &str, text: &str) -> String {
    set_for_this_thread(code);
    let shown = tr_status(text);
    set_for_this_thread("en");
    shown
}

/// `template`'s translation in `code`, filled with `args`.
fn filled_in(code: &str, template: &str, args: &[&dyn Arg]) -> String {
    fill(&tr_in_language(code, template), args)
}

/// Every language but English.
fn codes() -> impl Iterator<Item = &'static str> {
    LANGUAGES[1..].iter().map(|language| language.code)
}

#[test]
fn status_messages_are_translated_where_drawn() {
    for code in codes() {
        // A plain message and one with a value, which stay English for MCP
        // and `ui_inspect`.
        let plain = "Nothing to smooth.";
        assert_eq!(shown_in(code, plain), tr_in_language(code, plain));
        let saved = tr_fmt!("Saved render to {0}.", "frog.png");
        assert_eq!(saved, "Saved render to frog.png.");
        assert_eq!(tr_status(&saved), saved);
        assert_eq!(
            shown_in(code, &saved),
            filled_in(code, "Saved render to {0}.", &[&"frog.png"])
        );
        // A message in a message.
        let mirrored = tr_fmt!(", {0} more on the mirrored side", 2);
        let text = tr_fmt!("Recoloured {0} of {1} matching cells{2}.", 3, 40, mirrored);
        let shown = filled_in(code, ", {0} more on the mirrored side", &[&2]);
        assert_eq!(
            shown_in(code, &text),
            filled_in(
                code,
                "Recoloured {0} of {1} matching cells{2}.",
                &[&3, &40, &shown]
            )
        );
    }
}

#[test]
fn joined_messages_are_translated_one_by_one() {
    let script = " This file carries a script.";
    let shift = "World positions, markers, and exports are shifted by ({0}, {1}, {2}) from the node positions in the file, by an import's centring or a save that kept it. A glb or manifest written in the file's own frame will not line up; subtract the shift from each object's position to return to it.";
    let waits = "{0} {1} other copies wait for the next launch.";
    let loaded = "Loaded {0} voxels in {1} objects from {2}.";
    for code in codes() {
        let text = format!(
            "{} A warning no catalog knows: see the file.{script} {}",
            message(loaded, &[&5, &2, &"a. b, c.vox"]),
            message(shift, &[&1, &-2, &3])
        );
        let text = message(waits, &[&text, &3]);
        let shown = format!(
            "{} A warning no catalog knows: see the file. {} {}",
            filled_in(code, loaded, &[&5, &2, &"a. b, c.vox"]),
            tr_in_language(code, script).trim(),
            filled_in(code, shift, &[&1, &-2, &3])
        );
        assert_eq!(
            shown_in(code, &text),
            filled_in(code, waits, &[&shown, &3]),
            "{code}"
        );
        // Joined by a comma, and by a space before a parenthesis.
        let budget = [
            message("triangles {0} of {1}", &[&9, &4]),
            message("bytes {0} of {1}", &[&70, &60]),
        ];
        assert_eq!(
            shown_in(code, &message("over budget: {0}", &[&budget.join(", ")])),
            filled_in(
                code,
                "over budget: {0}",
                &[&format!(
                    "{}, {}",
                    filled_in(code, "triangles {0} of {1}", &[&9, &4]),
                    filled_in(code, "bytes {0} of {1}", &[&70, &60])
                )]
            )
        );
        assert_eq!(
            shown_in(
                code,
                &[
                    message("Placed {0} joint pivots", &[&6]),
                    message(" (skipped {0})", &[&"Arm, Leg"])
                ]
                .concat()
            ),
            format!(
                "{} {}",
                filled_in(code, "Placed {0} joint pivots", &[&6]),
                filled_in(code, " (skipped {0})", &[&"Arm, Leg"]).trim()
            )
        );
    }
}

/// A value is never translated, whatever it reads like; a label is, when it
/// is a [`Name`].
#[test]
fn only_messages_and_names_are_translated_in_a_message() {
    let read = "Could not read {0}: {1}";
    let number = "{0}: `{1}` is not a number";
    for code in codes() {
        for value in [
            "Body",
            "Rounded box",
            "Rounded box, Top",
            "/Volumes/My models. Old, new and best/frog v1.2 (3).vox",
            "Nothing to smooth.vox",
            "edge filter",
            "Arm; the object",
        ] {
            assert_eq!(
                shown_in(code, &message(read, &[&value, &value])),
                filled_in(code, read, &[&value, &value]),
                "{code}"
            );
        }
        assert_eq!(
            shown_in(code, &message(number, &[&Name("Seed"), &"Seed"])),
            filled_in(code, number, &[&tr_in_language(code, "Seed"), &"Seed"])
        );
        // Text that `tr_fmt!` did not build is not guessed at.
        for text in [
            "frog.vox: unexpected end of file",
            "Loaded 500 voxels from bridge 2.vox by hand.",
            "Rounded box has no cells",
            "point 3 needs a finite twist. Seed is a number",
        ] {
            assert_eq!(shown_in(code, text), text, "{code}");
        }
    }
}

/// The reports under a panel's button and the reasons of a refused save or
/// check are English in the session and translated where drawn.
#[test]
fn reports_and_reasons_are_translated_where_drawn() {
    use crate::state::{check, Session};
    let too_large = "its box of {0} cells is too large to scan for cavities";
    let far = [((0, 0, 0), 1u8), ((600, 600, 600), 1)]
        .into_iter()
        .collect();
    let reason = check::cavities(&far).unwrap_err();
    let failed = check::Finding {
        object: 0,
        name: "Body".into(),
        kind: check::Kind::Failed(reason.clone()),
    };
    let mut wide = Session::new();
    wide.replace_empty();
    wide.objects[0].cells = [((0, 0, 0), 1u8), ((300, 0, 0), 1)].into_iter().collect();
    let save = wide.vox_bytes().unwrap_err();
    assert_eq!(
        save,
        "scene exceeds .vox single-model limit of 256 per axis (bounds 301x1x1)"
    );
    let names = tr_fmt!("{0}, {1}", Name("front"), Name("side"));
    let line = message(
        "{0}: crop {1}, pitch {2} x {3} px, cubes: {4}",
        &[&Name("front"), &"[1, 2, 3, 4]", &8.5, &9, &"[2.0,3.0]"],
    );
    assert_eq!(
        line,
        "front: crop [1, 2, 3, 4], pitch 8.5 x 9 px, cubes: [2.0,3.0]"
    );
    for code in codes() {
        let volume = 603u64.pow(3);
        let shown_reason = filled_in(code, too_large, &[&volume]);
        assert_eq!(shown_in(code, &reason), shown_reason);
        set_for_this_thread(code);
        let shown = failed.shown_text();
        set_for_this_thread("en");
        assert_eq!(
            shown,
            filled_in(
                code,
                "{0} could not be checked: {1}",
                &[&"Body", &shown_reason]
            )
        );
        assert_eq!(shown_in(code, &failed.text()), shown);
        assert_eq!(
            shown_in(code, &save),
            filled_in(
                code,
                "scene exceeds .vox single-model limit of 256 per axis (bounds {0}x{1}x{2})",
                &[&301, &1, &1]
            )
        );
        let front = tr_in_language(code, "front");
        assert_eq!(
            shown_in(code, &names),
            filled_in(code, "{0}, {1}", &[&front, &tr_in_language(code, "side")])
        );
        assert_eq!(
            shown_in(code, &line),
            filled_in(
                code,
                "{0}: crop {1}, pitch {2} x {3} px, cubes: {4}",
                &[&front, &"[1, 2, 3, 4]", &8.5, &9, &"[2.0,3.0]"]
            )
        );
    }
}

#[test]
fn the_oldest_messages_are_forgotten() {
    let mut built = Built::default();
    for n in 0..MAX_BUILT + 2 {
        let args = vec![(n.to_string(), false)];
        let template = "{0} voxels selected.";
        built.add(&format!("{n} voxels selected."), Parts { template, args });
        // The same message again takes no room.
        let args = vec![("7".to_owned(), false)];
        built.add("7 voxels selected.", Parts { template, args });
    }
    assert_eq!(built.messages.len(), MAX_BUILT);
    assert_eq!(built.order.len(), MAX_BUILT);
    assert!(!built.messages.contains_key("0 voxels selected."));
    let last = format!("{} voxels selected.", MAX_BUILT + 1);
    assert_eq!(
        built.messages[&*last].args[0].0,
        (MAX_BUILT + 1).to_string()
    );
}

/// The message inside another one is built right before it, and may be one
/// that was built long ago already.
#[test]
fn a_message_built_again_is_not_forgotten_for_the_next_one() {
    let mut built = Built::default();
    let mut add = |text: &str| {
        let args = Vec::new();
        built.add(text, Parts { template: "", args });
        built.messages.contains_key("inner")
    };
    add("inner");
    for n in 1..MAX_BUILT {
        add(&format!("{n} voxels selected."));
    }
    add("inner");
    assert!(add("outer: inner"));
    assert_eq!(built.order.len(), MAX_BUILT);
}

/// `text`'s translation in `code`, for a test to compare against.
fn tr_in_language(code: &str, text: &str) -> String {
    let index = LANGUAGES.iter().position(|l| l.code == code).unwrap();
    catalog(index).get(text).copied().unwrap_or(text).to_owned()
}

#[test]
fn headings_in_capitals_drop_greek_accents() {
    assert_eq!(upper("Αντικείμενο"), "ΑΝΤΙΚΕΙΜΕΝΟ");
    assert_eq!(upper("Σενάριο"), "ΣΕΝΑΡΙΟ");
    assert_eq!(upper("Πόζα"), "ΠΟΖΑ");
    assert_eq!(upper("ΰ ΐ ϊ"), "\u{03A5}\u{0308} \u{0399}\u{0308} Ϊ");
    assert_eq!(upper("Clips"), "CLIPS");
    assert_eq!(upper("Скрипт"), "СКРИПТ");
    assert_eq!(upper("Đối tượng"), "ĐỐI TƯỢNG");
    assert_eq!(upper("Größe"), "GRÖSSE");
}

#[test]
fn locales_match_by_code_and_language() {
    assert_eq!(match_locale("pt_BR.UTF-8"), Some("pt-BR"));
    assert_eq!(match_locale("pt-PT"), Some("pt-BR"));
    assert_eq!(match_locale("de-AT"), Some("de"));
    assert_eq!(match_locale("nn_NO"), Some("nb"));
    assert_eq!(match_locale("ru"), Some("ru"));
    assert_eq!(match_locale("en_US.UTF-8"), Some("en"));
    assert_eq!(match_locale("C"), None);
    assert_eq!(match_locale("ja_JP"), None);
}

#[test]
fn english_is_shown_until_a_language_is_chosen() {
    assert_eq!(current().code, "en");
    assert_eq!(tr("Save"), "Save");
}

#[test]
fn every_language_has_a_catalog_file() {
    let mut files: Vec<String> = std::fs::read_dir(locales_dir())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .collect();
    files.sort();
    let mut listed: Vec<String> = LANGUAGES[1..]
        .iter()
        .map(|language| format!("{}.tsv", language.code))
        .collect();
    listed.sort();
    assert_eq!(files, listed, "locales/ and i18n::LANGUAGES differ");
    for language in &LANGUAGES[1..] {
        let id = format!("@id\tlanguage.name\t{}", language.name);
        assert!(
            language.source.lines().any(|line| line == id),
            "locales/{}.tsv has no `{id}` line",
            language.code
        );
    }
}

/// Every non-comment line is a well-formed row, and no row repeats.
#[test]
fn every_catalog_line_is_well_formed() {
    let mut problems = Vec::new();
    for language in &LANGUAGES[1..] {
        let entries = language
            .source
            .lines()
            .filter(|line| {
                !line.trim().is_empty() && !line.starts_with('#') && !line.starts_with('@')
            })
            .count();
        let rows = rows(language.source);
        if rows.len() != entries {
            problems.push(format!(
                "{}: {} of {entries} lines are not context<TAB>source<TAB>translation \
                 with only \\n, \\t, and \\\\ escaped",
                language.code,
                entries - rows.len()
            ));
        }
        let keys: BTreeSet<String> = rows
            .iter()
            .map(|row| key(&row.context, &row.source))
            .collect();
        if keys.len() != rows.len() {
            problems.push(format!("{}: a row repeats", language.code));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_catalog_translates_every_string() {
    let required = required();
    let mut problems = Vec::new();
    for (index, language) in LANGUAGES.iter().enumerate().skip(1) {
        let translated = catalog(index);
        let listed: BTreeSet<String> = rows(language.source)
            .iter()
            .map(|row| key(&row.context, &row.source))
            .collect();
        let missing: Vec<_> = required
            .iter()
            .filter(|key| !translated.contains_key(key.as_str()))
            .collect();
        let stale: Vec<_> = listed
            .iter()
            .filter(|key| !required.contains(*key))
            .collect();
        if !missing.is_empty() {
            problems.push(format!(
                "{}: {} untranslated, such as {:?}",
                language.code,
                missing.len(),
                missing[0]
            ));
        }
        if !stale.is_empty() {
            problems.push(format!(
                "{}: {} no longer used, such as {:?}",
                language.code,
                stale.len(),
                stale[0]
            ));
        }
        for (key, text) in catalog(index) {
            if placeholders(key) != placeholders(text) {
                problems.push(format!(
                    "{}: {key:?} and {text:?} have different placeholders",
                    language.code
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "run `cargo test --offline --bin froxel -- --ignored sync_catalogs`, then translate:\n{}",
        problems.join("\n")
    );
}

/// Every letter a translation adds draws with the fonts every platform has
/// (`bundled_fonts`: egui's own and the bundled Vietnamese letters), which
/// the window falls back to where the system UI face lacks one.
#[test]
fn every_translation_has_glyphs_in_the_fallback_font() {
    let ctx = egui::Context::default();
    ctx.set_fonts(crate::bundled_fonts());
    ctx.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    let font = egui::FontId::proportional(14.0);
    let mut problems = Vec::new();
    ctx.fonts_mut(|fonts| {
        for (index, language) in LANGUAGES.iter().enumerate().skip(1) {
            let mut missing = BTreeSet::new();
            for (key, text) in catalog(index) {
                // A symbol the English text has too (an arrow, ⌘) is the
                // English fallback's, not the translation's.
                for c in text.chars().filter(|c| !key.contains(*c)) {
                    if !c.is_whitespace() && !fonts.has_glyph(&font, c) {
                        missing.insert(c);
                    }
                }
            }
            if !missing.is_empty() {
                problems.push(format!("{}: {missing:?}", language.code));
            }
        }
    });
    assert!(
        problems.is_empty(),
        "no glyph for:\n{}",
        problems.join("\n")
    );
}

/// Brings every catalog's rows in line with the sources: new strings get an
/// empty translation, strings no longer used go, the header stays. Run by
/// hand (see the top).
#[test]
#[ignore]
fn sync_catalogs() {
    let required = required();
    for language in &LANGUAGES[1..] {
        let path = locales_dir().join(format!("{}.tsv", language.code));
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let mut text: String = old
            .lines()
            .take_while(|line| line.starts_with('#') || line.starts_with('@') || line.is_empty())
            .map(|line| format!("{line}\n"))
            .collect();
        if !text.contains("@id\t") {
            text = format!("@id\tlanguage.name\t{}\n\n{text}", language.name);
        }
        let translations: BTreeMap<String, String> = rows(&old)
            .into_iter()
            .map(|row| (key(&row.context, &row.source), row.translation))
            .collect();
        for key in &required {
            let (context, source) = key.split_once('\u{4}').unwrap_or(("", key));
            let translation = translations.get(key).map_or("", String::as_str);
            text.push_str(&format!(
                "{}\t{}\t{}\n",
                escape(context),
                escape(source),
                escape(translation)
            ));
        }
        std::fs::write(&path, text).unwrap();
    }
}
