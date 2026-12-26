//! Document stats, render, light, and selection.

use egui::{RichText, Ui};

use super::*;

/// The browser version: no folders to read a scene from, no dynamic library
/// for a denoiser.
const WEB: bool = cfg!(target_arch = "wasm32");

pub(super) fn document(ui: &mut Ui, session: &Session) {
    section(ui, tr!("Document"));
    let label = session.document_label();
    // The name of a new document, which is English in MCP and the title bar's tests.
    let label = if session.path.is_none() && label == "Untitled" {
        tr!("Untitled").to_owned()
    } else {
        label
    };
    ui.label(RichText::new(label).small().color(DIM));
    section(ui, tr!("Statistics"));
    if session.voxel_count() == 0 {
        ui.label(RichText::new(tr!("empty")).color(DIM));
    } else if let Some((x, y, z)) = session.size_xyz() {
        stat(ui, tr!("Voxels"), &format_count(session.voxel_count()));
        stat(ui, tr!("Size"), &format!("{x} × {y} × {z}"));
    }
}

pub(super) fn stat(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add_sized(
            [56.0, 16.0],
            egui::Label::new(RichText::new(label).color(DIM)),
        );
        ui.monospace(value);
    });
}

pub(super) fn format_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// The profile row (built-ins, Load…, Save…) and the budget under it.
fn export_profile(ui: &mut Ui, session: &mut Session) {
    use crate::export::profile::{Profile, BUILTIN};
    ui.horizontal_wrapped(|ui| {
        let prop = crate::ops::prop_ui("export_mesh", "profile");
        ui.add_sized(
            [64.0, 16.0],
            egui::Label::new(RichText::new(prop.shown_label()).small().color(DIM)),
        )
        .on_hover_text(prop.tooltip());
        let shown = session
            .export_profile
            .clone()
            .unwrap_or_else(|| tr!("Custom").to_string());
        let mut picked = None;
        egui::ComboBox::from_id_salt("export-profile")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (name, about) in BUILTIN {
                    if ui
                        .selectable_label(session.export_profile.as_deref() == Some(name), name)
                        .on_hover_text(crate::i18n::tr(about))
                        .clicked()
                    {
                        picked = Profile::builtin(name);
                    }
                }
            });
        if let Some(profile) = picked {
            if let Err(e) = session.apply_export_profile(&profile) {
                session.status = e;
            }
        }
        if ui
            .button(tr!("Load…"))
            .on_hover_text(tr!("Set the export options and budget from a profile .json file"))
            .clicked()
        {
            session.load_export_profile_dialog();
        }
        if ui
            .button(tr!("Save…"))
            .on_hover_text(tr!(
                "Save these export options and budget as a profile .json file, for export_mesh profile"
            ))
            .clicked()
        {
            session.save_export_profile_dialog();
        }
    });
    ui.horizontal_wrapped(|ui| {
        let mut on = session.export_budget.is_some();
        let prop = crate::ops::prop_ui("export_mesh", "budget");
        if ui
            .checkbox(&mut on, prop.shown_label())
            .on_hover_text(prop.tooltip())
            .changed()
        {
            session.toggle_export_budget();
        }
        let Some(budget) = session.export_budget_mut() else {
            return;
        };
        let limit = |ui: &mut Ui, value: &mut Option<u64>, label: &str, tip: &str| {
            let mut n = value.unwrap_or(0);
            ui.label(RichText::new(label).small().color(DIM))
                .on_hover_text(tip);
            if ui
                .add(egui::DragValue::new(&mut n).range(0..=u64::MAX).speed(50))
                .on_hover_text(tip)
                .changed()
            {
                *value = (n > 0).then_some(n);
            }
        };
        limit(
            ui,
            &mut budget.triangles,
            tr!("Triangles"),
            tr!("The most triangles the glb may have; 0 is no limit"),
        );
        limit(
            ui,
            &mut budget.bytes,
            tr!("Bytes"),
            tr!("The largest the glb file may be; 0 is no limit"),
        );
        limit(
            ui,
            &mut budget.texture,
            tr!("Texture"),
            tr!("The largest texture side in pixels; 0 is no limit"),
        );
        ui.checkbox(&mut budget.strict, tr!("Strict"))
            .on_hover_text(tr!(
                "Refuse an export over budget and keep the previous file"
            ));
    });
}

