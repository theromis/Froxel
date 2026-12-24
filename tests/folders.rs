//! The folders a phone saves into (`src/mobile/folders.rs`).

use super::super::files::{self, FilePrompt};
use super::super::MobileUi;
use super::*;
use crate::state::Session;
use std::fs;

fn place(dir: PathBuf, label: &str) -> Place {
    fs::create_dir_all(&dir).unwrap();
    Place {
        dir,
        label: label.into(),
    }
}

fn two_places(root: &Path) -> Folders {
    let places = vec![
        place(root.join("Documents"), "Documents"),
        place(root.join("Download"), "Download"),
    ];
    let mut folders = Folders::default();
    folders.start_in(places, root.join("Documents"));
    folders
}

#[test]
fn browsing_stays_in_the_places_and_lists_only_folders() {
    let root = tempfile::tempdir().unwrap();
    let documents = root.path().join("Documents");
    for dir in ["Froxel/Trees", ".hidden", "books"] {
        fs::create_dir_all(documents.join(dir)).unwrap();
    }
    fs::write(documents.join("note.txt"), "x").unwrap();
    let mut folders = two_places(root.path());
    assert_eq!(
        folders.inside,
        [documents.join("books"), documents.join("Froxel")]
    );
    folders.go(Some(documents.join("Froxel/Trees")));
    assert_eq!(folders.label().unwrap(), "Documents/Froxel/Trees");
    for above in [Some(documents.join("Froxel")), Some(documents), None] {
        let up = folders.above().unwrap();
        assert_eq!(up, above);
        folders.go(up);
    }
    // The list of the places: nothing above it, and nothing to save into.
    assert_eq!(folders.above(), None);
    assert_eq!(folders.open(), None);
    assert_eq!(folders.inside.len(), 2);
    folders.go_to(&root.path().join("elsewhere/Tree.vox"));
    assert_eq!(folders.open(), None);

    // One place alone has no list above it.
    let mut one = Folders::default();
    one.start_in(folders.places[..1].to_vec(), folders.places[0].dir.clone());
    assert_eq!(one.above(), None);
}

#[test]
fn a_remembered_folder_is_found_only_inside_a_place() {
    let root = tempfile::tempdir().unwrap();
    let folders = two_places(root.path());
    let trees = root.path().join("Download/Trees");
    fs::create_dir(&trees).unwrap();
    assert_eq!(folders.find("Download/Trees"), Some(trees));
    for gone in ["Download/Gone", "Download/../Documents", "Other", ""] {
        assert_eq!(folders.find(gone), None, "{gone}");
    }
}

#[test]
fn a_new_folder_opens_and_a_bad_name_makes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let mut folders = two_places(root.path());
    for bad in ["", "..", "../out", "a/b", ".hidden"] {
        assert!(folders.create(bad).is_err(), "{bad}");
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    let made = root.path().join("Documents/Trees");
    folders.create(" Trees ").unwrap();
    assert_eq!(folders.open(), Some(made.as_path()));
    folders.go(folders.above().unwrap());
    assert_eq!(folders.inside, std::slice::from_ref(&made));
    folders.create("Trees").unwrap();
    assert_eq!(folders.open(), Some(made.as_path()));
}

/// The phone's Save As, pressed as a finger would: another place, a new
/// folder in it, and the file there. The first file stays as it was.
#[test]
fn save_as_writes_into_the_chosen_folder() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("Documents/Tree.vox");
    let mut session = Session::new();
    let mut mobile = MobileUi {
        folders: two_places(root.path()),
        ..MobileUi::default()
    };
    session.write_vox(&first).unwrap();
    let before = fs::read(&first).unwrap();
    session.objects[0].cells = [((1, 2, 3), 4u8)].into_iter().collect();
    session.mark_unsaved();

    files::ask_name(&mut session, &mut mobile, None);
    assert!(matches!(&mobile.prompt, Some(FilePrompt::Name(name, ..)) if name == "Tree 2"));
    let ctx = egui::Context::default();
    crate::apply_theme(&ctx);
    ctx.enable_accesskit();
    let press = |label: &str, session: &mut Session, mobile: &mut MobileUi| {
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(390.0, 844.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| files::show(ui.ctx(), session, mobile));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap().nodes
        };
        for _ in 0..3 {
            frame(vec![]);
        }
        let at = frame(vec![])
            .into_iter()
            .map(|(_, node)| node)
            .filter(|node| node.label() == Some(label) && !node.is_disabled())
            .find_map(|node| node.bounds())
            .unwrap_or_else(|| panic!("no {label:?}"));
        let pos = egui::pos2((at.x0 + at.x1) as f32, (at.y0 + at.y1) as f32) / 2.0;
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![button(true)]);
        frame(vec![button(false)]);
    };
    press("Up one folder", &mut session, &mut mobile);
    assert_eq!(mobile.folders.open(), None);
    press("Download/", &mut session, &mut mobile);
    press("New folder", &mut session, &mut mobile);
    assert!(mobile.folders.naming());
    mobile.folders.new = Some(("Trees".into(), String::new()));
    press("Create folder", &mut session, &mut mobile);
    press("Save", &mut session, &mut mobile);

    let saved = root.path().join("Download/Trees/Tree 2.vox");
    assert!(!mobile.asking());
    assert_eq!(session.path.as_deref(), Some(saved.as_path()));
    assert_eq!(fs::read(&first).unwrap(), before);
    session.open_vox(&saved).unwrap();
    assert_eq!(session.objects[0].cells.len(), 1);
}
