//! Menu strip at the top of the window, built from [`menu::MENUS`]. It is
//! hidden while the macOS application menu in `native_menu.rs` carries the
//! same commands. `Session::take_keys` handles the shortcuts it lists, so
//! the items only show them.

use crate::menu::{self, Action, Entry};
use crate::state::Session;

fn item(ui: &mut egui::Ui, session: &mut Session, action: Action) {
    let label = if action == Action::Quit {
        tr!("Quit")
    } else {
        action.shown_label()
    };
    let mut button = egui::Button::new(label);
    if let Some(shortcut) = action.shortcut() {
        button = button.shortcut_text(ui.ctx().format_shortcut(&shortcut));
    }
    if ui.add(button).clicked() {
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
            let response = ui.button(name).on_hover_text(crate::paths::shown(&path));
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
    if !menu::native() {
        strip(ui, session);
    }
}

pub(crate) fn strip(ui: &mut egui::Ui, session: &mut Session) {
    egui::Panel::top("menu_bar").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            for (index, menu) in menu::MENUS.iter().enumerate() {
                ui.menu_button(crate::i18n::tr(menu.title), |ui| {
                    // A separator waits for the next item: a menu may have none
                    // after it.
                    let mut separate = false;
                    for entry in menu.entries {
                        match entry {
                            Entry::Item(action) if !action.offered() => continue,
                            Entry::GrantFolder if !crate::sandbox::active() => continue,
                            Entry::Separator => {
                                separate = true;
                                continue;
                            }
                            _ => {}
                        }
                        if std::mem::take(&mut separate) {
                            ui.separator();
                        }
                        match entry {
                            Entry::Item(action) => item(ui, session, *action),
                            Entry::OpenRecent => open_recent(ui, session),
                            Entry::GrantFolder => {
                                if ui
                                    .button(crate::i18n::tr(menu::GRANT_FOLDER))
                                    .on_hover_text(crate::i18n::tr(menu::GRANT_FOLDER_HINT))
                                    .clicked()
                                {
                                    session.grant_folder_dialog();
                                }
                            }
                            Entry::Separator => {}
                        }
                    }
                    // Without an application menu, Language and Quit close
                    // File.
                    if index == 0 {
                        ui.separator();
                        language(ui);
                        if Action::Quit.offered() {
                            item(ui, session, Action::Quit);
                        }
                    }
                });
            }
        });
    });
}
