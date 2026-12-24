//! File and Edit commands shared by the macOS menu bar in `native_menu.rs`
//! and the in-window strip in `menu_bar.rs`. Both menus are built from
//! [`MENUS`], so labels, order, and shortcuts cannot drift apart.

use egui::{Key, KeyboardShortcut, Modifiers};

use crate::state::Session;

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    New,
    Open,
    Library,
    Save,
    SaveAs,
    ImportMesh,
    ExportMesh,
    ExportModels,
    SpriteStudio,
    Close,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    NewObject,
    Duplicate,
    Deselect,
    FrameSelected,
    FrameAll,
}

pub enum Entry {
    Item(Action),
    OpenRecent,
    /// Grant Folder Access…, shown only in the App Sandbox (`sandbox.rs`).
    GrantFolder,
    Separator,
}

/// The label of [`Entry::GrantFolder`].
pub const GRANT_FOLDER: &str = tr_mark!("Grant Folder Access…");

/// What [`Entry::GrantFolder`] does, for its tooltip in the in-window menu.
pub const GRANT_FOLDER_HINT: &str = tr_mark!(
    "The Mac App Store build is sandboxed: MCP tools reach \
     only files you opened or saved here and the folders you grant. A granted folder stays \
     granted after a relaunch."
);

pub struct Menu {
    pub title: &'static str,
    pub entries: &'static [Entry],
}

/// Quit is not listed: on macOS it lives in the application menu, and the
/// in-window strip appends it to File.
pub const MENUS: &[Menu] = &[
    Menu {
        title: tr_mark!("File"),
        entries: &[
            Entry::Item(Action::New),
            Entry::Item(Action::Open),
            Entry::OpenRecent,
            Entry::Item(Action::Library),
            Entry::GrantFolder,
            Entry::Separator,
            Entry::Item(Action::Save),
            Entry::Item(Action::SaveAs),
            Entry::Separator,
            Entry::Item(Action::ImportMesh),
            Entry::Item(Action::ExportMesh),
            Entry::Item(Action::ExportModels),
            Entry::Item(Action::SpriteStudio),
            Entry::Separator,
            Entry::Item(Action::Close),
        ],
    },
    Menu {
        title: tr_mark!("Edit"),
        entries: &[
            Entry::Item(Action::Undo),
            Entry::Item(Action::Redo),
            Entry::Separator,
            Entry::Item(Action::Cut),
            Entry::Item(Action::Copy),
            Entry::Item(Action::Paste),
            Entry::Item(Action::Delete),
            Entry::Item(Action::NewObject),
            Entry::Item(Action::Duplicate),
            Entry::Item(Action::Deselect),
        ],
    },
    Menu {
        title: tr_mark!("View"),
        entries: &[
            Entry::Item(Action::FrameSelected),
            Entry::Item(Action::FrameAll),
        ],
    },
];

const ALL: [Action; 22] = [
    Action::New,
    Action::Open,
    Action::Library,
    Action::Save,
    Action::SaveAs,
    Action::ImportMesh,
    Action::ExportMesh,
    Action::ExportModels,
    Action::SpriteStudio,
    Action::Close,
    Action::Quit,
    Action::Undo,
    Action::Redo,
    Action::Cut,
    Action::Copy,
    Action::Paste,
    Action::Delete,
    Action::NewObject,
    Action::Duplicate,
    Action::Deselect,
    Action::FrameSelected,
    Action::FrameAll,
];

/// True when the macOS application menu carries these commands. It then
/// owns their shortcuts and the window shows no menu strip. Set
/// `FROXEL_NO_NATIVE_MENU` to use the in-window strip instead.
pub fn native() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("FROXEL_NO_NATIVE_MENU").is_none()
}

