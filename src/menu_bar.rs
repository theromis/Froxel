//! Menu strip at the top of the window, built from [`menu::MENUS`]. It is
//! hidden while the macOS application menu in `native_menu.rs` carries the
//! same commands. `Session::take_keys` handles the shortcuts it lists, so
//! the items only show them.

use crate::menu::{self, Action, Entry};
use crate::state::Session;

fn item(ui: &mut egui::Ui, session: &mut Session, action: Action) {
    let shortcut = ui.ctx().format_shortcut(&action.shortcut());
    let label = if action == Action::Quit {
        tr!("Quit")
    } else {
        action.shown_label()
    };
    if ui
        .add(egui::Button::new(label).shortcut_text(shortcut))
        .clicked()
    {
        action.run(session, &ui.ctx().clone());
    }
}

fn open_recent(ui: &mut egui::Ui, session: &mut Session) {
    ui.menu_button(tr!("Open Recent"), |ui| {
        let paths = session.recent_paths();
        if paths.is_empty() {
            ui.add_enabled(false, egui::Button::new(tr!("No Recent Files")));
        }
        for path in paths {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let response = ui.button(name).on_hover_text(path.display().to_string());
            if response.clicked() {
                session.request_open(&path);
            }
        }
    });
}

/// The Language menu: the system's language or one chosen by name.
fn language(ui: &mut egui::Ui) {
    ui.menu_button(crate::i18n::tr(menu::LANGUAGE), |ui| {
        for (code, name, chosen) in menu::language_items() {
            if ui.selectable_label(chosen, name).clicked() {
                crate::i18n::choose(code);
                ui.close();
            }
        }
    });
}

pub fn show(ui: &mut egui::Ui, session: &mut Session) {
    if menu::native() {
        return;
    }
    egui::Panel::top("menu_bar").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            for (index, menu) in menu::MENUS.iter().enumerate() {
                ui.menu_button(crate::i18n::tr(menu.title), |ui| {
                    for entry in menu.entries {
                        match entry {
                            Entry::Item(action) => item(ui, session, *action),
                            Entry::OpenRecent => open_recent(ui, session),
                            Entry::GrantFolder => {
                                if crate::sandbox::active()
                                    && ui
                                        .button(crate::i18n::tr(menu::GRANT_FOLDER))
                                        .on_hover_text(crate::i18n::tr(menu::GRANT_FOLDER_HINT))
                                        .clicked()
                                {
                                    session.grant_folder_dialog();
                                }
                            }
                            Entry::Separator => {
                                ui.separator();
                            }
                        }
                    }
                    // Without an application menu, Language and Quit close
                    // File.
                    if index == 0 {
                        ui.separator();
                        language(ui);
                        item(ui, session, Action::Quit);
                    }
                });
            }
        });
    });
}
