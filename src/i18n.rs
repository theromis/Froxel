//! The editor's interface language. English is written in the code; every
//! other language is a catalog in `locales/<code>.tsv` (context, English,
//! translation; the format of FilmCraft's catalogs), built into the binary.
//!
//! Panels wrap a literal in [`tr!`] (or [`trf!`] when it has `{0}`, `{1}`
//! placeholders, [`trc!`] when it needs a context, or [`tr_mark!`] when it
//! is translated later, where drawn) and pass schema labels and hints through
//! [`tr`] where they are drawn. The session keeps its messages in English,
//! built with [`tr_fmt!`], and [`tr_status`] translates them where they are
//! drawn. Only what a person reads in the window is translated: MCP, the
//! command line, Rhai, file formats, and `ui_inspect` stay English.
//! `docs/localization.md` describes adding a language and a string;
//! `tests/i18n.rs` fails when a catalog misses a string.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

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
pub fn fill(template: &str, args: &[&dyn Arg]) -> String {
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
                out.push_str(&value.text());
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
            &[$(&$arg as &dyn $crate::i18n::Arg),*],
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

/// An English message built from a template with `{0}`, `{1}`, ...
/// placeholders, such as a status line message that MCP and `ui_inspect`
/// read in English. The template is a catalog key (`tests/i18n.rs` reads it
/// as it does [`tr!`]), and [`message`] keeps what the text was built from,
/// so [`tr_status`] can translate it where it is drawn, with the messages
/// among its arguments. A label of the interface goes in as a [`Name`].
#[macro_export]
macro_rules! tr_fmt {
    ($text:literal $(, $arg:expr)* $(,)?) => {
        $crate::i18n::message($text, &[$(&$arg as &dyn $crate::i18n::Arg),*])
    };
}

/// An argument of [`trf!`] and [`tr_fmt!`].
pub trait Arg {
    /// The argument in English.
    fn text(&self) -> String;

    /// Whether it is a [`Name`].
    fn is_name(&self) -> bool {
        false
    }
}

impl<T: std::fmt::Display> Arg for T {
    fn text(&self) -> String {
        self.to_string()
    }
}

/// A marked label ([`tr_mark!`]) as an argument of [`tr_fmt!`], such as the
/// field a message is about. Any other argument is a value (`Body`,
/// `frog.vox`), which stays as it is, or a message of its own: one from
/// [`tr_fmt!`], or a marked sentence with its full stop.
pub struct Name<'a>(pub &'a str);

impl Arg for Name<'_> {
    fn text(&self) -> String {
        self.0.to_owned()
    }

    fn is_name(&self) -> bool {
        true
    }
}

/// [`fill`] for [`tr_fmt!`]: the English text, remembering its template and
/// arguments for [`tr_status`].
pub fn message(template: &'static str, args: &[&dyn Arg]) -> String {
    let text = fill(template, args);
    let args = args.iter().map(|arg| (arg.text(), arg.is_name())).collect();
    built().add(text.trim(), Parts { template, args });
    text
}

/// What a message was built from.
#[derive(Clone)]
struct Parts {
    template: &'static str,
    /// Each argument in English, and whether it is a [`Name`].
    args: Vec<(String, bool)>,
}

/// The messages built lately, by their English text without the space
/// around it.
#[derive(Default)]
struct Built {
    messages: HashMap<Arc<str>, Parts>,
    /// The same texts, the oldest first.
    order: VecDeque<Arc<str>>,
}

/// More messages than a status line ever holds.
const MAX_BUILT: usize = 4096;

impl Built {
    fn add(&mut self, text: &str, parts: Parts) {
        if let Some(known) = self.messages.get_mut(text) {
            *known = parts;
            // Now it is the newest: a message built right before the one it
            // is an argument of must not make room for that.
            let at = self.order.iter().rposition(|old| **old == *text);
            let text = at.and_then(|at| self.order.remove(at));
            self.order.extend(text);
            return;
        }
        if self.order.len() >= MAX_BUILT {
            if let Some(oldest) = self.order.pop_front() {
                self.messages.remove(&oldest);
            }
        }
        let text: Arc<str> = text.into();
        self.order.push_back(text.clone());
        self.messages.insert(text, parts);
    }
}

fn built() -> MutexGuard<'static, Built> {
    static BUILT: OnceLock<Mutex<Built>> = OnceLock::new();
    BUILT
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A status line message (English, as the session keeps it for MCP) in the
/// language shown: each marked text ([`tr_mark!`]) and each message built
/// with [`tr_fmt!`] in it, alone or joined with others. Anything else, such
/// as a file name or an operation's own error, stays as it is.
pub fn tr_status(text: &str) -> String {
    let index = shown_index();
    if index == 0 || text.is_empty() {
        return text.to_owned();
    }
    // The messages on the screen are drawn every frame: the last ones drawn
    // stay here, the latest at the end.
    type Drawn = (usize, Vec<(String, String)>);
    static DRAWN: OnceLock<Mutex<Drawn>> = OnceLock::new();
    let mut drawn = DRAWN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if drawn.0 != index {
        *drawn = (index, Vec::new());
    }
    let list = &mut drawn.1;
    let entry = match list.iter().position(|(english, _)| english == text) {
        Some(at) => list.remove(at),
        None => (text.to_owned(), translate(index, text)),
    };
    let shown = entry.1.clone();
    if list.len() >= 64 {
        list.remove(0);
    }
    list.push(entry);
    shown
}

