//! Hit targets and actions shared by the editor and remote UI controls.
use super::*;
use glam::Vec3;

type RegionPoint = (UiRegion, (f32, f32));

impl Session {
    pub fn clear_ui(&mut self) {
        self.ui_regions.clear();
    }

    pub fn note_ui(&mut self, id: &str, label: &str, rect: egui::Rect, action: UiAction) {
        self.push_ui(id, label, rect, action, false);
    }

    /// [`Self::note_ui`] for a control in a popup, which a click reaches
    /// before anything noted under it.
    pub fn note_popup_ui(&mut self, id: &str, label: &str, rect: egui::Rect, action: UiAction) {
        self.push_ui(id, label, rect, action, true);
    }

    fn push_ui(&mut self, id: &str, label: &str, rect: egui::Rect, action: UiAction, popup: bool) {
        self.ui_regions.push(UiRegion {
            id: id.to_string(),
            label: label.to_string(),
            x: rect.min.x,
            y: rect.min.y,
            w: rect.width(),
            h: rect.height(),
            action,
            popup,
        });
    }

    /// Topmost registered control under a window point, a popup's first.
    /// `None` actions,
    /// such as the window rectangle, are not click targets. Phone controls
    /// with a `mobile.` id stay clickable: undo and the sheets have no
    /// session action.
    pub fn ui_target(&self, x: f32, y: f32) -> Option<UiRegion> {
        let hit = |popup: bool| {
            self.ui_regions.iter().rev().find(|region| {
                region.popup == popup && listed_control(region) && region.contains(x, y)
            })
        };
        hit(true).or_else(|| hit(false)).cloned()
    }

    /// The control and the point an MCP `ui_click` names: by `id` (the
    /// latest region noted with it, at `x`, `y` if given, else at a
    /// slider's `value` along its track, else its centre), or the topmost
    /// control at `x`, `y`. `Ok(None)` is a point on no listed control.
    pub fn ui_click_target(
        &self,
        params: &serde_json::Value,
    ) -> Result<Option<RegionPoint>, String> {
        let number = |key: &str| params.get(key).and_then(serde_json::Value::as_f64);
        let point = match (number("x"), number("y")) {
            (Some(x), Some(y)) => Some((x as f32, y as f32)),
            (None, None) => None,
            _ => return Err("pass both x and y, or neither with id".into()),
        };
        let Some(id) = params.get("id").and_then(serde_json::Value::as_str) else {
            if number("value").is_some() {
                return Err("value needs the id of a slider".into());
            }
            let (x, y) = point.ok_or("pass id, or x and y")?;
            return Ok(self.ui_target(x, y).map(|region| (region, (x, y))));
        };
        let region = self
            .ui_regions
            .iter()
            .rev()
            .find(|region| region.id == id && listed_control(region))
            .cloned()
            .ok_or_else(|| {
                format!("no control `{id}` is on screen; ui_inspect lists the ones that are")
            })?;
        let centre = (region.x + region.w / 2.0, region.y + region.h / 2.0);
        let at = match (point, number("value")) {
            (Some(_), Some(_)) => return Err("pass x and y or value, not both".into()),
            (Some(point), None) => point,
            (None, Some(value)) => {
                let UiAction::Slider(spec) = region.action else {
                    return Err(format!("`{id}` is not a slider; value is a slider's"));
                };
                let span = spec.max - spec.min;
                let t = if span.abs() <= f32::EPSILON {
                    0.0
                } else {
                    ((value as f32 - spec.min) / span).clamp(0.0, 1.0)
                };
                (region.x + region.w * t, centre.1)
            }
            (None, None) => centre,
        };
        Ok(Some((region, at)))
    }

