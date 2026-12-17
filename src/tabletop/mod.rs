//! Building voxel models by hand on a real table with Apple Vision Pro: the
//! platform-neutral half, around the editor's own [`Session`].
//!
//! The visionOS shell (`visionos/FroxelTabletop`) owns only the app
//! lifecycle, the mixed immersive space, RealityKit entities and the ARKit
//! providers. It hands this module plain numbers: plane and anchor poses,
//! tracking state, and pinch rays in room metres. Everything else happens
//! here, through the C ABI in [`ffi`]:
//!
//! - placement: table candidates, manual placement, the 2 cm grid, the
//!   confirm step, the anchor and tracking loss ([`placement`]);
//! - targeting: room rays into cells and the face a pinch would edit,
//!   aimed exactly as the Brush aims ([`Session::tabletop_target`]);
//! - editing: a pinch is a [`Session::pointer`] press, drag and release with
//!   the Brush in Add, Paint or Remove mode, so a stroke is one undo step;
//!   a cancel is [`Session::cancel_stroke`];
//! - Undo/Redo, palette, `.vox` open and save, recovery copies, and the
//!   chunk meshes ([`meshes`]), all through the editor's code.
//!
//! See `docs/research/visionos-rust-progress.md`.

pub mod ffi;
pub mod hands;
pub mod meshes;
pub mod placement;

use std::path::{Path, PathBuf};

use glam::{Mat4, Vec3};

use crate::state::recovery::Recovery;
use crate::state::tabletop::{Phase, Target};
use crate::state::{Session, Tool, ToolMode};
use placement::{BuildBox, Placement, Plane, PlaneVerdict, Pose};

/// How long a pinch is held, or how far it moves, before it edits.
pub const ARM_SECONDS: f64 = 0.08;
/// A pinch whose hand moves faster than this at its start does not arm.
pub const MAX_ARM_SPEED: f32 = 1.5;
/// The most cells one stroke event fills between its ray and the last one.
pub const MAX_STROKE_STEPS: i32 = 64;
/// The default build box: footprint and height in cells.
pub const BOX_FOOTPRINT: i32 = 32;
pub const BOX_HEIGHT: i32 = 32;

/// The edit a pinch makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Add = 0,
    Paint = 1,
    Erase = 2,
}

impl Mode {
    pub fn from_code(code: u32) -> Option<Mode> {
        match code {
            0 => Some(Mode::Add),
            1 => Some(Mode::Paint),
            2 => Some(Mode::Erase),
            _ => None,
        }
    }

    fn tool_mode(self) -> ToolMode {
        match self {
            Mode::Add => ToolMode::Add,
            Mode::Paint => ToolMode::Paint,
            Mode::Erase => ToolMode::Remove,
        }
    }
}

/// Where the placement stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// No candidate yet: the shell shows table highlights or the manual base.
    Unplaced = 0,
    /// A candidate the person can still move, turn and scale; no edits.
    Candidate = 1,
    /// Confirmed and tracked: edits are allowed.
    Placed = 2,
    /// Confirmed, but the anchor or the device lost tracking: edits are
    /// frozen until tracking returns.
    Lost = 3,
}