/// [`tr_status`] in `LANGUAGES[index]`.
fn translate(index: usize, text: &str) -> String {
    // A message alone may be any marked text, a label too.
    match trimmed(index).get(text.trim()) {
        Some(shown) => in_place_of(text, shown),
        None => translate_joined(index, text, 0),
    }
}

/// `text` with each message in it translated, and what is between them, or
/// in no catalog, kept. `depth` counts the messages it is an argument of.
fn translate_joined(index: usize, text: &str, depth: usize) -> String {
    if let Some(shown) = translate_message(index, text, depth) {
        return shown;
    }
    if !text.trim().contains(' ') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let found = leading_message(index, rest)
            .and_then(|len| Some((len, translate_message(index, &rest[..len], depth)?)));
        let len = match found {
            Some((len, shown)) => {
                out.push_str(&shown);
                len
            }
            None => {
                let len = next_start(rest);
                out.push_str(&rest[..len]);
                len
            }
        };
        rest = &rest[len..];
    }
    out
}

/// `text` translated when it is one message: one that [`message`] built, or
/// a marked sentence.
fn translate_message(index: usize, text: &str, depth: usize) -> Option<String> {
    let core = text.trim();
    let catalog = trimmed(index);
    // The lock ends with the statement: the arguments look messages up too.
    let parts = built().messages.get(core).cloned();
    let Some(parts) = parts else {
        // In an argument a phrase ("edge filter") may be an object's name.
        let message = is_sentence(core) && (depth == 0 || ends_sentence(core));
        let shown = catalog.get(core).filter(|_| message)?;
        return Some(in_place_of(text, shown));
    };
    // Messages nest a few deep; more would be one that holds itself.
    if depth >= 8 {
        return None;
    }
    let template = catalog.get(parts.template.trim())?;
    let args: Vec<String> = parts
        .args
        .into_iter()
        .map(|(arg, is_name)| {
            if is_name {
                catalog.get(arg.trim()).map_or(arg, |shown| (*shown).into())
            } else {
                translate_joined(index, &arg, depth + 1)
            }
        })
        .collect();
    let args: Vec<&dyn Arg> = args.iter().map(|arg| arg as &dyn Arg).collect();
    Some(in_place_of(text, &fill(template, &args)))
}

/// `shown` with the space that `text` has around it.
fn in_place_of(text: &str, shown: &str) -> String {
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len().max(start);
    format!("{}{shown}{}", &text[..start], &text[end..])
}

/// Whether a marked text reads as a message. A label ("Rounded box") or a
/// single word is as likely an object's name or a value.
fn is_sentence(text: &str) -> bool {
    text.contains(' ') && (!text.starts_with(char::is_uppercase) || text.contains(['.', ':']))
}

fn ends_sentence(text: &str) -> bool {
    text.ends_with(['.', ':', '!', '?'])
}

/// The length of the longest message `text` starts with, after any space.
fn leading_message(index: usize, text: &str) -> Option<usize> {
    let core = text.trim_start();
    let built = built();
    let messages = built.messages.keys().map(|message| &**message);
    let sentences = trimmed(index)
        .keys()
        .map(String::as_str)
        .filter(|sentence| is_sentence(sentence))
        // One without a full stop is a message only where the text ends one.
        .filter(|sentence| {
            ends_sentence(sentence)
                || core
                    .strip_prefix(sentence)
                    .is_some_and(|rest| !rest.starts_with(char::is_whitespace))
        });
    let longest = messages
        .chain(sentences)
        .filter(|message| core.strip_prefix(message).is_some_and(ends_message))
        .map(str::len)
        .max()?;
    (longest > 0).then_some(text.len() - core.len() + longest)
}

/// Whether a message may end where `rest` begins.
fn ends_message(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some('.' | ',' | ';' | ':' | ')') => chars.next().is_none_or(|c| !c.is_alphanumeric()),
        Some(c) => c.is_whitespace(),
    }
}

/// How much of `text` to keep as it is before a message may start again:
/// past a sentence, a colon, or whatever is not a word.
fn next_start(text: &str) -> usize {
    if !text.starts_with(char::is_alphanumeric) {
        return text.chars().next().map_or(0, char::len_utf8);
    }
    [". ", ": ", "; ", "! ", "? ", "\n"]
        .iter()
        .filter_map(|mark| Some(text.find(mark)? + mark.len()))
        .min()
        .unwrap_or(text.len())
}

/// `LANGUAGES[index]`'s catalog without contexts, the space around each
/// source and translation trimmed: a message such as
/// `" This file carries a script."` is marked with the space that joins it
/// to the one before it.
fn trimmed(index: usize) -> &'static HashMap<String, &'static str> {
    static ALL: OnceLock<Vec<OnceLock<HashMap<String, &'static str>>>> = OnceLock::new();
    let all = ALL.get_or_init(|| LANGUAGES.iter().map(|_| OnceLock::new()).collect());
    all[index].get_or_init(|| {
        catalog(index)
            .iter()
            .filter(|(source, _)| !source.contains('\u{4}'))
            .map(|(source, shown)| (source.trim().to_owned(), shown.trim()))
            .collect()
    })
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
    let text = crate::fs::read_to_string(path).ok()?;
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
    let mut value = crate::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    value["language"] = code.into();
    if let Some(dir) = path.parent() {
        let _ = crate::fs::create_dir_all(dir);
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
    #[cfg(target_arch = "wasm32")]
    found.extend(crate::web::languages());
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