impl Action {
    #[cfg(target_os = "macos")]
    pub fn id(self) -> &'static str {
        match self {
            Action::New => "new",
            Action::Open => "open",
            Action::Library => "library",
            Action::Save => "save",
            Action::SaveAs => "save-as",
            Action::ImportMesh => "import-mesh",
            Action::ExportMesh => "export",
            Action::ExportModels => "export-models",
            Action::SpriteStudio => "sprite-studio",
            Action::Close => "close",
            Action::Quit => "quit",
            Action::Undo => "undo",
            Action::Redo => "redo",
            Action::Cut => "cut",
            Action::Copy => "copy",
            Action::Paste => "paste",
            Action::Delete => "delete",
            Action::NewObject => "new-object",
            Action::Duplicate => "duplicate",
            Action::Deselect => "deselect",
            Action::FrameSelected => "frame-selected",
            Action::FrameAll => "frame-all",
        }
    }

    #[cfg(target_os = "macos")]
    pub fn from_id(id: &str) -> Option<Action> {
        ALL.into_iter().find(|action| action.id() == id)
    }

    /// The English label; [`Self::shown_label`] is the one drawn.
    pub fn label(self) -> &'static str {
        match self {
            Action::New => tr_mark!("New"),
            Action::Open => tr_mark!("Open…"),
            Action::Library => tr_mark!("Model Library…"),
            Action::Save => tr_mark!("Save"),
            Action::SaveAs => tr_mark!("Save As…"),
            Action::ImportMesh => tr_mark!("Import Mesh…"),
            Action::ExportMesh => tr_mark!("Export Mesh…"),
            Action::ExportModels => tr_mark!("Export Models…"),
            Action::SpriteStudio => tr_mark!("Sprite Studio…"),
            Action::Close => tr_mark!("Close"),
            Action::Quit => tr_mark!("Quit Froxel"),
            Action::Undo => tr_mark!("Undo"),
            Action::Redo => tr_mark!("Redo"),
            Action::Cut => tr_mark!("Cut"),
            Action::Copy => tr_mark!("Copy"),
            Action::Paste => tr_mark!("Paste"),
            Action::Delete => tr_mark!("Delete"),
            Action::NewObject => tr_mark!("New Object"),
            Action::Duplicate => tr_mark!("Duplicate"),
            Action::Deselect => tr_mark!("Deselect"),
            Action::FrameSelected => tr_mark!("Frame Selected"),
            Action::FrameAll => tr_mark!("Frame All"),
        }
    }

    /// A key with no modifier, which the window takes only while no text
    /// field has the keyboard (`Session::take_keys`). The macOS menu shows
    /// it in the label instead of as a key equivalent, since AppKit would
    /// take it from a field being typed in.
    pub fn window_key(self) -> bool {
        self.shortcut().modifiers.is_none()
    }

    /// The label in the interface language.
    pub fn shown_label(self) -> &'static str {
        crate::i18n::tr(self.label())
    }

    pub fn shortcut(self) -> KeyboardShortcut {
        let (modifiers, key) = match self {
            Action::New => (CMD, Key::N),
            Action::Open => (CMD, Key::O),
            Action::Library => (CMD_SHIFT, Key::L),
            Action::Save => (CMD, Key::S),
            Action::SaveAs => (CMD_SHIFT, Key::S),
            Action::ImportMesh => (CMD_SHIFT, Key::I),
            Action::ExportMesh => (CMD_SHIFT, Key::E),
            Action::ExportModels => (CMD_SHIFT, Key::M),
            Action::SpriteStudio => (CMD_SHIFT, Key::P),
            Action::Close => (CMD, Key::W),
            Action::Quit => (CMD, Key::Q),
            Action::Undo => (CMD, Key::Z),
            Action::Redo => (CMD_SHIFT, Key::Z),
            Action::Cut => (CMD, Key::X),
            Action::Copy => (CMD, Key::C),
            Action::Paste => (CMD, Key::V),
            Action::Delete => (CMD, Key::Backspace),
            Action::NewObject => (CMD_SHIFT, Key::N),
            Action::Duplicate => (CMD, Key::D),
            Action::Deselect => (CMD_SHIFT, Key::D),
            // Home is Fn+Left Arrow on a Mac laptop keyboard.
            Action::FrameSelected => (Modifiers::NONE, Key::Period),
            Action::FrameAll => (Modifiers::NONE, Key::Home),
        };
        KeyboardShortcut::new(modifiers, key)
    }

    pub fn run(self, session: &mut Session, ctx: &egui::Context) {
        match self {
            Action::New => {
                if session.confirm_close() {
                    session.new_document();
                }
            }
            Action::Open => session.open_dialog(),
            Action::Library => session.library_open = !session.library_open,
            Action::Save => session.save(),
            Action::SaveAs => session.save_as(),
            Action::ImportMesh => session.import_mesh_dialog(),
            Action::ExportMesh => session.export_mesh_dialog(),
            Action::ExportModels => session.export_models_dialog(),
            Action::SpriteStudio => {
                session.sprites_open = !session.sprites_open;
                session.library_open = false;
            }
            Action::Close | Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::Undo => session.undo(),
            Action::Redo => session.redo(),
            Action::Cut | Action::Copy => {
                let copies = !session.picked.is_empty();
                if self == Action::Cut {
                    session.cut_picked();
                } else {
                    session.copy_picked();
                }
                // The window gets Ctrl+V as egui's Paste, which comes only
                // while the system's clipboard holds text.
                if copies && !native() {
                    ctx.copy_text(crate::i18n::tr_status(&session.status));
                }
            }
            Action::Paste => session.paste_clipboard(),
            Action::Delete => session.delete_picked(),
            Action::NewObject => session.new_object(),
            Action::Duplicate => session.duplicate_object(),
            Action::Deselect => session.deselect(),
            Action::FrameSelected => {
                session.frame_selection();
            }
            Action::FrameAll => {
                session.frame_all();
            }
        }
        ctx.request_repaint();
    }
}