/// Options for File > Export Mesh, the same ones `export_mesh` takes.
pub(super) fn export(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Export"));
    export_profile(ui, session);
    let options = [
        (
            "export.merge",
            "merge",
            session.export.merge,
            ExportFlag::Merge,
        ),
        (
            "export.vertex-colors",
            "vertexColors",
            session.export.vertex_colors,
            ExportFlag::VertexColors,
        ),
        (
            "export.hidden",
            "exportHidden",
            session.export.export_hidden,
            ExportFlag::Hidden,
        ),
        (
            "export.split",
            "splitObjects",
            session.export.split_objects,
            ExportFlag::Split,
        ),
        (
            "export.pivots",
            "objectPivots",
            session.export.object_pivots,
            ExportFlag::Pivots,
        ),
        (
            "export.atlas",
            "colorAtlas",
            session.export.color_atlas,
            ExportFlag::Atlas,
        ),
    ];
    for (id, key, on, flag) in options {
        prop_action_checkbox(
            ui,
            session,
            id,
            "export_mesh",
            key,
            on,
            UiAction::Export(flag),
        );
    }
    op_slider(ui, session, SliderTarget::ExportBevel);
    ui.horizontal_wrapped(|ui| {
        let prop = crate::ops::prop_ui("export_mesh", "bevelMode");
        ui.add_sized(
            [64.0, 16.0],
            egui::Label::new(RichText::new(prop.shown_label()).small().color(DIM)),
        )
        .on_hover_text(prop.tooltip());
        let before = session.bevel_mode;
        for (mode, label, tip) in [
            (
                crate::bevel::BevelMode::Cubes,
                tr!("Cubes"),
                tr!("Every cube rounded, grooves between them"),
            ),
            (
                crate::bevel::BevelMode::Edges,
                tr!("Edges"),
                tr!("Only the shape's outer edges rounded"),
            ),
        ] {
            ui.selectable_value(&mut session.bevel_mode, mode, label)
                .on_hover_text(tip);
        }
        if session.bevel_mode != before {
            if let Some(bevel) = session.export.bevel.as_mut() {
                bevel.mode = session.bevel_mode;
            }
            session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
        }
    });
    op_slider(ui, session, SliderTarget::ExportAo);
    ui.add_enabled_ui(session.export.ao_strength > 0.0, |ui| {
        op_slider(ui, session, SliderTarget::ExportAoRadius);
        ui.horizontal_wrapped(|ui| {
            let prop = crate::ops::prop_ui("export_mesh", "aoTarget");
            ui.add_sized(
                [64.0, 16.0],
                egui::Label::new(RichText::new(prop.shown_label()).small().color(DIM)),
            )
            .on_hover_text(prop.tooltip());
            let target = &mut session.export.ao_target;
            egui::ComboBox::from_id_salt("ao-target")
                .selected_text(crate::i18n::tr(target.name()))
                .show_ui(ui, |ui| {
                    for choice in [
                        crate::export::AoTarget::Auto,
                        crate::export::AoTarget::Vertex,
                        crate::export::AoTarget::Texture,
                        crate::export::AoTarget::Both,
                    ] {
                        ui.selectable_value(target, choice, crate::i18n::tr(choice.name()));
                    }
                });
        });
    });
    ui.horizontal_wrapped(|ui| {
        let prop = crate::ops::prop_ui("export_mesh", "lod");
        ui.add_sized(
            [64.0, 16.0],
            egui::Label::new(RichText::new(prop.shown_label()).small().color(DIM)),
        )
        .on_hover_text(prop.tooltip());
        for (factor, label) in [(1, tr!("Full")), (2, "1/2"), (4, "1/4"), (8, "1/8")] {
            ui.selectable_value(&mut session.export_lod, factor, label)
                .on_hover_text(prop.tooltip());
        }
    });
    if session.export_lod > 1 {
        ui.horizontal_wrapped(|ui| {
            let prop = crate::ops::prop_ui("export_mesh", "lodFill");
            ui.add_sized(
                [64.0, 16.0],
                egui::Label::new(RichText::new(prop.shown_label()).small().color(DIM)),
            )
            .on_hover_text(prop.tooltip());
            ui.add(
                egui::DragValue::new(&mut session.export_lod_fill)
                    .range(0.0..=1.0)
                    .speed(0.005)
                    .max_decimals(3),
            )
            .on_hover_text(prop.tooltip());
        });
    }
    bake_light(ui, session);
    // Wraps so the four buttons never widen the Inspector past its panel.
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr!("Export mesh…")).clicked() {
            session.export_mesh_dialog();
        }
        if ui
            .button(tr!("Export models…"))
            .on_hover_text(tr!("Export .vox files on disk to .glb with these options"))
            .clicked()
        {
            session.export_models_dialog();
        }
        // The scene names files beside it, and a browser opens only what is
        // picked.
        if !WEB
            && ui
                .button(tr!("Bake scene…"))
                .on_hover_text(tr!("Bake a placement of many .vox files together from a scene JSON file (translation, yaw, scale, lean, and sway per instance), each shaded by its neighbours and by ground, into one .glb with one atlas. Bake light's values replace the file's when it is on (MCP bake_scene)"))
                .clicked()
        {
            session.bake_scene_dialog();
        }
        if ui
            .button(tr!("Export variants…"))
            .on_hover_text(tr!("Bake the script once per parameter set in a variants JSON file and write a .vox and a .glb with these options per set, then update the folder's manifest: these sets replace their entries by name and the others are kept (MCP export_variants)"))
            .clicked()
        {
            session.export_variants_dialog();
        }
    });
    ui.horizontal_wrapped(|ui| {
        let prop = crate::ops::prop_ui("export_tileset", "origin");
        ui.add_sized(
            [64.0, 16.0],
            egui::Label::new(RichText::new(prop.shown_label()).small().color(DIM)),
        )
        .on_hover_text(prop.tooltip());
        for (origin, label) in [
            ("bottom_center", tr!("Bottom centre")),
            ("center", tr!("Centre")),
            ("corner", tr!("Corner")),
        ] {
            ui.selectable_value(&mut session.tileset_origin, origin, label)
                .on_hover_text(prop.tooltip());
        }
        let collision = crate::ops::prop_ui("export_tileset", "collision");
        ui.checkbox(&mut session.tileset_collision, collision.shown_label())
            .on_hover_text(collision.tooltip());
        if ui
            .button(tr!("Export tileset…"))
            .on_hover_text(tr!("Every shown object as a tile of a grid: one glb with a node per tile, its origin at the tile's origin, and a .tileset.json; the Godot add-on's mesh_library.gd makes a GridMap MeshLibrary of it (MCP export_tileset)"))
            .clicked()
        {
            session.export_tileset_dialog();
        }
    });
    // A download is a folder of its own, with nothing to merge into.
    if !WEB {
        ui.checkbox(&mut session.variants_replace, tr!("Replace manifest"))
            .on_hover_text(tr!("Export variants… writes a fresh manifest with only the exported sets instead of merging into the one in the folder (MCP export_variants replace)"));
    }
}