    pub fn activate_ui(&mut self, region: &UiRegion, at: Option<(f32, f32)>) -> Result<(), String> {
        match region.action {
            UiAction::None | UiAction::Navigation | UiAction::Viewport => {}
            UiAction::Tool(tool) => self.tool = tool,
            UiAction::Mode(mode) => self.tool_mode = mode,
            UiAction::Editor(mode) => self.editor_mode = mode,
            UiAction::Render(mode) => self.render_mode = mode,
            UiAction::NewObject => self.new_object(),
            UiAction::Duplicate => self.duplicate_object(),
            UiAction::DeleteObject => {
                if self.objects.len() < 2 {
                    return Err("the only object cannot be deleted".into());
                }
                self.delete_object();
            }
            UiAction::ObjectHidden(index) => {
                let hidden = !self.objects.get(index).ok_or("no such object")?.hidden;
                self.set_object(index, None, None, Some(hidden))?;
            }
            UiAction::Mirror(axis) => {
                self.mirror_selected(axis)?;
            }
            UiAction::MirrorBones => self.mirror_bones = !self.mirror_bones,
            UiAction::ClearPose => self.clear_pose(),
            UiAction::AddClip => self.add_drafted_clip()?,
            UiAction::KeyPose => {
                self.key_pose()?;
            }
            UiAction::RemoveClip => self.remove_selected_clip()?,
            UiAction::ShowBones => self.show_bones = !self.show_bones,
            UiAction::BevelPreview => {
                if self.export.bevel.is_some() && self.render_mode == RenderMode::Edit {
                    self.bevel_preview = !self.bevel_preview;
                    self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
                }
            }
            UiAction::Export(flag) => {
                if flag == ExportFlag::Bake {
                    self.export.bake = match self.export.bake {
                        Some(_) => None,
                        None => Some(crate::export::bake::Bake::default()),
                    };
                    return Ok(());
                }
                let value = match flag {
                    ExportFlag::Bake => unreachable!("handled above"),
                    ExportFlag::Merge => &mut self.export.merge,
                    ExportFlag::VertexColors => &mut self.export.vertex_colors,
                    ExportFlag::Hidden => &mut self.export.export_hidden,
                    ExportFlag::Split => &mut self.export.split_objects,
                    ExportFlag::Pivots => &mut self.export.object_pivots,
                    ExportFlag::Atlas => &mut self.export.color_atlas,
                };
                *value = !*value;
            }
            UiAction::Palette(slot) => self.select_palette_slot(slot, false),
            UiAction::OpToggle(tool, key) => self.flip_op_arg(tool, key),
            UiAction::OpChoice(tool, key, item) => {
                self.set_op_arg(tool, key, item.map(Into::into));
            }
            UiAction::Slider(spec) => {
                let (x, _) = at.ok_or("slider click needs a point")?;
                let t = if region.w <= f32::EPSILON {
                    0.0
                } else {
                    (x - region.x) / region.w
                };
                self.apply_slider(spec, t);
            }
        }
        Ok(())
    }

    pub(super) fn apply_slider(&mut self, spec: SliderSpec, t: f32) {
        let t = t.clamp(0.0, 1.0);
        let value = spec.min + (spec.max - spec.min) * t;
        if spec.target.is_material() {
            self.checkpoint();
        }
        self.write_slider(spec.target, value);
        if spec.target.is_material() {
            self.commit();
        }
    }

