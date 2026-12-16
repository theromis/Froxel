//! The editor's interface language. English is written in the code; every
//! other language is a catalog in `locales/<code>.tsv` (context, English,
//! translation; the format of FilmCraft's catalogs), built into the binary.
//!
//! Panels wrap a literal in [`tr!`] (or [`trf!`] when it has `{0}`, `{1}`
//! placeholders, [`trc!`] when it needs a context, or [`tr_mark!`] when it
//! is translated later, where drawn) and pass schema labels and hints through [`tr`] where they
//! are drawn. Only what a person reads in the window is translated: MCP,
//! the command line, Rhai, status replies, file formats, and `ui_inspect`
//! ids stay English. `docs/localization.md` describes adding a language and
//! a string; `tests/i18n.rs` fails when a catalog misses a string.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// One interface language.
pub struct Language {
    /// BCP 47 code, as the catalog file is named.
    pub code: &'static str,
    /// The language's name in itself, as the Language menu lists it.
    pub name: &'static str,
    /// The catalog's TSV, empty for English.
    source: &'static str,
}

macro_rules! languages {
    ($($code:literal => $name:literal),* $(,)?) => {
        /// English first, then every catalog in `locales/`.
        pub const LANGUAGES: &[Language] = &[
            Language { code: "en", name: "English", source: "" },
            $(Language {
                code: $code,
                name: $name,
                source: include_str!(concat!("../locales/", $code, ".tsv")),
            },)*
        ];
    };
}

languages! {
    "bg" => "Български",
    "cs" => "Čeština",
    "da" => "Dansk",
    "de" => "Deutsch",
    "el" => "Ελληνικά",
    "es" => "Español",
    "fi" => "Suomi",
    "fr" => "Français",
    "hu" => "Magyar",
    "id" => "Bahasa Indonesia",
    "it" => "Italiano",
    "nb" => "Norsk bokmål",
    "nl" => "Nederlands",
    "pl" => "Polski",
    "pt-BR" => "Português (Brasil)",
    "ro" => "Română",
    "ru" => "Русский",
    "sk" => "Slovenčina",
    "sv" => "Svenska",
    "tr" => "Türkçe",
    "uk" => "Українська",
    "vi" => "Tiếng Việt",
}

/// The index into [`LANGUAGES`] of the language shown. English until
/// [`init`] or [`set`] picks another, so tests and the headless commands
/// stay English.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    /// A test's own language, so tests in other threads stay English.
    static TEST_LANGUAGE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Shows `code` on this thread only, for a layout test in one language.
#[cfg(test)]
pub fn set_for_this_thread(code: &str) {
    TEST_LANGUAGE.with(|language| language.set(index_of(code)));
}

fn shown_index() -> usize {
    #[cfg(test)]
    if let Some(index) = TEST_LANGUAGE.with(std::cell::Cell::get) {
        return index;
    }
    CURRENT.load(Ordering::Relaxed)
}

/// The language shown.
pub fn current() -> &'static Language {
    &LANGUAGES[shown_index()]
}

/// Shows `code` from now on; an unknown code is English.
pub fn set(code: &str) {
    CURRENT.store(index_of(code).unwrap_or(0), Ordering::Relaxed);
}

/// `text` in the language shown, or `text` itself when it is English or the
/// catalog has no translation.
pub fn tr(text: &str) -> &str {
    let index = shown_index();
    if index == 0 {
        return text;
    }
    catalog(index).get(text).copied().unwrap_or(text)
}

/// [`tr`] of `text` in `context`, for an English word that needs two
/// translations (Smooth the verb, Smooth the profile). Reached through
/// [`trc!`], which no window string needs yet.
#[allow(dead_code)]
pub fn tr_in<'a>(context: &str, text: &'a str) -> &'a str {
    let index = shown_index();
    if index == 0 {
        return text;
    }
    catalog(index)
        .get(&key(context, text))
        .copied()
        .unwrap_or(text)
}

/// A catalog key: the English text, after its context when it has one.
pub(crate) fn key(context: &str, text: &str) -> String {
    if context.is_empty() {
        text.to_owned()
    } else {
        format!("{context}\u{4}{text}")
    }
}