/// Denoise, the denoiser, its quality, and the one that runs. A browser has
/// the edge filter alone.
fn denoiser(ui: &mut Ui, session: &mut Session) {
    if WEB {
        ui.checkbox(&mut session.denoise, tr!("Denoise"));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut session.denoise, tr!("Denoise"))
            .on_hover_text(crate::denoise::hover());
        row(ui, |ui| {
            ui.add_enabled_ui(session.denoise, |ui| {
                egui::ComboBox::from_id_salt("render-denoiser")
                    .selected_text(session.denoiser.label())
                    .show_ui(ui, |ui| {
                        for choice in crate::denoise::Denoiser::ALL {
                            ui.selectable_value(&mut session.denoiser, choice, choice.label());
                        }
                    })
                    .response
                    .on_hover_text(tr!("Auto: Open Image Denoise when its library loads, else the edge filter (MCP render denoiser)"));
            });
        });
    });
    ui.add_enabled_ui(crate::denoise::uses_oidn(session), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Quality"));
            egui::ComboBox::from_id_salt("render-denoise-quality")
                .selected_text(session.denoise_quality.label())
                .show_ui(ui, |ui| {
                    for choice in crate::denoise::Quality::ALL {
                        ui.selectable_value(&mut session.denoise_quality, choice, choice.label());
                    }
                })
                .response
                .on_hover_text(tr!("Open Image Denoise's quality: Fast takes about half the time of High with a little less detail, for a slow CPU such as a phone's (MCP render denoiseQuality)"));
        });
    });
    let running = match crate::denoise::runs_oidn(session.denoise, session.denoiser) {
        None => tr!("off").to_string(),
        // `name` is the library and its version, or "edge filter" without it.
        Some(true) => crate::i18n::tr(&crate::denoise::name()).to_string(),
        Some(false) if session.denoiser == crate::denoise::Denoiser::Oidn => {
            tr!("edge filter: Open Image Denoise was not found").to_string()
        }
        Some(false) => tr!("edge filter").to_string(),
    };
    ui.label(egui::RichText::new(running).small().color(DIM))
        .on_hover_text(crate::denoise::hover());
}

/// MCP `set_face_uv`: the document's per-face UVs, on or off, with their
/// seed and steps, applied live (a drag is one undo step).
pub(super) fn face_uv(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Face UVs"));
    let current = session.face_uv;
    let mut on = current.is_some();
    let mut next = current.unwrap_or_default();
    let mut started = false;
    ui.checkbox(&mut on, tr!("Face UVs"))
        .on_hover_text(tr!("MCP set_face_uv: a TEXCOORD_0 step per face (x = k / steps, y = 1 - x), saved in the document, for a game shader to read. Written by vertex-colour exports."));
    if on {
        egui::Grid::new("face-uv-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "set_face_uv", "seed");
                started |= prop_drag(ui, "set_face_uv", "seed", &mut next.seed).drag_started();
                ui.end_row();
                prop_label(ui, "set_face_uv", "steps");
                started |= prop_slider(ui, "set_face_uv", "steps", &mut next.steps).drag_started();
                ui.end_row();
            });
        if !session.export.vertex_colors {
            ui.label(
                RichText::new(tr!("Written with Vertex colors only"))
                    .small()
                    .color(DIM),
            );
        }
    }
    let wanted = on.then_some(next);
    if wanted != current {
        if started {
            session.begin_gesture();
        }
        let args = match wanted {
            Some(face_uv) => serde_json::json!({"seed": face_uv.seed, "steps": face_uv.steps}),
            None => serde_json::json!({"off": true}),
        };
        if let Err(err) = crate::remote::apply(session, "face_uv.set", &args) {
            session.status = err;
        }
    }
}