/// The title of the Language menu, and its first item, which follows the
/// system's language.
pub const LANGUAGE: &str = tr_mark!("Language");
pub const SYSTEM_LANGUAGE: &str = tr_mark!("System Language");

/// The Language menu's items: `auto` for the system's language, then every
/// language by its own name, and whether each is the one chosen.
pub fn language_items() -> Vec<(&'static str, String, bool)> {
    let saved = crate::i18n::saved().unwrap_or_else(|| "auto".to_owned());
    let current = crate::i18n::current().code;
    let mut items = vec![(
        "auto",
        crate::i18n::tr(SYSTEM_LANGUAGE).to_owned(),
        saved == "auto",
    )];
    for language in crate::i18n::LANGUAGES {
        items.push((
            language.code,
            language.name.to_owned(),
            saved != "auto" && language.code == current,
        ));
    }
    items
}

/// Consumes the first menu shortcut pressed this frame. Shortcuts with
/// more modifiers go first, because egui matches Cmd+Z on Cmd+Shift+Z.
/// `picked` says that voxels are: without them Cut and Copy are for the text
/// marked in a label.
pub fn consume_shortcut(input: &mut egui::InputState, picked: bool) -> Option<Action> {
    // egui gives the window these three as events, not as keys.
    let clipboard = |event: &egui::Event| match event {
        egui::Event::Cut if picked => Some(Action::Cut),
        egui::Event::Copy if picked => Some(Action::Copy),
        egui::Event::Paste(_) => Some(Action::Paste),
        _ => None,
    };
    if let Some(action) = input.events.iter().find_map(clipboard) {
        input.events.retain(|event| clipboard(event).is_none());
        return Some(action);
    }
    let mut actions = ALL;
    actions.sort_by_key(|action| std::cmp::Reverse(action.shortcut().modifiers.shift));
    actions
        .into_iter()
        .find(|action| input.consume_shortcut(&action.shortcut()))
}

/// Consumes the first modifier-free menu key ([`Action::window_key`])
/// pressed this frame, for the macOS menu, which does not own them.
pub fn consume_window_key(input: &mut egui::InputState) -> Option<Action> {
    ALL.into_iter()
        .filter(|action| action.window_key())
        .find(|action| input.consume_shortcut(&action.shortcut()))
}