/// `template` with `{0}`, `{1}`, ... replaced by `args`, so a translation
/// may put them in another order.
pub fn fill(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let arg = after.find('}').and_then(|close| {
            let index: usize = after[..close].parse().ok()?;
            Some((args.get(index)?, close))
        });
        match arg {
            Some((value, close)) => {
                out.push_str(&value.to_string());
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A literal shown in the window, in the language shown. The literal is the
/// catalog key; `tests/i18n.rs` reads every one from the sources.
#[macro_export]
macro_rules! tr {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
}

/// [`tr!`] of a literal with `{0}`, `{1}`, ... placeholders, filled with
/// the arguments in order.
#[macro_export]
macro_rules! trf {
    ($text:literal $(, $arg:expr)* $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::tr($text),
            &[$(&$arg as &dyn ::std::fmt::Display),*],
        )
    };
}

/// [`tr!`] of a literal in a context, a word that needs two translations:
/// `trc!("profile", "Smooth")`.
#[macro_export]
macro_rules! trc {
    ($context:literal, $text:literal) => {
        $crate::i18n::tr_in($context, $text)
    };
}

/// A literal kept in English here but translated where it is drawn, with
/// [`tr`] (gettext's `N_`): a name a table or a `match` returns that MCP or
/// a file also reads. `tests/i18n.rs` reads it into the catalogs as it does
/// [`tr!`].
#[macro_export]
macro_rules! tr_mark {
    ($text:literal) => {
        $text
    };
}

/// The parsed catalog of `LANGUAGES[index]`, read once.
pub(crate) fn catalog(index: usize) -> &'static HashMap<String, &'static str> {
    static CATALOGS: OnceLock<Vec<OnceLock<HashMap<String, &'static str>>>> = OnceLock::new();
    let all = CATALOGS.get_or_init(|| LANGUAGES.iter().map(|_| OnceLock::new()).collect());
    all[index].get_or_init(|| parse(LANGUAGES[index].source))
}

/// A catalog's entries by [`key`], empty translations left out (they fall
/// back to English). The strings live as long as the program.
fn parse(source: &str) -> HashMap<String, &'static str> {
    rows(source)
        .into_iter()
        .filter(|row| !row.translation.is_empty())
        .map(|row| {
            let text = &*Box::leak(row.translation.into_boxed_str());
            (key(&row.context, &row.source), text)
        })
        .collect()
}

/// One line of a catalog.
#[derive(Debug, PartialEq)]
pub(crate) struct Row {
    pub context: String,
    pub source: String,
    pub translation: String,
}

/// The entries of a catalog: `context <TAB> source <TAB> translation` per
/// line, `\n`, `\t`, and `\\` escaped. Lines starting with `#` or `@` (the
/// `@id language.name` line), blank lines, and malformed lines are skipped;
/// `tests/i18n.rs` reports the malformed ones.
pub(crate) fn rows(source: &str) -> Vec<Row> {
    source
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#') && !line.starts_with('@'))
        .filter_map(|line| {
            let mut columns = line.split('\t');
            let row = Row {
                context: unescape(columns.next()?)?,
                source: unescape(columns.next()?)?,
                translation: unescape(columns.next().unwrap_or(""))?,
            };
            (columns.next().is_none() && !row.source.is_empty()).then_some(row)
        })
        .collect()
}

/// A column's text: `\n`, `\t`, and `\\` unescaped; any other backslash is
/// refused.
fn unescape(column: &str) -> Option<String> {
    let mut out = String::with_capacity(column.len());
    let mut chars = column.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            'n' => '\n',
            't' => '\t',
            '\\' => '\\',
            _ => return None,
        });
    }
    Some(out)
}

/// `text` as a catalog column (`sync_catalogs` writes them).
#[cfg(test)]
pub(crate) fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

fn index_of(code: &str) -> Option<usize> {
    LANGUAGES
        .iter()
        .position(|language| language.code.eq_ignore_ascii_case(code))
}

/// The language a locale name such as `pt_BR.UTF-8`, `de-AT`, or `nn`
/// means: the exact code, else its language part, else none.
pub fn match_locale(locale: &str) -> Option<&'static str> {
    let name = locale
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .replace('_', "-");
    if name.is_empty() || name.eq_ignore_ascii_case("C") || name.eq_ignore_ascii_case("POSIX") {
        return None;
    }
    if let Some(index) = index_of(&name) {
        return Some(LANGUAGES[index].code);
    }
    let base = name.split('-').next().unwrap_or("").to_ascii_lowercase();
    let base = match base.as_str() {
        // Norwegian: Nynorsk and the bare macrolanguage read Bokmål.
        "no" | "nn" => "nb",
        "pt" => "pt-BR",
        other => other,
    };
    index_of(base).map(|index| LANGUAGES[index].code)
}