/// The export option `bake`: the same fields as MCP, less the ray counts of
/// a sharper shadow, which follow the softness here.
fn bake_light(ui: &mut Ui, session: &mut Session) {
    let on = session.export.bake.is_some();
    prop_action_checkbox(
        ui,
        session,
        "export.bake",
        "export_mesh",
        "bake",
        on,
        UiAction::Export(ExportFlag::Bake),
    );
    if session.export.bake.is_none() {
        return;
    }
    for target in [
        SliderTarget::BakeOcclusion,
        SliderTarget::BakeDistance,
        SliderTarget::BakeRays,
        SliderTarget::BakeSunEnergy,
        SliderTarget::BakeAmbientEnergy,
        SliderTarget::BakeSunSoftness,
    ] {
        op_slider(ui, session, target);
    }
    let sun = session.sun_dir().to_array();
    if let Some(bake) = &mut session.export.bake {
        ui.horizontal_wrapped(|ui| {
            ui.color_edit_button_rgb(&mut bake.sun_color)
                .on_hover_text(crate::ops::field_ui("export_mesh", "bake.sunColor").tooltip());
            ui.color_edit_button_rgb(&mut bake.ambient_color)
                .on_hover_text(crate::ops::field_ui("export_mesh", "bake.ambientColor").tooltip());
            let from_light = crate::ops::field_ui("export_mesh", "bake.sunDirection");
            if ui
                .button(from_light.shown_label())
                .on_hover_text(from_light.tooltip())
                .clicked()
            {
                bake.sun_direction = sun;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let preset = crate::ops::field_ui("export_mesh", "bake.preset");
            ui.add_sized(
                [64.0, 16.0],
                egui::Label::new(RichText::new(preset.shown_label()).small().color(DIM)),
            )
            .on_hover_text(preset.tooltip());
            egui::ComboBox::from_id_salt("bake-preset")
                .selected_text(tr!("Apply…"))
                .show_ui(ui, |ui| {
                    let names = crate::lighting::Presets::load(None)
                        .map(|presets| presets.names())
                        .unwrap_or_default();
                    for name in names
                        .iter()
                        .filter(|name| *name != crate::lighting::VIEWPORT)
                    {
                        if ui.selectable_label(false, name).clicked() {
                            let given = serde_json::json!({"preset": name});
                            if let Ok(Some(found)) = crate::export::bake::Bake::parse(Some(&given))
                            {
                                bake.sun_direction = found.sun_direction;
                                bake.sun_color = found.sun_color;
                                bake.sun_energy = found.sun_energy;
                                bake.ambient_color = found.ambient_color;
                                bake.ambient_energy = found.ambient_energy;
                            }
                        }
                    }
                });
        });
    }
}

pub(super) fn render(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Render"));
    prop_check(ui, "render", "stochasticGi", &mut session.stochastic_gi);
    ui.horizontal_wrapped(|ui| {
        ui.add_sized(
            [64.0, 16.0],
            egui::Label::new(
                RichText::new(crate::ops::prop_ui("render", "glassMode").shown_label())
                    .small()
                    .color(DIM),
            ),
        )
        .on_hover_text(crate::ops::prop_ui("render", "glassMode").tooltip());
        egui::ComboBox::from_id_salt("glass")
            .selected_text(match session.glass_mode {
                GlassMode::Probabilistic => tr!("Probabilistic"),
                GlassMode::Absorption => tr!("Absorption"),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut session.glass_mode,
                    GlassMode::Probabilistic,
                    tr!("Probabilistic"),
                );
                ui.selectable_value(
                    &mut session.glass_mode,
                    GlassMode::Absorption,
                    tr!("Absorption"),
                );
            });
    });
    op_slider(ui, session, SliderTarget::MaxSamples);
    prop_check(ui, "render", "adaptive", &mut session.adaptive_sampling);
    ui.add_enabled_ui(session.adaptive_sampling, |ui| {
        op_slider(ui, session, SliderTarget::AdaptiveThreshold);
        op_slider(ui, session, SliderTarget::AdaptiveMinSamples);
    });
    ui.horizontal_wrapped(|ui| {
        prop_label(ui, "render", "seed");
        prop_drag(ui, "render", "seed", &mut session.render_seed);
    });
    ui.horizontal_wrapped(|ui| {
        prop_check(ui, "set_view", "oneFrame", &mut session.render_one_frame);
        if ui
            .add_enabled(
                session.render_one_frame,
                egui::Button::new(tr!("Render frame")),
            )
            .on_hover_text(tr!(
                "Trace a new frame of the view as it is now, without waiting for it to hold still"
            ))
            .clicked()
        {
            session.request_render_frame();
        }
    });
}

