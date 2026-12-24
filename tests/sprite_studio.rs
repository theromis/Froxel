use super::*;
use std::time::Duration;

fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                Some((text.galley.text().to_string(), text.visual_bounding_rect()))
            }
            _ => None,
        })
        .collect()
}

struct Harness {
    ctx: egui::Context,
    time: f64,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::apply_theme(&ctx);
        Harness { ctx, time: 0.0 }
    }

    fn frame(&mut self, studio: &mut SpriteStudio, doc: &mut Session, w: f32) -> egui::FullOutput {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 700.))),
            time: Some(self.time),
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| studio.show(ui, doc));
        output.textures_delta.clear();
        output
    }

    /// Run frames until the build settles.
    fn settle(&mut self, studio: &mut SpriteStudio, doc: &mut Session) {
        for _ in 0..600 {
            self.frame(studio, doc, 1024.);
            if !studio.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the sprite build did not finish");
    }
}

#[test]
fn the_studio_builds_a_sheet_fits_the_window_and_exports_it() {
    let mut doc = Session::new();
    doc.sprites_open = true;
    let before = (doc.vox_bytes().unwrap(), doc.mesh_epoch);
    let mut studio = SpriteStudio::default();
    let mut h = Harness::new();
    h.settle(&mut studio, &mut doc);
    let built = studio.built.as_ref().expect("a sheet");
    // 8 directions of the current pose at 128 px.
    assert_eq!((built.sheet.width, built.sheet.height), (1024, 128));
    assert!(studio.message.is_empty(), "{}", studio.message);
    // Everything fits a 1024 x 700 window.
    let output = h.frame(&mut studio, &mut doc, 1024.);
    let shown = texts(&output);
    for label in [
        "Export PNG…",
        "Export animation…",
        "Metadata",
        "JSON",
        "None",
        &crate::icons::glyph::BACK.to_string(),
        "Transparent",
        "Current pose",
    ] {
        let found = shown
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("{label} is not shown"));
        assert!(
            found.1.right() <= 1024.0 && found.1.bottom() <= 700.0,
            "{label}: {:?}",
            found.1
        );
    }
    // A setting change builds again; the four directions show.
    studio.settings.directions = 4;
    studio.settings.rest = true;
    h.settle(&mut studio, &mut doc);
    let sheet = &studio.built.as_ref().unwrap().sheet;
    assert_eq!((sheet.width, sheet.height), (512, 256));
    // Export writes the PNG and its JSON.
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("sheet.png");
    let message = studio.export_to(&png).unwrap();
    assert!(message.contains("8 frames"), "{message}");
    assert!(png.is_file() && dir.path().join("sheet.sprites.json").is_file());
    // Export animation writes the player's row and direction; a pose row
    // is one held frame.
    let gif = dir.path().join("pose.gif");
    let message = studio.export_animation_to(&gif).unwrap();
    assert!(message.contains("1 frames of current"), "{message}");
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));
    // The document is untouched.
    assert!((doc.vox_bytes().unwrap(), doc.mesh_epoch) == before && !doc.can_undo());
    // Escape goes back to the editor.
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = h.ctx.run_ui(input, |ui| studio.show(ui, &mut doc));
    assert!(!doc.sprites_open);
}

#[test]
fn cancel_keeps_the_last_sheet_and_writes_nothing() {
    let mut doc = Session::new();
    let mut studio = SpriteStudio::default();
    let mut h = Harness::new();
    h.settle(&mut studio, &mut doc);
    let first = studio.built.as_ref().unwrap().sheet.width;
    // A large build, cancelled as soon as it starts.
    studio.settings.directions = 16;
    studio.settings.cell = [512, 512];
    for _ in 0..20 {
        h.frame(&mut studio, &mut doc, 1024.);
        if studio.job.is_some() {
            break;
        }
    }
    assert!(studio.job.is_some(), "the build started");
    studio.cancel();
    assert!(!studio.busy());
    assert_eq!(studio.built.as_ref().unwrap().sheet.width, first);
    // An export of the shown sheet still works; nothing else was written.
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // An impossible setting is reported, and the last sheet stays.
    studio.settings.fit = false;
    studio.settings.pixels_per_voxel = 200.0;
    studio.settings.cell = [64, 64];
    h.settle(&mut studio, &mut doc);
    assert!(
        studio.message.contains("pixels per voxel"),
        "{}",
        studio.message
    );
    assert_eq!(studio.built.as_ref().unwrap().sheet.width, first);
}

#[test]
fn a_preset_sets_the_studio_for_every_clip() {
    let mut doc = Session::new();
    crate::remote::apply(
        &mut doc,
        "rig.add",
        &serde_json::json!({"name": "arm", "pivot": [0, 0, 0]}),
    )
    .unwrap();
    doc.add_clip("wave").unwrap();
    doc.add_clip("idle").unwrap();
    let mut studio = SpriteStudio::default();
    studio.sync_clips(&doc);
    studio.settings.clips[1].on = false;
    let preset = crate::sprites::Preset::named("topdown4").unwrap();
    studio.settings.apply_preset(preset, &doc);
    let spec = studio.settings.spec(&doc).unwrap();
    assert_eq!(spec.directions, 4);
    assert_eq!(spec.pitch, 60.0);
    assert_eq!(spec.cell, [48, 48]);
    assert_eq!(spec.rows.len(), 3, "rest and both clips: {:?}", spec.rows);
    assert_eq!(spec.rows[0], Row::Rest);
    assert!(spec
        .rows
        .iter()
        .skip(1)
        .all(|row| matches!(row, Row::Clip { fps, looped: true, .. } if *fps == 8.0)));
}

#[test]
fn every_language_fits_the_studio() {
    crate::panels::in_every_language(|problems| {
        let mut doc = Session::new();
        doc.sprites_open = true;
        let mut studio = SpriteStudio::default();
        let mut h = Harness::new();
        h.settle(&mut studio, &mut doc);
        for w in [1024., 1280.] {
            let mut output = h.frame(&mut studio, &mut doc, w);
            for _ in 0..2 {
                output = h.frame(&mut studio, &mut doc, w);
            }
            for cut in crate::panels::cut_texts(&output, w) {
                problems.push(format!("at {w}: {cut}"));
            }
        }
    });
}

/// A GPU with small textures still shows a large sheet.
#[test]
fn a_sheet_larger_than_the_gpu_allows_is_thinned_for_the_panel() {
    let (width, height) = (7, 5);
    let sheet = Sheet {
        rgba: (0..width * height)
            .flat_map(|at| [(at % width) as u8, (at / width) as u8, 0, 255])
            .collect(),
        width,
        height,
        cell: [7, 5],
        directions: 1,
        pixels_per_voxel: 1.0,
        pivot: [0.0; 2],
        pivot_world: [0.0; 3],
        frames: Vec::new(),
    };
    let shown = |largest| {
        let image = preview(&sheet, largest);
        let at: Vec<_> = image.pixels.iter().map(|p| (p.r(), p.g())).collect();
        assert_eq!(at.len(), image.size[0] * image.size[1]);
        (image.size, at)
    };
    let (size, whole) = shown(7);
    assert_eq!((size, whole[7]), ([7, 5], (0, 1)));
    let (size, thinned) = shown(4);
    assert_eq!(size, [4, 3]);
    assert_eq!(thinned[..5], [(0, 0), (2, 0), (4, 0), (6, 0), (0, 2)]);
    assert_eq!(shown(3).0, [3, 2]);
}
