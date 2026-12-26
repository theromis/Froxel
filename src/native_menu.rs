//! Only application-level commands belong to AppKit. The editor owns the rest.
use crate::{menu::Action, state::Session};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

pub struct NativeMenu {
    _menu: Menu,
    _app: Submenu,
    _items: [PredefinedMenuItem; 4],
    quit: MenuItem,
    language: &'static str,
}

impl NativeMenu {
    pub fn install() -> Self {
        let menu = Menu::new();
        let app = Submenu::new("Froxel", true);
        let items = [
            PredefinedMenuItem::hide(Some(tr!("Hide Froxel"))),
            PredefinedMenuItem::hide_others(Some(tr!("Hide Others"))),
            PredefinedMenuItem::show_all(Some(tr!("Show All"))),
            PredefinedMenuItem::separator(),
        ];
        for item in &items {
            let _ = app.append(item);
        }
        // Predefined Quit bypasses the editor's unsaved-changes prompt.
        let quit = MenuItem::new(
            Action::Quit.shown_label(),
            true,
            Some("CMD+Q".parse().expect("valid quit shortcut")),
        );
        let _ = app.append(&quit);
        let _ = menu.append(&app);
        menu.init_for_nsapp();
        Self {
            _menu: menu,
            _app: app,
            _items: items,
            quit,
            language: crate::i18n::current().code,
        }
    }

    pub fn poll(&mut self, session: &mut Session, ctx: &egui::Context) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if &event.id == self.quit.id() {
                Action::Quit.run(session, ctx);
            }
        }
        if self.language != crate::i18n::current().code {
            *self = Self::install();
        }
    }
}