pub(super) fn camera(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Camera"));
    ui.horizontal_wrapped(|ui| {
        prop_check(ui, "render", "orthographic", &mut session.orthographic);
        if ui
            .button(tr!("Game view"))
            .on_hover_text(tr!("The gameplay camera: orthographic, yaw -135, pitch 32, unless Camera presets… or the user's camera_presets.json redefines game; turned by Placement turn (MCP set_view and preview preset game)"))
            .clicked()
        {
            session.game_view();
        }
        if ui
            .button(tr!("Camera presets…"))
            .on_hover_text(tr!("A project's camera presets JSON file: its game is the camera Game view and Compare's Game use, over the user's camera_presets.json and the built-in one (MCP preview, compare_silhouette, and set_view presets)"))
            .clicked()
        {
            session.pick_camera_presets_file();
        }
        if let Some(name) = session
            .camera_presets_file
            .as_deref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
        {
            ui.label(RichText::new(name).small().color(DIM));
            if ui.small_button("✕").on_hover_text(tr!("No presets file")).clicked() {
                session.camera_presets_file = None;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Placement turn")).on_hover_text(tr!("Degrees about up the asset is turned where it is placed in a level, as a Godot rotation_degrees.y. Game view, Compare's Game, and a game light's sun use it, so the asset looks as it does in the level (MCP placementYaw)"));
        ui.add(
            egui::DragValue::new(&mut session.placement_yaw)
                .speed(1.0)
                .suffix("°"),
        );
    });
    prop_check(ui, "render", "aces", &mut session.aces);
    denoiser(ui, session);
    op_slider(ui, session, SliderTarget::Aperture);
    ui.add_enabled_ui(session.aperture > 0.0, |ui| {
        op_slider(ui, session, SliderTarget::FocusDistance);
    });
    if ui.button(tr!("Save render…")).clicked() {
        session.save_render();
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr!("Save preview…"))
            .on_hover_text(tr!(
                "The fast lit raster of the viewport, from this camera angle"
            ))
            .clicked()
        {
            session.save_still("render.preview");
        }
        if ui
            .button(tr!("Save model view…"))
            .on_hover_text(tr!(
                "Flat palette colours, no light, from this camera angle"
            ))
            .clicked()
        {
            session.save_still("render.flat");
        }
    });
    ui.checkbox(&mut session.preview_overlay, tr!("Markers on preview"))
        .on_hover_text(tr!("Draw collision boxes, points, and connectors with their names over Save preview and the contact sheets; what the model hides is faded and dashed (MCP preview overlay)"));
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Preview light"));
        egui::ComboBox::from_id_salt("preview_lighting")
            .selected_text(session.preview_lighting.clone())
            .show_ui(ui, |ui| match session.preview_lighting_names() {
                Ok(names) => {
                    for name in names {
                        ui.selectable_value(&mut session.preview_lighting, name.clone(), name);
                    }
                }
                Err(err) => {
                    ui.label(RichText::new(err).small().color(DIM));
                }
            })
            .response
            .on_hover_text(tr!("Light Save preview and the contact sheets as a game does: a sun, a flat ambient, exposure, a background, and a LUT grade, with no shadows. old_pond is a warm outdoor preset; viewport is the editor's light (MCP preview lighting)"));
        if ui
            .button(tr!("Light presets…"))
            .on_hover_text(tr!("A project's lighting presets JSON file, offered in Preview light beside the user's lighting_presets.json and the built-in ones (MCP preview lightingPresets)"))
            .clicked()
        {
            session.pick_preview_lighting_file();
        }
        if let Some(name) = session
            .preview_lighting_file
            .as_deref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
        {
            ui.label(RichText::new(name).small().color(DIM));
            if ui.small_button("✕").on_hover_text(tr!("No presets file")).clicked() {
                session.preview_lighting_file = None;
            }
        }
    });
    ui.checkbox(&mut session.preview_counts_label, tr!("Counts on preview"))
        .on_hover_text(tr!("Write two triangle counts in the corner of Save preview and each contact sheet tile: the unmerged mesh the preview draws, and what File > Export writes with the Export panel's options (merge, colour atlas). The status line gives both too (MCP preview countsLabel and export)"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr!("Sheet of files…"))
            .on_hover_text(tr!("A contact sheet of picked .vox files from this camera angle, each labelled with its name (MCP preview inputs)"))
            .clicked()
        {
            session.save_sheet(false);
        }
        if ui
            .button(tr!("Sheet of variants…"))
            .on_hover_text(tr!("A contact sheet of the script baked once per parameter set in a variants JSON file, labelled with each set's name and parameters (MCP preview variants)"))
            .clicked()
        {
            session.save_sheet(true);
        }
    });
    ui.horizontal_wrapped(|ui| {
        let name = session
            .sheet_reference
            .as_deref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        if ui
            .button(tr!("Reference…"))
            .on_hover_text(tr!("A concept PNG placed as the first tile of the next contact sheet (MCP preview reference)"))
            .clicked()
        {
            session.pick_sheet_reference();
        }
        match name {
            Some(name) => {
                ui.label(RichText::new(name).small().color(DIM));
                if ui.small_button("✕").on_hover_text(tr!("No reference")).clicked() {
                    session.sheet_reference = None;
                }
            }
            None => {
                ui.label(RichText::new(tr!("no reference")).small().color(DIM));
            }
        }
    });
    let show_bones = session.show_bones;
    action_checkbox(
        ui,
        session,
        "render.bones",
        tr!("Bones on saved render"),
        show_bones,
        UiAction::ShowBones,
    );
}