/// What became of one pinch event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do (an event for a pinch that is not tracked).
    Ignored = 0,
    /// Armed: the target is shown, nothing written yet.
    Armed = 1,
    /// The stroke wrote cells (or was released with them).
    Edited = 2,
    /// The pinch ended and its stroke was committed as one undo step.
    Committed = 3,
    /// The stroke was dropped and its cells put back.
    Cancelled = 4,
    /// Refused: not placed, tracking lost, or edits locked.
    Blocked = 5,
    /// Refused: the ray hits nothing editable inside the build box.
    Outside = 6,
    /// Refused: the hand moved too fast when it pinched.
    TooFast = 7,
    /// A second hand pinched: any stroke was cancelled and both pinches are
    /// ignored until they end.
    SecondHand = 8,
    /// A system pinch while hand tracking runs and sees a hand: the hand's
    /// own pinch edits, so this one is ignored until it ends.
    HandsActive = 9,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ray {
    origin: Vec3,
    dir: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pinch {
    Idle,
    /// Pinched; edits start after [`ARM_SECONDS`] or a move to another cell.
    Armed {
        hand: u32,
        since: f64,
        ray: Ray,
        target: Target,
    },
    /// The Session holds a stroke in progress.
    Stroking {
        hand: u32,
        last: Ray,
    },
}

/// The editor session as the tabletop drives it.
pub struct Tabletop {
    pub session: Session,
    pub mode: Mode,
    pub locked: bool,
    stage: Stage,
    placement: Placement,
    build: BuildBox,
    planes: Vec<Plane>,
    head: Option<Mat4>,
    pinch: Pinch,
    /// Hands whose pinch was refused or cancelled: their events are ignored
    /// until they release.
    ignored: Vec<u32>,
    meshes: meshes::Meshes,
    recovery: Option<Recovery>,
    hands: hands::Hands,
    pub status: String,
}

/// A target the shell can draw: the face the ray hits and the cell the
/// mode writes, both in world cells, and whether the write is allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preview {
    pub cell: (i32, i32, i32),
    pub normal: (i32, i32, i32),
    pub write: (i32, i32, i32),
    pub ground: bool,
    pub inside: bool,
}

impl Default for Tabletop {
    fn default() -> Self {
        Self::new()
    }
}

impl Tabletop {
    /// A blank document of one empty object, unplaced.
    pub fn new() -> Self {
        let mut session = Session::new();
        session.tabletop_blank();
        let mut table = Tabletop {
            session,
            mode: Mode::Add,
            locked: false,
            stage: Stage::Unplaced,
            placement: Placement {
                pose: Pose {
                    at: Vec3::ZERO,
                    yaw: 0.0,
                },
                cell: placement::DEFAULT_CELL,
                focus: Vec3::ZERO,
            },
            build: BuildBox::around((0, 0), BOX_FOOTPRINT, BOX_HEIGHT),
            planes: Vec::new(),
            head: None,
            pinch: Pinch::Idle,
            ignored: Vec::new(),
            meshes: meshes::Meshes::default(),
            recovery: None,
            hands: hands::Hands::default(),
            status: String::new(),
        };
        table.setup_tool();
        table.fit_box();
        table
    }

    /// The editor state the tabletop edits with: the Brush, one cell, no
    /// mirror, Model mode, the edit view, and the active slot from the
    /// editor's own default.
    fn setup_tool(&mut self) {
        let s = &mut self.session;
        s.tool = Tool::Brush;
        s.brush_size = 1;
        s.tool_mode = self.mode.tool_mode();
        s.editor_mode = crate::state::EditorMode::Model;
        s.render_mode = crate::state::RenderMode::Edit;
        s.bevel_preview = false;
        s.sample_armed = false;
    }

