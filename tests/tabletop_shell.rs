//! The shell's texts (`shell.rs`): the Swift sources and the list agree, and
//! a text is translated, filled, and refused when it is not listed.

use super::*;

const SOURCES: &str = "visionos/FroxelTabletop/Sources/TabletopUI";

/// The Swift files of the shell, with their text.
fn swift() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SOURCES);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "swift"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&path).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// The string literal starting just after `at` (the opening quote).
fn literal(text: &str, at: usize) -> String {
    let mut out = String::new();
    let mut chars = text[at..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            _ => out.push(c),
        }
    }
    out
}

/// Whether a Swift literal has a letter outside its `\(...)` interpolations.
fn words(literal: &str) -> bool {
    let mut depth = 0;
    let mut chars = literal.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'(') => {
                chars.next();
                depth += 1;
            }
            '(' if depth > 0 => depth += 1,
            ')' if depth > 0 => depth -= 1,
            c if depth == 0 && c.is_alphabetic() => return true,
            _ => {}
        }
    }
    false
}

#[test]
fn every_shell_text_is_listed_and_every_listed_one_is_used() {
    let mut used = std::collections::BTreeSet::new();
    for (name, text) in swift() {
        if name == "SelfTest.swift" {
            continue;
        }
        for (at, _) in text.match_indices("L(\"") {
            let english = literal(&text, at + 3);
            assert!(
                TEXTS.contains(&english.as_str()),
                "{name}: L(\"{english}\") is not in shell::TEXTS"
            );
            used.insert(english);
        }
        // A text a control or a status line shows goes through L.
        for lead in [
            "Text(\"",
            "Button(\"",
            "Section(\"",
            "Toggle(\"",
            "Picker(\"",
            "Stepper(\"",
            "Label(\"",
            ".alert(\"",
            ".accessibilityLabel(\"",
            "status = \"",
        ] {
            for (at, _) in text.match_indices(lead) {
                let shown = literal(&text, at + lead.len());
                // An empty status clears the line; "\(error)" passes a value on.
                if !words(&shown) {
                    continue;
                }
                panic!("{name}: {lead}{shown}\" is shown untranslated; write L(\"{shown}\")");
            }
        }
    }
    for english in TEXTS {
        assert!(
            used.contains(*english),
            "shell::TEXTS has \"{english}\", which no Swift file uses"
        );
    }
}

#[test]
fn a_literal_has_words_outside_its_interpolations() {
    assert!(!words(""));
    assert!(!words("\\(error)"));
    assert!(!words("\\(f(x)) \\(y)"));
    assert!(words("Saved \\(name)."));
}

#[test]
fn a_shell_text_is_translated_filled_and_refused_when_unlisted() {
    crate::i18n::set_for_this_thread("en");
    assert_eq!(
        text("Place {0} on the table", "Frog").unwrap(),
        "Place Frog on the table"
    );
    assert_eq!(text("Undo", "").unwrap(), "Undo");
    assert!(text("Not a shell text", "").is_none());
    crate::i18n::set_for_this_thread("ru");
    let undo = text("Undo", "").unwrap();
    assert_ne!(undo, "Undo", "the Russian catalog translates Undo");
    let placed = text("Place {0} on the table", "Frog").unwrap();
    assert!(
        placed.contains("Frog") && !placed.contains("{0}"),
        "{placed}"
    );
    crate::i18n::set_for_this_thread("en");
}
