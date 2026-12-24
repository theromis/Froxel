//! Which layout a browser's window gets: the phone's, or the desktop's. A
//! phone, a tablet, and a computer all open the same page, and a window
//! changes its size while it is open.

use egui::{vec2, Vec2};

/// The phone layout fits a window of this size better: only fingers point at
/// it, or the desktop's docks leave no room for the model. A window in the
/// phone layout needs a little more room to go back, so an edge dragged
/// along the limit does not switch it to and fro.
pub(super) fn phone_fits(phone: bool, window: Vec2, fine_pointer: bool) -> bool {
    let desktop = if phone {
        vec2(1024.0, 600.0)
    } else {
        vec2(1010.0, 560.0)
    };
    !fine_pointer || window.x < desktop.x || window.y < desktop.y
}

#[cfg(target_arch = "wasm32")]
mod page {
    use std::sync::atomic::{AtomicBool, Ordering};

    static PHONE: AtomicBool = AtomicBool::new(false);

    pub(crate) fn phone() -> bool {
        PHONE.load(Ordering::Relaxed)
    }

    /// Choose the layout for a window of this size.
    pub(crate) fn choose(window: egui::Vec2) {
        let fine = crate::web::fine_pointer();
        PHONE.store(super::phone_fits(phone(), window, fine), Ordering::Relaxed);
    }

    /// Choose it for the coming frame, but not under a stroke or while
    /// something is typed: a phone's keyboard takes half of the window.
    pub(crate) fn follow(ctx: &egui::Context, input: &egui::RawInput) {
        let busy = ctx.egui_wants_keyboard_input() || ctx.input(|i| i.pointer.any_down());
        if let Some(window) = input.screen_rect.filter(|_| !busy) {
            choose(window.size());
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) use page::{choose, follow, phone};

#[cfg(test)]
#[test]
fn a_window_gets_the_layout_that_fits_it() {
    let laptop = vec2(1440.0, 780.0);
    let edge = vec2(1015.0, 580.0);
    let half = vec2(720.0, 780.0);
    for phone in [false, true] {
        assert!(!phone_fits(phone, laptop, true));
        assert!(phone_fits(phone, laptop, false), "a tablet");
        assert!(phone_fits(phone, half, true));
        assert!(phone_fits(phone, vec2(1440.0, 500.0), true));
        assert_eq!(phone_fits(phone, edge, true), phone, "stays as it was");
    }
}