    fn fit_box(&mut self) {
        let bounds = world_bounds(&self.session);
        self.build = BuildBox::fitting(bounds, BOX_FOOTPRINT, BOX_HEIGHT);
        self.placement.focus = self.build.focus();
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn placement(&self) -> Placement {
        self.placement
    }

    pub fn build_box(&self) -> BuildBox {
        self.build
    }

    /// The model root's room transform.
    pub fn room_from_cells(&self) -> Mat4 {
        self.placement.room_from_cells()
    }

    // --- Placement ---------------------------------------------------------

    /// The device pose, for the table height rule and manual placement.
    pub fn set_head(&mut self, room_from_head: Mat4) {
        self.head = Some(room_from_head);
    }

    /// A plane ARKit added or updated. Returns whether it is a table.
    pub fn update_plane(&mut self, plane: Plane) -> PlaneVerdict {
        let verdict = placement::judge_plane(&plane, self.head.map(|m| m.w_axis.truncate()));
        self.planes.retain(|p| p.id != plane.id);
        if verdict == PlaneVerdict::Table {
            self.planes.push(plane);
        }
        verdict
    }

    pub fn remove_plane(&mut self, id: u64) {
        self.planes.retain(|p| p.id != id);
    }

    pub fn table_count(&self) -> usize {
        self.planes.len()
    }

    /// Aim the candidate with a room ray: onto the nearest table it meets,
    /// or, with no table under it, along the candidate's own height (the
    /// manual base). The model turns to face the head. Refused once placed.
    pub fn aim_candidate(&mut self, origin: Vec3, dir: Vec3) -> bool {
        if matches!(self.stage, Stage::Placed | Stage::Lost) {
            return false;
        }
        let dir = dir.normalize_or_zero();
        let on_table = self
            .planes
            .iter()
            .filter_map(|plane| placement::hit_plane(plane, origin, dir))
            .min_by(|a, b| a.distance(origin).total_cmp(&b.distance(origin)));
        let point = on_table.or_else(|| match self.stage {
            Stage::Candidate => placement::hit_height(self.placement.pose.at.y, origin, dir),
            _ => None,
        });
        let Some(at) = point else {
            return false;
        };
        let yaw = match self.head {
            Some(head) => placement::facing_yaw(at, head.w_axis.truncate()),
            None => self.placement.pose.yaw,
        };
        self.placement.pose = Pose { at, yaw };
        self.stage = Stage::Candidate;
        true
    }

    /// The manual base in front of the head (simulator, or world sensing
    /// denied).
    pub fn place_manually(&mut self, room_from_head: Mat4) -> bool {
        if matches!(self.stage, Stage::Placed | Stage::Lost) {
            return false;
        }
        self.head = Some(room_from_head);
        self.placement.pose = placement::manual_pose(room_from_head);
        self.stage = Stage::Candidate;
        true
    }

    /// Turn the candidate by `steps` snaps of 15°.
    pub fn turn(&mut self, steps: i32) -> bool {
        if self.stage != Stage::Candidate {
            return false;
        }
        let step = placement::YAW_STEP_DEGREES.to_radians();
        self.placement.pose.yaw =
            placement::snap_yaw(self.placement.pose.yaw + step * steps as f32);
        true
    }

    /// The cell edge, snapped to 1, 2 or 4 cm. Only before confirming.
    pub fn set_cell_size(&mut self, metres: f32) -> bool {
        if self.stage == Stage::Placed || self.stage == Stage::Lost || !metres.is_finite() {
            return false;
        }
        self.placement.cell = placement::snap_cell(metres);
        true
    }

    /// Confirm the candidate: edits are allowed from now on. The shell
    /// creates its world anchor at [`Tabletop::placement`]'s pose and
    /// reports it with [`Tabletop::update_anchor`].
    pub fn confirm(&mut self) -> bool {
        if self.stage != Stage::Candidate {
            return false;
        }
        self.stage = Stage::Placed;
        self.planes.clear();
        true
    }

    /// Go back to placing (a moved table: re-seat). Any stroke is dropped;
    /// the document is not touched.
    pub fn unplace(&mut self) {
        self.cancel_all();
        self.stage = if self.stage == Stage::Unplaced {
            Stage::Unplaced
        } else {
            Stage::Candidate
        };
    }

    /// The world anchor's latest transform and tracking. Losing tracking
    /// drops any stroke in progress and freezes editing; regaining it
    /// unfreezes. The pose keeps only its position and heading.
    pub fn update_anchor(&mut self, room_from_anchor: Option<Mat4>, tracked: bool) {
        if let Some(m) = room_from_anchor {
            if m.is_finite() {
                self.placement.pose = Pose::from_matrix(m);
            }
        }
        self.set_tracking(tracked);
    }

    /// Whether the device and the anchor are tracked. Called with false on
    /// a tracking-state event, a paused provider, or the scene going to the
    /// background.
    pub fn set_tracking(&mut self, tracked: bool) {
        match (self.stage, tracked) {
            (Stage::Placed, false) => {
                self.cancel_all();
                self.stage = Stage::Lost;
                self.status = "Hold still, finding your table.".into();
            }
            (Stage::Lost, true) => {
                self.stage = Stage::Placed;
                self.status.clear();
            }
            (_, false) => self.cancel_all(),
            _ => {}
        }
    }

    /// Restore a saved placement record (cell size, yaw, focus) after a
    /// relaunch, once the shell found its world anchor again.
    pub fn restore_placement(&mut self, record: Placement) -> bool {
        if !record.pose.at.is_finite() || !record.focus.is_finite() {
            return false;
        }
        self.placement = Placement {
            cell: placement::snap_cell(record.cell),
            ..record
        };
        self.stage = Stage::Placed;
        true
    }

    // --- Targeting and editing ----------------------------------------------

    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.cancel_all();
        }
        self.mode = mode;
        self.session.tool_mode = mode.tool_mode();
    }

    pub fn set_slot(&mut self, slot: u8) -> bool {
        if slot == 0 {
            return false;
        }
        self.session.active_slot = slot;
        self.session.palette_slots = std::iter::once(slot).collect();
        self.session.palette_anchor = slot;
        true
    }

    fn editable(&self) -> bool {
        self.stage == Stage::Placed && !self.locked
    }

    fn cell_ray(&self, ray: Ray) -> Option<(Vec3, Vec3)> {
        self.placement.ray_to_cells(ray.origin, ray.dir)
    }

    fn target(&self, ray: Ray) -> Option<Target> {
        let (origin, dir) = self.cell_ray(ray)?;
        self.session.tabletop_target(origin, dir)
    }

    /// The write cell of a target in world cells, inside the box or not.
    fn inside(&self, target: &Target) -> bool {
        self.build.contains(self.to_world(target.write))
    }

    fn to_world(&self, cell: (i32, i32, i32)) -> (i32, i32, i32) {
        let t = self.session.active().translation;
        (cell.0 + t.0, cell.1 + t.1, cell.2 + t.2)
    }

    /// What a pinch along this room ray would edit, for the shell to draw.
    pub fn preview(&self, origin: Vec3, dir: Vec3) -> Option<Preview> {
        if self.stage != Stage::Placed {
            return None;
        }
        let target = self.target(Ray { origin, dir })?;
        Some(Preview {
            cell: self.to_world(target.cell),
            normal: target.normal,
            write: self.to_world(target.write),
            ground: target.ground,
            inside: self.inside(&target) && !self.locked,
        })
    }

    /// A pinch began. `speed` is the hand's speed in m/s when known (0
    /// otherwise), `time` the event time in seconds.
    pub fn pinch_begin(
        &mut self,
        hand: u32,
        time: f64,
        origin: Vec3,
        dir: Vec3,
        speed: f32,
    ) -> Outcome {
        let direct = hand == hands::LEFT_ID || hand == hands::RIGHT_ID;
        if !direct && self.hands.claims_indirect() {
            // Hand tracking sees the hands: their own pinches edit, and one
            // pinch must not edit twice.
            self.ignore(hand);
            return Outcome::HandsActive;
        }
        if !matches!(self.pinch, Pinch::Idle) {
            let active = match self.pinch {
                Pinch::Armed { hand, .. } | Pinch::Stroking { hand, .. } => hand,
                Pinch::Idle => hand,
            };
            if active != hand {
                // A second hand: no edit from either until both let go.
                self.cancel_all();
                self.ignore(active);
                self.ignore(hand);
                return Outcome::SecondHand;
            }
            // The same hand again without an end: the old one is lost.
            self.cancel_all();
        }
        self.ignored.retain(|h| *h != hand);
        if !self.editable() {
            self.ignore(hand);
            return Outcome::Blocked;
        }
        if speed > MAX_ARM_SPEED {
            self.ignore(hand);
            return Outcome::TooFast;
        }
        let ray = Ray { origin, dir };
        match self.target(ray) {
            Some(target) if self.inside(&target) => {
                self.pinch = Pinch::Armed {
                    hand,
                    since: time,
                    ray,
                    target,
                };
                Outcome::Armed
            }
            _ => {
                self.ignore(hand);
                Outcome::Outside
            }
        }
    }

    /// The pinch moved.
    pub fn pinch_move(&mut self, hand: u32, time: f64, origin: Vec3, dir: Vec3) -> Outcome {
        let ray = Ray { origin, dir };
        match self.pinch {
            Pinch::Armed {
                hand: armed,
                since,
                ray: start,
                target,
            } if armed == hand => {
                if !self.editable() {
                    self.cancel_all();
                    return Outcome::Blocked;
                }
                let moved = self.target(ray).map(|t| t.write) != Some(target.write);
                if time - since < ARM_SECONDS && !moved {
                    return Outcome::Armed;
                }
                let Some(cells) = self.cell_ray(start) else {
                    self.cancel_all();
                    return Outcome::Cancelled;
                };
                // The stroke starts where the pinch began, then follows.
                self.session.tabletop_pointer(Phase::Press, cells);
                self.pinch = Pinch::Stroking { hand, last: start };
                self.drag(hand, ray);
                Outcome::Edited
            }
            Pinch::Stroking { hand: active, .. } if active == hand => {
                if !self.editable() {
                    self.cancel_all();
                    return Outcome::Blocked;
                }
                self.drag(hand, ray);
                Outcome::Edited
            }
            _ => Outcome::Ignored,
        }
    }

    /// Move the stroke to `ray`. Events come at the system's pace and an
    /// indirect pinch moves its point several cells between two of them, so
    /// when the write cell jumps, the rays between the last stamped one and
    /// this one are stamped too, one cell apart, and the stroke has no gaps.
    /// They aim at the stroke's base as every stamp does, so a stroke never
    /// climbs onto itself.
    fn drag(&mut self, hand: u32, ray: Ray) {
        let last = match self.pinch {
            Pinch::Stroking { last, .. } => Some(last),
            _ => None,
        };
        let steps = last
            .and_then(|last| {
                let a = self.target(last)?.write;
                let b = self.target(ray)?.write;
                Some(
                    (a.0 - b.0)
                        .abs()
                        .max((a.1 - b.1).abs())
                        .max((a.2 - b.2).abs()),
                )
            })
            .unwrap_or(1)
            .clamp(1, MAX_STROKE_STEPS);
        for i in 1..=steps {
            let step = match last {
                Some(last) if steps > 1 => {
                    let t = i as f32 / steps as f32;
                    Ray {
                        origin: last.origin.lerp(ray.origin, t),
                        dir: last.dir.lerp(ray.dir, t).normalize_or(ray.dir),
                    }
                }
                _ => ray,
            };
            self.stamp(hand, step);
        }
    }

    /// Stamp along `ray` when its write cell is in the box; otherwise the
    /// stroke waits for the hand to come back.
    fn stamp(&mut self, hand: u32, ray: Ray) {
        let Some(target) = self.target(ray) else {
            return;
        };
        if !self.inside(&target) {
            return;
        }
        if let Some((origin, dir)) = self.cell_ray(ray) {
            self.session.tabletop_pointer(Phase::Drag, (origin, dir));
            self.pinch = Pinch::Stroking { hand, last: ray };
        }
    }

    /// The pinch ended: a quick tap places one cell, a stroke commits, both
    /// as one undo step.
    pub fn pinch_end(&mut self, hand: u32, _time: f64, origin: Vec3, dir: Vec3) -> Outcome {
        let ray = Ray { origin, dir };
        let outcome = match self.pinch {
            Pinch::Armed {
                hand: armed,
                ray: start,
                ..
            } if armed == hand => {
                self.pinch = Pinch::Idle;
                if !self.editable() {
                    return Outcome::Blocked;
                }
                match self.cell_ray(start) {
                    Some(cells) => {
                        self.session.tabletop_pointer(Phase::Tap, cells);
                        Outcome::Committed
                    }
                    None => Outcome::Ignored,
                }
            }
            Pinch::Stroking { hand: active, last } if active == hand => {
                self.pinch = Pinch::Idle;
                if !self.editable() {
                    self.session.cancel_stroke();
                    return Outcome::Cancelled;
                }
                // The release carries the end of the drag, from inside the box.
                let end = match self.target(ray) {
                    Some(target) if self.inside(&target) => ray,
                    _ => last,
                };
                match self.cell_ray(end) {
                    Some(cells) => self.session.tabletop_pointer(Phase::Release, cells),
                    None => self.session.cancel_stroke(),
                }
                Outcome::Committed
            }
            _ => Outcome::Ignored,
        };
        self.ignored.retain(|h| *h != hand);
        if outcome == Outcome::Committed {
            self.touch_recovery();
        }
        outcome
    }

    /// The system cancelled the pinch (or the hand lost tracking): drop the
    /// stroke and put its cells back.
    pub fn pinch_cancel(&mut self, hand: u32) -> Outcome {
        let active = match self.pinch {
            Pinch::Armed { hand, .. } | Pinch::Stroking { hand, .. } => Some(hand),
            Pinch::Idle => None,
        };
        self.ignored.retain(|h| *h != hand);
        if active == Some(hand) {
            self.cancel_all();
            return Outcome::Cancelled;
        }
        Outcome::Ignored
    }

    fn ignore(&mut self, hand: u32) {
        if !self.ignored.contains(&hand) {
            self.ignored.push(hand);
        }
    }

    /// Drop any pinch, and any stroke the session holds, restoring cells.
    pub fn cancel_all(&mut self) {
        if matches!(self.pinch, Pinch::Stroking { .. }) || self.session.tabletop_stroking() {
            self.session.cancel_stroke();
        }
        self.pinch = Pinch::Idle;
        // A closed hand must open before it edits again.
        self.hands.interrupt();
    }

    pub fn stroking(&self) -> bool {
        matches!(self.pinch, Pinch::Stroking { .. })
    }

    pub fn armed(&self) -> bool {
        matches!(self.pinch, Pinch::Armed { .. })
    }

    // --- History, files, recovery ------------------------------------------

    pub fn undo(&mut self) -> bool {
        self.cancel_all();
        let before = self.session.tabletop_history();
        self.session.undo();
        self.touch_recovery();
        self.session.tabletop_history() != before
    }

    pub fn redo(&mut self) -> bool {
        self.cancel_all();
        let before = self.session.tabletop_history();
        self.session.redo();
        self.touch_recovery();
        self.session.tabletop_history() != before
    }

    pub fn history(&self) -> (usize, usize) {
        self.session.tabletop_history()
    }

    /// Cells in every object.
    pub fn cell_count(&self) -> usize {
        self.session.objects.iter().map(|o| o.cells.len()).sum()
    }

    /// Start a new empty document. The placement stays.
    pub fn new_document(&mut self) {
        self.cancel_all();
        self.session.tabletop_blank();
        self.after_load();
    }

    /// Open a `.vox` file with the editor's reader.
    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        self.cancel_all();
        self.session.open_vox(path)?;
        self.after_load();
        Ok(())
    }

    /// Save with the editor's writer, as the desktop's Save does.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        self.cancel_all();
        self.session.write_vox(path)
    }

    fn after_load(&mut self) {
        self.setup_tool();
        self.meshes.reset();
        if self.stage == Stage::Unplaced || self.stage == Stage::Candidate {
            self.fit_box();
        } else {
            // Placed: keep the model where it stands, but let the box grow
            // to hold the new document around the same focus.
            let focus = self.placement.focus;
            self.fit_box();
            self.placement.focus = focus;
        }
    }

    /// Whether the document differs from its last save. The editor's check
    /// commits the pending undo checkpoint first, so while a stroke is in
    /// progress it is not asked (the shell reads the state after every
    /// event): that would close the stroke's undo step early, split the
    /// stroke, and leave a cancel nothing to put back. A stroke in progress
    /// counts as unsaved.
    pub fn has_unsaved_changes(&mut self) -> bool {
        if self.mid_stroke() {
            return true;
        }
        self.session.has_unsaved_changes()
    }

    /// The Session holds a stroke in progress.
    fn mid_stroke(&self) -> bool {
        matches!(self.pinch, Pinch::Stroking { .. }) || self.session.tabletop_stroking()
    }

    /// Keep recovery copies under `root` and return how many copies an
    /// earlier run left to offer.
    pub fn start_recovery(&mut self, root: PathBuf) -> usize {
        let recovery = Recovery::headless(&self.session, root);
        let offered = recovery.offered_count();
        self.recovery = Some(recovery);
        offered
    }

    /// Open the offered copy `index` (0 is the newest document's).
    pub fn recover(&mut self, index: usize) -> Result<(), String> {
        self.cancel_all();
        let recovery = self.recovery.as_mut().ok_or("Recovery is not started")?;
        recovery.recover_offered(index, &mut self.session)?;
        self.after_load();
        Ok(())
    }

    /// Keep the offered copies for the next launch.
    pub fn keep_recovery(&mut self) {
        if let Some(recovery) = self.recovery.as_mut() {
            recovery.keep_offered();
        }
    }

    /// Let recovery write a copy when one is due. Call about once a second.
    /// Not during a stroke: its check commits the stroke's checkpoint (see
    /// [`Tabletop::has_unsaved_changes`]); the copy waits for the release.
    pub fn tick(&mut self) -> Result<(), String> {
        if self.mid_stroke() {
            return Ok(());
        }
        match self.recovery.as_mut() {
            Some(recovery) => recovery.tick_headless(&mut self.session, false),
            None => Ok(()),
        }
    }

    /// Write a copy of unsaved edits now (the scene goes to the background).
    pub fn flush(&mut self) -> Result<(), String> {
        self.cancel_all();
        match self.recovery.as_mut() {
            Some(recovery) => recovery.flush(&mut self.session),
            None => Ok(()),
        }
    }

    fn touch_recovery(&mut self) {
        if let Some(recovery) = self.recovery.as_mut() {
            let _ = recovery.tick_headless(&mut self.session, true);
        }
    }

    /// The chunks that changed since the last call.
    pub fn sync_meshes(&mut self) -> &[meshes::ChunkMesh] {
        self.meshes.sync(&self.session)
    }

    /// What the last [`Tabletop::sync_meshes`] returned.
    pub fn synced(&self) -> &[meshes::ChunkMesh] {
        self.meshes.last()
    }

    pub fn reset_meshes(&mut self) {
        self.meshes.reset();
    }
}

/// The world-cell bounds of every visible object.
fn world_bounds(session: &Session) -> Option<((i32, i32, i32), (i32, i32, i32))> {
    let mut out: Option<((i32, i32, i32), (i32, i32, i32))> = None;
    for object in session.objects.iter().filter(|o| !o.hidden) {
        let t = object.translation;
        for cell in object.cells.keys() {
            let c = (cell.0 + t.0, cell.1 + t.1, cell.2 + t.2);
            out = Some(match out {
                None => (c, c),
                Some((lo, hi)) => (
                    (lo.0.min(c.0), lo.1.min(c.1), lo.2.min(c.2)),
                    (hi.0.max(c.0), hi.1.max(c.1), hi.2.max(c.2)),
                ),
            });
        }
    }
    out
}

#[cfg(test)]
#[path = "../../tests/tabletop.rs"]
mod tests;