/// Picks the language at start: `FROXEL_LANG`, else the one chosen in the
/// Language menu, else the system's, else English.
pub fn init() {
    let chosen = std::env::var("FROXEL_LANG")
        .ok()
        .filter(|code| !code.is_empty())
        .or_else(saved);
    match chosen {
        Some(code) if code != "auto" => set(match_locale(&code).unwrap_or("en")),
        _ => set(system().unwrap_or("en")),
    }
}

/// The language the Language menu saved, or `auto` for the system's.
pub fn saved() -> Option<String> {
    let path = settings_file()?;
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value["language"].as_str().map(str::to_owned)
}

/// Shows `code` (or the system's language for `auto`) and remembers it.
pub fn choose(code: &str) {
    if code == "auto" {
        set(system().unwrap_or("en"));
    } else {
        set(code);
    }
    let Some(path) = settings_file() else {
        return;
    };
    let mut value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    value["language"] = code.into();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&value) {
        let _ = crate::state::storage::replace(&path, &bytes);
    }
}

/// `settings.json` in Froxel's support folder, or `FROXEL_SETTINGS`.
fn settings_file() -> Option<std::path::PathBuf> {
    crate::paths::support_file("FROXEL_SETTINGS", "settings.json")
}

/// The system's interface language, when it is one of [`LANGUAGES`].
pub fn system() -> Option<&'static str> {
    system_locales()
        .iter()
        .find_map(|locale| match_locale(locale))
}

fn system_locales() -> Vec<String> {
    let mut found = Vec::new();
    // The languages the user ordered in Settings, on a Mac and an iPhone alike.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        use objc2_foundation::{NSString, NSUserDefaults};
        let defaults = NSUserDefaults::standardUserDefaults();
        if let Some(list) = defaults.stringArrayForKey(&NSString::from_str("AppleLanguages")) {
            for name in list.iter() {
                found.push(name.to_string());
            }
        }
    }
    #[cfg(target_os = "android")]
    if let Some(tag) = android_locale() {
        found.push(tag);
    }
    // LANGUAGE is a colon-separated preference list (GNU gettext).
    if let Ok(list) = std::env::var("LANGUAGE") {
        found.extend(list.split(':').map(str::to_owned));
    }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var) {
            found.push(value);
        }
    }
    found.retain(|name| !name.is_empty());
    found
}

/// Android's language, `Locale.getDefault().toLanguageTag()` (`pt-BR`,
/// `nb-NO`): the process environment says nothing about it.
#[cfg(target_os = "android")]
fn android_locale() -> Option<String> {
    use jni::objects::JString;
    use jni::{jni_sig, jni_str, JavaVM};

    let app = crate::ANDROID_APP.lock().ok()?.clone()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<String> {
        let locale = env
            .call_static_method(
                jni_str!("java/util/Locale"),
                jni_str!("getDefault"),
                jni_sig!(() -> java.util.Locale),
                &[],
            )?
            .l()?;
        let tag = env
            .call_method(
                &locale,
                jni_str!("toLanguageTag"),
                jni_sig!(() -> java.lang.String),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(tag)?.try_to_string(env)
    })
    .ok()
}

/// `text` in capitals for a heading. Greek drops its accents in capitals
/// (`Αντικείμενο` is `ΑΝΤΙΚΕΙΜΕΝΟ`, not `ΑΝΤΙΚΕΊΜΕΝΟ`); the diaeresis stays.
pub fn upper(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.to_uppercase().chars() {
        let c = match c {
            '\u{0386}' => 'Α',
            '\u{0388}' => 'Ε',
            '\u{0389}' => 'Η',
            '\u{038A}' => 'Ι',
            '\u{038C}' => 'Ο',
            '\u{038E}' => 'Υ',
            '\u{038F}' => 'Ω',
            // ΐ and ΰ come out as a capital, a diaeresis, and an acute.
            '\u{0301}' if out.ends_with('\u{0308}') => continue,
            c => c,
        };
        out.push(c);
    }
    out
}

#[cfg(test)]
#[path = "../tests/i18n.rs"]
mod tests;