pub(super) fn material(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Material"));
    ui.label(
        RichText::new(trf!("Index {0}", session.active_slot))
            .small()
            .color(DIM),
    );
    let mut ty = session.materials[session.active_slot as usize].ty;
    let before = ty;
    // The types are set_palette's `material` items.
    let prop = crate::ops::prop_ui("set_palette", "material");
    egui::ComboBox::from_id_salt("material")
        .selected_text(ty.name())
        .show_ui(ui, |ui| {
            for kind in prop
                .items
                .iter()
                .filter_map(|item| MaterialType::from_key(item))
            {
                ui.selectable_value(&mut ty, kind, kind.name());
            }
        })
        .response
        .on_hover_text(prop.tooltip());
    if ty != before {
        session.begin_edit();
        session.material_mut().set_type(ty);
        session.end_edit();
    }
    let mut motion = session.materials[session.active_slot as usize].motion;
    let motion_before = motion;
    egui::ComboBox::from_id_salt("motion")
        .selected_text(motion.label())
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut motion, Motion::None, Motion::None.label());
            ui.selectable_value(&mut motion, Motion::Sway, Motion::Sway.label());
            ui.selectable_value(&mut motion, Motion::Bob, Motion::Bob.label());
        });
    if motion != motion_before {
        session.begin_edit();
        session.material_mut().motion = motion;
        session.end_edit();
        session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    }
    material_slider(ui, session, SliderTarget::MotionAmount);
    match ty {
        MaterialType::Diffuse => {}
        MaterialType::Metal => {
            material_slider(ui, session, SliderTarget::MaterialRoughness);
            material_slider(ui, session, SliderTarget::MaterialMetallic);
        }
        MaterialType::Glass => {
            material_slider(ui, session, SliderTarget::MaterialRoughness);
            material_slider(ui, session, SliderTarget::MaterialTransparency);
            material_slider(ui, session, SliderTarget::MaterialIor);
        }
        MaterialType::Emissive => {
            material_slider(ui, session, SliderTarget::MaterialEmission);
            material_slider(ui, session, SliderTarget::MaterialPower);
        }
    }
}

/// The phone's Sun sheet (`mobile.rs`).
pub(crate) fn phone_light(ui: &mut Ui, session: &mut Session) {
    op_slider_as(ui, session, tr!("Sun"), SliderTarget::SunIntensity);
    op_slider(ui, session, SliderTarget::SunAzimuth);
    op_slider(ui, session, SliderTarget::SunElevation);
    op_slider_as(ui, session, tr!("Sky"), SliderTarget::SkyIntensity);
}

pub(super) fn light(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Path tracer"));
    op_slider(ui, session, SliderTarget::MaxBounces);
    ui.add_enabled_ui(session.stochastic_gi, |ui| {
        prop_check(ui, "render", "nee", &mut session.power_weighted_nee);
        op_slider(ui, session, SliderTarget::NeeRis);
    });
    op_slider(ui, session, SliderTarget::DirectClamp);
    op_slider(ui, session, SliderTarget::IndirectClamp);
    op_slider(ui, session, SliderTarget::EmaFloor);
}

pub(super) fn bloom(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Bloom"));
    prop_check(ui, "render", "bloom", &mut session.bloom);
    ui.add_enabled_ui(session.bloom, |ui| {
        op_slider(ui, session, SliderTarget::BloomThreshold);
        op_slider(ui, session, SliderTarget::BloomIntensity);
        op_slider(ui, session, SliderTarget::BloomRadius);
    });
}

pub(super) fn sky(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Sky"));
    prop_check(ui, "render", "atmospheric", &mut session.atmospheric_sky);
    op_slider(ui, session, SliderTarget::SkyIntensity);
    ui.add_enabled_ui(!session.atmospheric_sky, |ui| {
        op_slider(ui, session, SliderTarget::HorizonSoftness);
    });
    background(ui, session);
}

