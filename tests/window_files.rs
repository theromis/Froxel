//! The questions about files that the window asks itself in a browser
//! (`src/mobile/files.rs`), and its list of the files kept there.

use super::*;
use crate::menu::Action;
use egui::accesskit::{Node, Role};

/// An empty window with the questions over it.
struct Window {
    ctx: egui::Context,
    session: Session,
    mobile: MobileUi,
}

impl Window {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::apply_theme(&ctx);
        ctx.enable_accesskit();
        let mut session = Session::new();
        session.asks_in_window = true;
        Window {
            ctx,
            session,
            mobile: MobileUi::default(),
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Node> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let (session, mobile) = (&mut self.session, &mut self.mobile);
        let mut output = self
            .ctx
            .run_ui(input, |ui| mobile.show_prompt(ui.ctx(), session));
        output.textures_delta.clear();
        let update = output.platform_output.accesskit_update.unwrap();
        update.nodes.into_iter().map(|(_, node)| node).collect()
    }

    fn run(&mut self, action: Action) {
        let ctx = self.ctx.clone();
        action.run(&mut self.session, &ctx);
    }

    /// Click the button `label`, in the row of the button `beside` if there
    /// is one.
    fn click(&mut self, label: &str, beside: Option<&str>) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
        let nodes = self.frame(vec![]);
        let buttons = |label: &str| -> Vec<egui::Pos2> {
            nodes
                .iter()
                .filter(|node| node.role() == Role::Button && node.label() == Some(label))
                .filter(|node| !node.is_disabled())
                .filter_map(|node| node.bounds())
                .map(|at| egui::pos2((at.x0 + at.x1) as f32, (at.y0 + at.y1) as f32) / 2.0)
                .collect()
        };
        let row = beside.map(|name| buttons(name)[0].y);
        let at = buttons(label)
            .into_iter()
            .find(|at| row.is_none_or(|y| (at.y - y).abs() < 2.0))
            .unwrap_or_else(|| panic!("no button {label:?}"));
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
    }
}

#[test]
fn another_document_waits_for_the_answer_about_the_open_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mine.vox");
    let mut window = Window::new();
    window.session.write_vox(&path).unwrap();
    window.session.path = Some(path.clone());
    window.session.objects[0].cells = [((9, 9, 9), 3u8)].into_iter().collect();
    window.session.mark_unsaved();

    window.run(Action::New);
    window.click("Cancel", None);
    assert!(!window.mobile.asking());
    assert_eq!(window.session.path, Some(path.clone()));
    assert!(window.session.has_unsaved_changes());

    window.run(Action::New);
    window.click("Save", None);
    assert!(!window.mobile.asking());
    assert_eq!(window.session.path, None);
    assert!(!window.session.has_unsaved_changes());

    // Nothing to lose: it opens without a question, and holds the change.
    window
        .session
        .request_document(NextDocument::Open(path.clone()))
        .unwrap();
    window.frame(vec![]);
    assert!(!window.mobile.asking());
    assert_eq!(window.session.objects[0].cells.len(), 1);

    window.session.objects[0].cells.clear();
    window.session.mark_unsaved();
    window.run(Action::New);
    window.click("Don't Save", None);
    assert_eq!(window.session.path, None);
    window.session.open_vox(&path).unwrap();
    assert_eq!(window.session.objects[0].cells.len(), 1);
}

/// The file is dropped on the window while it asks for a name for another
/// document; Save there would store the new one under the old one's name.
#[test]
fn a_dropped_file_takes_away_the_question_about_the_one_before() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("robot.vox");
    let mut window = Window::new();
    window.session.write_vox(&path).unwrap();
    window.run(Action::SaveAs);
    window.frame(vec![]);
    assert!(window.mobile.asking());
    window.session.request_open(&path);
    window.frame(vec![]);
    assert!(!window.mobile.asking());
    assert_eq!(window.session.path, Some(path));
}

/// The native build has no folder of its own for saved files and shares one
/// in the temporary folder, so the name is this process's, and first in it.
#[test]
fn a_kept_file_is_saved_under_a_free_name_and_deleted_after_a_second_press() {
    let name = format!("!window-files-{}", std::process::id());
    let path = documents().join(format!("{name}.vox"));
    let _ = std::fs::remove_file(&path);
    let mut window = Window::new();
    window.run(Action::SaveAs);
    window.frame(vec![]);
    let Some(FilePrompt::Name(field, None, _)) = &mut window.mobile.prompt else {
        panic!("Save As asks for a name");
    };
    *field = name.clone();
    window.click("Save", None);
    assert!(!window.mobile.asking());
    assert_eq!(window.session.path, Some(path.clone()));
    let saved = std::fs::read(&path).unwrap();

    window.session.objects[0].cells.clear();
    window.session.mark_unsaved();
    window.mobile.prompt = Some(FilePrompt::Name(name.clone(), None, String::new()));
    window.click("Save", None);
    assert!(matches!(&window.mobile.prompt, Some(FilePrompt::Name(_, _, why)) if !why.is_empty()));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    window.click("Cancel", None);

    window.run(Action::Files);
    window.click("Delete", Some(&name));
    assert!(path.exists(), "it asks once more");
    window.click("Cancel", Some("Confirm delete"));
    assert!(path.exists());
    window.click("Delete", Some(&name));
    window.click("Confirm delete", None);
    assert!(!path.exists());
    // The open document is still there, as one that was never saved.
    assert!(window.mobile.asking(), "the list stays");
    assert_eq!(window.session.path, None);
    assert_eq!(window.session.name_hint, Some(name));
    assert!(window.session.has_unsaved_changes());
    window.click("Close", None);
    assert!(!window.mobile.asking());
}
