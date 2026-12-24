# Interface languages

The editor window is translated. English is written in the code. Each other
language is a catalog, `locales/<code>.tsv`, built into the binary
(`src/i18n.rs`). The format is the one FilmCraft's catalogs use:

```text
@id	language.name	Deutsch
# Comment lines start with #.
	Save	Speichern
profile	Smooth	Glatt
```

Each row is `context <TAB> English source <TAB> translation`. The context
is empty except for an English word that needs two translations. Inside a
column, `\n`, `\t`, and `\\` are escaped, and any other backslash is
refused. The `@id language.name` line names the language in itself. An
empty translation shows the English text.

Languages: Bulgarian, Czech, Danish, Dutch, Finnish, French, German, Greek,
Hungarian, Indonesian, Italian, Norwegian Bokmål, Polish, Portuguese
(Brazil), Romanian, Russian, Slovak, Spanish, Swedish, Turkish, Ukrainian,
and Vietnamese. Scripts the egui text renderer cannot lay out are not
offered: right-to-left scripts (Arabic, Hebrew) and shaped scripts
(Devanagari, Thai). Chinese, Japanese, and Korean would need a bundled CJK
font and are not offered either.

## Choosing a language

The window starts in the first of these that names a listed language:

1. `FROXEL_LANG` (a code such as `de` or `pt-BR`, or `auto`).
2. The language picked in the Language menu. On macOS it is in the
   application menu, on a phone or tablet it is at the end of the Scene
   sheet, and elsewhere it is at the end of File. The pick is saved
   as `language` in `settings.json` in Froxel's support folder, or in the
   file `FROXEL_SETTINGS` names.
3. The system language: the language list of macOS or iOS, Android's
   `Locale.getDefault()`, the browser's `navigator.languages`, then
   `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, and `LANG`.

Otherwise the window is English. System Language in the menu clears the
saved pick. A pick takes effect at once.

## What is translated

Only text a person reads in the window is translated: panels, tool options,
menus, tooltips, the Model Library, Sprite Studio, and dialogs. The labels
and hints that panels draw from the tool registry (`ops/schema.rs` and
`ops/panel.rs`) are translated where they are drawn.

These stay English, because they are shared with MCP, the command line, Rhai,
and the tests:

- MCP replies, tool descriptions, and the `ui_inspect` ids;
- `froxel --help` and `froxel run`;
- the status line's text as the session keeps it, which MCP `ui_inspect`
  reports and the tests read;
- an operation's own error messages from MCP and the file readers, such as
  a `.vox` chunk that cannot be read;
- file contents.

The status line is translated where it is drawn, on a computer and on a
phone or tablet, by `crate::i18n::tr_status`. `tr_fmt!` keeps what each
English message was built from, so `tr_status` puts the same values into the
translated template. Messages joined in one status, such as a load's warnings
after `Loaded 5 voxels from frog.vox.`, are translated one by one. Text built
any other way, such as an operation's own error, stays as it is.
Sprite Studio's message, the Model Library's message, a phone's file
prompts, and the report lines under Measure sheet and Pixelate views go
through it too.

A tooltip ends with its MCP argument (`(MCP fill_box mode)`) in English.

## Adding a string

Wrap a literal that is drawn in the window:

- `tr!("Fill")` is a `&'static str` in the current language.
- `trf!("Cells: {0}", count)` is a `String` whose positional placeholders a
  translation may reorder. There are no plural forms: a count is written as
  a label, `Cells: {0}` or `(points: {0})`, never `{0} cells`, which reads
  "1 cells" in English and takes the wrong form in Russian, Polish, or
  Czech for most numbers. Translations keep that shape (`Ячеек: {0}`);
  languages whose noun does not change after a number (Hungarian, Turkish,
  Indonesian, Vietnamese) may keep the number first.
- `trc!("profile", "Smooth")` is `tr!` in a context, for a word with two
  meanings.
- `tr_mark!("Sphere")` stays English. It marks a name that MCP or a file
  also uses. Translate it where it is drawn with `crate::i18n::tr(name)`.
- A status line message is English in the session. Mark a plain one with
  `tr_mark!("Nothing to smooth.")`, and build one with values with
  `tr_fmt!("Saved render to {0}.", file)`: the English text with `{0}`,
  `{1}`, ... filled in, its template a catalog key. An argument that is
  itself such a message (an error, a note) is translated with it; one that
  is no whole sentence needs `tr_fmt!` too, as in `tr_fmt!("within budget")`.
  Any other argument is a value, such as an object's or a file's name, and
  stays as it is. A label of the window, such as a field, a tool, or a view,
  goes in as `Name(tr_mark!("Seed"))` and is translated. Join messages with
  a space, a comma, or a semicolon, and do not change the text of a built
  one.

Then update the catalogs and fill in the new empty translations:

```sh
cargo test --offline --bin froxel -- --ignored sync_catalogs
```

`tests/i18n.rs` fails in these cases:

- a catalog lacks a string, or keeps one that is no longer used;
- a row is malformed or repeats;
- a translation's `{0}` placeholders differ from the English ones;
- a translation uses a character that egui's own fonts cannot draw.

## Adding a language

Add the code and the language's own name to `languages!` in
`src/i18n.rs`. Create `locales/<code>.tsv` with its `@id language.name`
line. Then run
`sync_catalogs` and translate every value. If the language needs a script
other than Latin, Cyrillic, or Greek, bundle a font for it in
`install_ui_font` (`src/main.rs`) first.