    pub(crate) fn write_slider(&mut self, target: SliderTarget, value: f32) {
        // A tool argument in op_args is kept in f64 by write_op_slider;
        // another schema-drawn slider's range is the registry's.
        let value = match target.op_arg() {
            Some(_) => value,
            None => target.registry_clamp(value),
        };
        let whole = value.round() as i32;
        match target {
            SliderTarget::TubePeriod
            | SliderTarget::TubeSectors
            | SliderTarget::TubeAspect
            | SliderTarget::StrandWidth
            | SliderTarget::StrandThickness
            | SliderTarget::StrandStep
            | SliderTarget::StrandPeriod
            | SliderTarget::TubeRoll
            | SliderTarget::RoundRadius
            | SliderTarget::TorusTube
            | SliderTarget::NoiseScale
            | SliderTarget::NoiseThreshold
            | SliderTarget::NoiseOctaves
            | SliderTarget::NoiseSeed
            | SliderTarget::PerlinLo
            | SliderTarget::PerlinHi
            | SliderTarget::TreeDepth
            | SliderTarget::TreeWildness
            | SliderTarget::TreeTrunk
            | SliderTarget::TreeLeaf
            | SliderTarget::TreeSeed
            | SliderTarget::HelixTurns
            | SliderTarget::HelixRadius
            | SliderTarget::HelixTube
            | SliderTarget::ConiferTiers
            | SliderTarget::ConiferRagged
            | SliderTarget::ConiferClump
            | SliderTarget::ConiferTrunk
            | SliderTarget::ConiferCrown
            | SliderTarget::ConiferNeedle
            | SliderTarget::ConiferSeed
            | SliderTarget::PrismSides
            | SliderTarget::GenWall => self.write_op_slider(target, value),
            SliderTarget::BrushSize => self.brush_size = whole,
            SliderTarget::FoliageSeed => self.foliage_seed = whole,
            SliderTarget::FoliageDensity => self.foliage_density = value,
            SliderTarget::MaxSamples => self.max_samples = whole,
            SliderTarget::AdaptiveThreshold => self.noise_threshold = value,
            SliderTarget::AdaptiveMinSamples => self.adaptive_min_samples = whole,
            SliderTarget::Aperture => self.aperture = value,
            SliderTarget::FocusDistance => self.focus_distance = value,
            SliderTarget::MaterialRoughness => self.material_mut().roughness = value,
            SliderTarget::MaterialMetallic => self.material_mut().metallic = value,
            SliderTarget::MaterialTransparency => self.material_mut().transparency = value,
            SliderTarget::MaterialIor => self.material_mut().ior = value,
            SliderTarget::MaterialEmission => {
                // Shown 0..100, kept as a share.
                self.material_mut().emission = value / 100.0;
            }
            SliderTarget::MaterialPower => self.material_mut().emission_power = whole,
            SliderTarget::MotionAmount => {
                self.material_mut().motion_amount = value;
                self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
            }
            SliderTarget::MaxBounces => self.max_bounces = whole,
            SliderTarget::NeeRis => self.nee_ris = whole,
            SliderTarget::DirectClamp => self.direct_clamp = value,
            SliderTarget::IndirectClamp => self.indirect_clamp = value,
            SliderTarget::BloomThreshold => self.bloom_threshold = value,
            SliderTarget::BloomIntensity => self.bloom_intensity = value,
            SliderTarget::BloomRadius => self.bloom_radius = value,
            SliderTarget::EmaFloor => self.ema_floor = value,
            SliderTarget::SkyIntensity => self.sky_intensity = value,
            SliderTarget::HorizonSoftness => self.horizon_softness = value,
            SliderTarget::SunElevation => self.sun_elevation = value,
            SliderTarget::SunAzimuth => self.sun_azimuth = value,
            SliderTarget::SunDisc => self.sun_disc = value,
            SliderTarget::SunIntensity => self.sun_intensity = value,
            SliderTarget::TubeStart => self.tube_start = value,
            SliderTarget::TubeEnd => self.tube_end = value,
            SliderTarget::TubeSecond => self.tube_second = whole.clamp(1, 255),
            SliderTarget::SmoothIterations => self.smooth_iterations = whole,
            SliderTarget::SmoothFillAt => self.smooth_fill_at = whole,
            SliderTarget::SmoothRemoveAt => self.smooth_remove_at = whole,
            SliderTarget::ExportAo => self.export.ao_strength = value,
            SliderTarget::ExportBevel => {
                self.export.bevel = (value > 0.0).then_some(crate::bevel::Bevel {
                    size: value,
                    mode: self.bevel_mode,
                });
                self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
            }
            SliderTarget::ExportAoRadius => {
                self.export.ao_radius =
                    whole.clamp(0, crate::export::occlusion::MAX_RADIUS as i32) as u32;
            }
            SliderTarget::BakeOcclusion
            | SliderTarget::BakeDistance
            | SliderTarget::BakeRays
            | SliderTarget::BakeSunEnergy
            | SliderTarget::BakeAmbientEnergy
            | SliderTarget::BakeSunSoftness => {
                if let Some(bake) = &mut self.export.bake {
                    match target {
                        SliderTarget::BakeOcclusion => bake.occlusion = value,
                        SliderTarget::BakeDistance => bake.distance = value,
                        SliderTarget::BakeRays => bake.rays = whole as u32,
                        SliderTarget::BakeSunEnergy => bake.sun_energy = value,
                        SliderTarget::BakeAmbientEnergy => bake.ambient_energy = value,
                        _ => {
                            bake.sun_softness = value;
                            bake.sun_rays = if bake.sun_softness > 0.0 { 16 } else { 1 };
                        }
                    }
                }
            }
        }
    }

    /// Press and release at one world ray, so a connected click can stamp
    /// the active tool without a second frame.
    pub(crate) fn click_viewport(&mut self, ray: (Vec3, Vec3)) {
        let drag = ToolDrag {
            rays: vec![ray],
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        };
        self.pointer(
            crate::state::PointerInput {
                inside: true,
                primary_down: true,
                primary_pressed: true,
                primary_released: true,
                secondary_down: false,
                secondary_pressed: false,
                middle_down: false,
                middle_pressed: false,
                space: false,
                delta: glam::Vec2::ZERO,
                scroll: 0.0,
                ray: Some(ray),
            },
            &drag,
            false,
            false,
        );
    }

    pub fn describe_ui(&self) -> serde_json::Value {
        let window = self.ui_regions.iter().find(|region| region.id == "window");
        let regions: Vec<serde_json::Value> = self
            .ui_regions
            .iter()
            .filter(|region| listed_control(region))
            .map(|region| {
                serde_json::json!({
                    "id": region.id,
                    "label": region.label,
                    "x": region.x,
                    "y": region.y,
                    "width": region.w,
                    "height": region.h,
                })
            })
            .collect();
        serde_json::json!({
            "tool": self.tool.name(),
            "toolMode": match self.tool_mode {
                ToolMode::Add => "Add",
                ToolMode::Remove => "Remove",
                ToolMode::Paint => "Paint",
            },
            "editorMode": match self.editor_mode {
                EditorMode::Model => "Model",
                EditorMode::Object => "Object",
            },
            "renderMode": match self.render_mode {
                RenderMode::Edit => "Edit",
                RenderMode::Render => "Render",
            },
            "activeObject": self.active().name,
            "voxels": self.voxel_count(),
            "status": self.status,
            "window": window.map(|region| serde_json::json!({
                "x": region.x,
                "y": region.y,
                "width": region.w,
                "height": region.h,
            })),
            "regions": regions,
        })
    }
}

fn listed_control(region: &UiRegion) -> bool {
    region.action != UiAction::None || region.id.starts_with("mobile.")
}