pub(super) fn sun(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Sun"));
    op_slider(ui, session, SliderTarget::SunElevation);
    op_slider(ui, session, SliderTarget::SunAzimuth);
    op_slider(ui, session, SliderTarget::SunDisc);
    op_slider(ui, session, SliderTarget::SunIntensity);
    ui.horizontal_wrapped(|ui| {
        let color = crate::ops::prop_ui("render", "sunColor");
        ui.add_sized(
            [96.0, 16.0],
            egui::Label::new(RichText::new(color.shown_label()).small().color(DIM)),
        )
        .on_hover_text(color.tooltip());
        let mut rgb = [
            (session.sun_color[0] * 255.0) as u8,
            (session.sun_color[1] * 255.0) as u8,
            (session.sun_color[2] * 255.0) as u8,
        ];
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            session.sun_color = [
                rgb[0] as f32 / 255.0,
                rgb[1] as f32 / 255.0,
                rgb[2] as f32 / 255.0,
            ];
        }
    });
}

/// The render's background: on, camera rays that hit no cell show a flat
/// colour or a top-to-bottom gradient instead of the sky (MCP `render`
/// `background`). The two colours stay picked while it is off.
fn background(ui: &mut Ui, session: &mut Session) {
    let mut on = session.render_background.is_some();
    if prop_check(ui, "render", "background", &mut on).changed() {
        session.render_background = on.then_some(session.render_background_pick);
    }
    ui.add_enabled_ui(on, |ui| {
        ui.horizontal_wrapped(|ui| {
            let mut pick = session.render_background_pick;
            let top = ui
                .color_edit_button_srgb(&mut pick.top)
                .on_hover_text(tr!("Background at the top of the frame"));
            let bottom = ui
                .color_edit_button_srgb(&mut pick.bottom)
                .on_hover_text(tr!(
                    "Background at the bottom; the same as the top for a flat colour"
                ));
            let flat = ui
                .small_button(tr!("Flat"))
                .on_hover_text(tr!("Use the top colour for the whole background"));
            if flat.clicked() {
                pick.bottom = pick.top;
            }
            if top.changed() || bottom.changed() || flat.clicked() {
                session.render_background_pick = pick;
                if on {
                    session.render_background = Some(pick);
                }
            }
        });
    });
}

pub(super) fn selection(ui: &mut Ui, session: &mut Session) {
    let enabled = session.voxel_count() > 0;
    let object = session.editor_mode == EditorMode::Object;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Rotate 90°"));
        axis_buttons(ui, "CCW", |axis| {
            if object {
                session.rotate_object(axis, false);
            } else {
                session.rotate_selection(axis, false);
            }
        });
        ui.label(
            RichText::new(tr!("CCW (right-hand rule)"))
                .small()
                .color(DIM),
        );
        axis_buttons(ui, "CW", |axis| {
            if object {
                session.rotate_object(axis, true);
            } else {
                session.rotate_selection(axis, true);
            }
        });
        ui.label(RichText::new(tr!("CW")).small().color(DIM));
        ui.separator();
        section(ui, tr!("Flip"));
        axis_buttons(ui, "Flip", |axis| {
            if object {
                session.flip_object(axis);
            } else {
                session.flip_selection(axis);
            }
        });
        let scope = if object || session.picked.is_empty() {
            tr!("Whole object")
        } else {
            tr!("Selection")
        };
        ui.label(
            RichText::new(trf!("{0} · {1} selected", scope, session.picked.len()))
                .small()
                .color(DIM),
        );
        let hint = if object {
            tr!("Drag empty space to select. X Y Z rotate the selection. Shift flips.")
        } else {
            tr!("⌘-drag moves it. Paste lands on the hovered face.")
        };
        ui.label(RichText::new(hint).small().color(DIM));
    });
}

/// MCP `smooth`: the majority filter over the selection's box, or the
/// whole active object.
pub(super) fn smooth(ui: &mut Ui, session: &mut Session) {
    let enabled = session.voxel_count() > 0 && session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Smooth"));
        op_slider(ui, session, SliderTarget::SmoothIterations);
        op_slider(ui, session, SliderTarget::SmoothFillAt);
        op_slider(ui, session, SliderTarget::SmoothRemoveAt);
        let scope = if session.picked.is_empty() {
            tr!("Smooth object")
        } else {
            tr!("Smooth selection")
        };
        if ui.button(scope).clicked() {
            session.smooth_picked();
        }
        ui.label(
            RichText::new(tr!(
                "Fills pits and removes spikes, keeping colours. It also removes anything one cell thick."
            ))
            .small()
            .color(DIM),
        );
    });
}

/// MCP `break_end`: a jagged break across a plane, with splinters.
pub(super) fn break_end(ui: &mut Ui, session: &mut Session) {
    let enabled = session.voxel_count() > 0 && session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Break"));
        let panel = &mut session.break_panel;
        egui::Grid::new("break-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "break_end", "point");
                ui.horizontal_wrapped(|ui| {
                    for value in &mut panel.point {
                        ui.add(egui::DragValue::new(value).speed(0.25).max_decimals(1));
                    }
                });
                ui.end_row();
                prop_label(ui, "break_end", "normal");
                ui.horizontal_wrapped(|ui| {
                    for value in &mut panel.normal {
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(0.02)
                                .range(-1.0..=1.0)
                                .max_decimals(2),
                        );
                    }
                });
                ui.end_row();
                ui.label("");
                ui.horizontal_wrapped(|ui| {
                    for (name, normal) in [
                        ("+X", [1.0, 0.0, 0.0]),
                        ("−X", [-1.0, 0.0, 0.0]),
                        ("+Y", [0.0, 1.0, 0.0]),
                        ("−Y", [0.0, -1.0, 0.0]),
                        ("+Z", [0.0, 0.0, 1.0]),
                        ("−Z", [0.0, 0.0, -1.0]),
                    ] {
                        if ui.small_button(name).clicked() {
                            panel.normal = normal;
                        }
                    }
                });
                ui.end_row();
                prop_label(ui, "break_end", "depth");
                prop_slider(ui, "break_end", "depth", &mut panel.depth);
                ui.end_row();
                prop_label(ui, "break_end", "splinters");
                prop_slider(ui, "break_end", "splinters", &mut panel.splinters);
                ui.end_row();
                prop_label(ui, "break_end", "length");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut panel.length[0])
                            .range(1.0..=64.0)
                            .speed(0.2),
                    );
                    ui.add(
                        egui::DragValue::new(&mut panel.length[1])
                            .range(1.0..=64.0)
                            .speed(0.2),
                    );
                });
                ui.end_row();
                prop_label(ui, "break_end", "thickness");
                prop_slider(ui, "break_end", "thickness", &mut panel.thickness);
                ui.end_row();
                prop_label(ui, "break_end", "taper");
                prop_slider(ui, "break_end", "taper", &mut panel.taper);
                ui.end_row();
                prop_label(ui, "break_end", "rimBias");
                prop_slider(ui, "break_end", "rimBias", &mut panel.rim_bias);
                ui.end_row();
                prop_label(ui, "break_end", "bark");
                prop_drag(ui, "break_end", "bark", &mut panel.bark);
                ui.end_row();
                prop_label(ui, "break_end", "sapwood");
                ui.add(
                    egui::TextEdit::singleline(&mut panel.sapwood)
                        .hint_text(tr!("e.g. 11, 12"))
                        .desired_width(120.0),
                );
                ui.end_row();
                prop_label(ui, "break_end", "tips");
                prop_drag(ui, "break_end", "tips", &mut panel.tips);
                ui.end_row();
                prop_label(ui, "break_end", "seed");
                prop_drag(ui, "break_end", "seed", &mut panel.seed);
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("Point at selection")).clicked() {
                session.break_point_at_selection();
            }
            if ui.button(tr!("Break")).clicked() {
                session.break_from_panel();
            }
        });
    });
}

/// MCP `scatter`: small pieces that settle into a heap.
pub(super) fn scatter(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Scatter"));
        let panel = &mut session.scatter_panel;
        egui::Grid::new("scatter-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "scatter", "count");
                prop_slider(ui, "scatter", "count", &mut panel.count);
                ui.end_row();
                prop_label(ui, "scatter", "kinds");
                ui.horizontal_wrapped(|ui| {
                    for (on, name) in panel.kinds.iter_mut().zip([
                        tr!("Shard"),
                        tr!("Chip"),
                        tr!("Pebble"),
                        tr!("Chunk"),
                    ]) {
                        ui.toggle_value(on, name);
                    }
                });
                ui.end_row();
                prop_label(ui, "scatter", "size");
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut panel.size[0]).range(1..=16));
                    ui.add(egui::DragValue::new(&mut panel.size[1]).range(1..=16));
                });
                ui.end_row();
                prop_label(ui, "scatter", "palettes");
                ui.add(
                    egui::TextEdit::singleline(&mut panel.palettes)
                        .hint_text(tr!("active slot"))
                        .desired_width(120.0),
                );
                ui.end_row();
                prop_label(ui, "scatter", "clump");
                prop_slider(ui, "scatter", "clump", &mut panel.clump);
                ui.end_row();
                prop_label(ui, "scatter", "seed");
                prop_drag(ui, "scatter", "seed", &mut panel.seed);
                ui.end_row();
            });
        let scope = if session.picked.is_empty() {
            tr!("Scatter over object")
        } else {
            tr!("Scatter over selection")
        };
        if ui.button(scope).clicked() {
            session.scatter_from_panel();
        }
        ui.label(
            RichText::new(tr!(
                "Pieces fall from the top of the box and rest on what is below."
            ))
            .small()
            .color(DIM),
        );
    });
}

pub(super) fn axis_buttons(ui: &mut Ui, _which: &str, mut act: impl FnMut(Axis)) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("X").clicked() {
            act(Axis::X);
        }
        if ui.button("Y").clicked() {
            act(Axis::Y);
        }
        if ui.button("Z").clicked() {
            act(Axis::Z);
        }
    });
}
