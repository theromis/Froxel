//! Where the model stands in the room, and the room-to-cell maps.
//!
//! The room is the visionOS world (ARKit's origin): metres, +Y up,
//! right-handed. Froxel cells are +Z up. The model's root is
//!
//! `room_from_cells = anchor · R_y(yaw) · S(cell) · B · T(-focus)`
//!
//! where `anchor` is the table point (a world anchor once confirmed), `cell`
//! the edge of one cell in metres, `B` the glTF export's axis map
//! `(x, y, z) → (x, z, −y)`, and `focus` the cell-space point that sits on the
//! anchor (the middle of the build box's floor). The scale is uniform, so the
//! editor's voxel-stepping raycast and its face normals hold in the room.

use glam::{Mat4, Vec3};

/// Inclusive world-cell minimum and maximum.
pub type CellBounds = ((i32, i32, i32), (i32, i32, i32));

/// The edges of a cell the person can choose, in metres. 2 cm is the default.
pub const CELL_SIZES: [f32; 3] = [0.01, 0.02, 0.04];
pub const DEFAULT_CELL: f32 = 0.02;
/// The cell edges a two-hand scale may reach, in metres: from a 5 mm cell
/// (fine work on a small model) to an 8 cm one (a big model seen up close).
pub const MIN_CELL: f32 = 0.005;
pub const MAX_CELL: f32 = 0.08;
/// Yaw snaps of the placement handle.
pub const YAW_STEP_DEGREES: f32 = 15.0;

/// A table candidate must be at least this wide and deep, in metres.
pub const MIN_TABLE_EXTENT: f32 = 0.3;
/// How far below the head a table top may be, in metres.
pub const TABLE_BELOW_HEAD: (f32, f32) = (0.5, 1.2);
/// A horizontal plane's up axis may lean this far from the room's up.
pub const MAX_TILT_DEGREES: f32 = 10.0;

/// Manual placement (simulator, or world sensing denied): this far ahead
/// of the head, and this far below the eyes.
pub const MANUAL_AHEAD: f32 = 0.5;
pub const MANUAL_BELOW: f32 = 0.45;

/// ARKit's plane classifications that matter here (the C ABI's numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Unknown = 0,
    Table = 1,
    Floor = 2,
    Other = 3,
}

impl Surface {
    pub fn from_code(code: u32) -> Surface {
        match code {
            1 => Surface::Table,
            2 => Surface::Floor,
            3 => Surface::Other,
            _ => Surface::Unknown,
        }
    }
}

/// Why a detected plane is or is not offered as a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaneVerdict {
    Table = 0,
    NotHorizontal = 1,
    NotTable = 2,
    TooSmall = 3,
    WrongHeight = 4,
}

/// A detected plane, as ARKit reports it: `room_from_plane` has the plane's
/// normal on its local +Y, and `extent` is its width (local X) and depth
/// (local Z) in metres.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub id: u64,
    pub room_from_plane: Mat4,
    pub extent: [f32; 2],
    pub surface: Surface,
}

impl Plane {
    /// A plane from ARKit's extent frame (`originFromAnchorTransform ·
    /// anchorFromExtentTransform`), its `width` along the frame's X and its
    /// `height` along the frame's other in-plane axis. Which of the frame's
    /// Y and Z is the normal is not assumed: the one nearer the room's up
    /// (or down) is, and the frame is turned so the normal is +Y and points
    /// up, as [`judge_plane`] and [`hit_plane`] expect.
    pub fn from_extent_frame(
        id: u64,
        room_from_extent: Mat4,
        width: f32,
        height: f32,
        surface: Surface,
    ) -> Plane {
        let x = room_from_extent.x_axis.truncate();
        let y = room_from_extent.y_axis.truncate();
        let z = room_from_extent.z_axis.truncate();
        let origin = room_from_extent.w_axis;
        let mut normal = if y.normalize_or_zero().dot(Vec3::Y).abs()
            >= z.normalize_or_zero().dot(Vec3::Y).abs()
        {
            y
        } else {
            z
        };
        let mut x = x.normalize_or_zero();
        if normal.dot(Vec3::Y) < 0.0 {
            normal = -normal;
            x = -x;
        }
        let normal = normal.normalize_or_zero();
        // Right-handed: x × y = z, so z = x × normal.
        let depth = x.cross(normal).normalize_or_zero();
        Plane {
            id,
            room_from_plane: Mat4::from_cols(
                x.extend(0.0),
                normal.extend(0.0),
                depth.extend(0.0),
                origin,
            ),
            extent: [width, height],
            surface,
        }
    }
}

/// Whether `plane` is a table to build on. `head` is the device position
/// when known; without it the height rule is skipped.
pub fn judge_plane(plane: &Plane, head: Option<Vec3>) -> PlaneVerdict {
    let up = plane
        .room_from_plane
        .transform_vector3(Vec3::Y)
        .normalize_or_zero();
    if up.dot(Vec3::Y) < MAX_TILT_DEGREES.to_radians().cos() {
        return PlaneVerdict::NotHorizontal;
    }
    if plane.surface != Surface::Table {
        return PlaneVerdict::NotTable;
    }
    if plane.extent[0] < MIN_TABLE_EXTENT || plane.extent[1] < MIN_TABLE_EXTENT {
        return PlaneVerdict::TooSmall;
    }
    if let Some(head) = head {
        let below = head.y - plane.room_from_plane.w_axis.y;
        if below < TABLE_BELOW_HEAD.0 || below > TABLE_BELOW_HEAD.1 {
            return PlaneVerdict::WrongHeight;
        }
    }
    PlaneVerdict::Table
}

/// Where a room ray meets a plane inside its extent, in room space.
pub fn hit_plane(plane: &Plane, origin: Vec3, dir: Vec3) -> Option<Vec3> {
    let plane_from_room = plane.room_from_plane.inverse();
    let o = plane_from_room.transform_point3(origin);
    let d = plane_from_room.transform_vector3(dir);
    if d.y.abs() < 1e-6 {
        return None;
    }
    let t = -o.y / d.y;
    if t <= 0.0 {
        return None;
    }
    let p = o + d * t;
    if p.x.abs() > plane.extent[0] * 0.5 || p.z.abs() > plane.extent[1] * 0.5 {
        return None;
    }
    Some(plane.room_from_plane.transform_point3(p))
}

/// Where a room ray meets the horizontal plane at height `y`.
pub fn hit_height(y: f32, origin: Vec3, dir: Vec3) -> Option<Vec3> {
    if dir.y.abs() < 1e-6 {
        return None;
    }
    let t = (y - origin.y) / dir.y;
    (t > 0.0).then(|| origin + dir * t)
}

/// The cell-to-room axis map of glTF export: `(x, y, z) → (x, z, −y)`.
pub fn axis_map() -> Mat4 {
    Mat4::from_cols(
        glam::Vec4::new(1.0, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, -1.0, 0.0),
        glam::Vec4::new(0.0, 1.0, 0.0, 0.0),
        glam::Vec4::W,
    )
}

/// A pose on a table: a point and a turn about up. The pose's rotation is
/// only the yaw, so the model always stands upright whatever the anchor's
/// small tilt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: Vec3,
    pub yaw: f32,
}

impl Pose {
    /// The anchor transform of this pose: a world anchor is created at it.
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_translation(self.at) * Mat4::from_rotation_y(self.yaw)
    }

    /// A pose from an anchor transform: its position and its heading about
    /// up, so a slightly tilted anchor still stands the model upright.
    pub fn from_matrix(m: Mat4) -> Pose {
        let forward = m.transform_vector3(Vec3::Z);
        let yaw = if forward.x.abs() + forward.z.abs() < 1e-6 {
            0.0
        } else {
            forward.x.atan2(forward.z)
        };
        Pose {
            at: m.w_axis.truncate(),
            yaw,
        }
    }
}

/// The yaw that turns the model's front (Froxel −Y, the room's +Z after the
/// axis map) toward `head` from `at`, snapped to [`YAW_STEP_DEGREES`].
pub fn facing_yaw(at: Vec3, head: Vec3) -> f32 {
    let to = head - at;
    if to.x.abs() + to.z.abs() < 1e-6 {
        return 0.0;
    }
    snap_yaw(to.x.atan2(to.z))
}

pub fn snap_yaw(yaw: f32) -> f32 {
    let step = YAW_STEP_DEGREES.to_radians();
    let snapped = (yaw / step).round() * step;
    // Keep it in (−π, π] so equal turns compare equal.
    let full = std::f32::consts::TAU;
    let wrapped = snapped.rem_euclid(full);
    if wrapped > std::f32::consts::PI + 1e-4 {
        wrapped - full
    } else {
        wrapped
    }
}

/// The manual placement in front of a head: [`MANUAL_AHEAD`] ahead on the
/// level, [`MANUAL_BELOW`] below the eyes, facing the person.
pub fn manual_pose(room_from_head: Mat4) -> Pose {
    let eye = room_from_head.w_axis.truncate();
    // A head looks down its −Z.
    let look = room_from_head.transform_vector3(-Vec3::Z);
    let level = Vec3::new(look.x, 0.0, look.z);
    let ahead = if level.length_squared() < 1e-8 {
        -Vec3::Z
    } else {
        level.normalize()
    };
    let at = eye + ahead * MANUAL_AHEAD - Vec3::Y * MANUAL_BELOW;
    Pose {
        at,
        yaw: facing_yaw(at, eye),
    }
}

/// The nearest offered cell size to `metres`.
pub fn snap_cell(metres: f32) -> f32 {
    let mut best = DEFAULT_CELL;
    for size in CELL_SIZES {
        if (size - metres).abs() < (best - metres).abs() {
            best = size;
        }
    }
    best
}

/// A cell edge kept within [`MIN_CELL`] and [`MAX_CELL`] (the two-hand scale
/// and a restored record); not finite is the default.
pub fn clamp_cell(metres: f32) -> f32 {
    if metres.is_finite() {
        metres.clamp(MIN_CELL, MAX_CELL)
    } else {
        DEFAULT_CELL
    }
}

/// The model's placement: the anchor pose, the cell size, and which cell
/// point sits on the anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub pose: Pose,
    pub cell: f32,
    pub focus: Vec3,
}

impl Placement {
    pub fn room_from_cells(&self) -> Mat4 {
        self.pose.matrix()
            * Mat4::from_scale(Vec3::splat(self.cell))
            * axis_map()
            * Mat4::from_translation(-self.focus)
    }

    pub fn cells_from_room(&self) -> Mat4 {
        self.room_from_cells().inverse()
    }

    /// A room ray in cell space: the direction stays unit length.
    pub fn ray_to_cells(&self, origin: Vec3, dir: Vec3) -> Option<(Vec3, Vec3)> {
        let map = self.cells_from_room();
        let dir = map.transform_vector3(dir).normalize_or_zero();
        if dir == Vec3::ZERO || !origin.is_finite() || !dir.is_finite() {
            return None;
        }
        Some((map.transform_point3(origin), dir))
    }
}

/// The box edits are allowed in, in world cells: `min` inclusive, `max`
/// exclusive. It stands on z = 0, so nothing is built into the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildBox {
    pub min: (i32, i32, i32),
    pub max: (i32, i32, i32),
}

impl BuildBox {
    /// A box `footprint` cells square and `height` tall, centred on the
    /// cell column under `centre`.
    pub fn around(centre: (i32, i32), footprint: i32, height: i32) -> BuildBox {
        let half = footprint / 2;
        BuildBox {
            min: (centre.0 - half, centre.1 - half, 0),
            max: (
                centre.0 - half + footprint,
                centre.1 - half + footprint,
                height,
            ),
        }
    }

    pub fn contains(&self, cell: (i32, i32, i32)) -> bool {
        (self.min.0..self.max.0).contains(&cell.0)
            && (self.min.1..self.max.1).contains(&cell.1)
            && (self.min.2..self.max.2).contains(&cell.2)
    }

    /// The cell-space point at the middle of the box's floor.
    pub fn focus(&self) -> Vec3 {
        Vec3::new(
            (self.min.0 + self.max.0) as f32 * 0.5,
            (self.min.1 + self.max.1) as f32 * 0.5,
            self.min.2 as f32,
        )
    }

    /// The smallest box of `footprint` and `height` that holds `bounds` (or
    /// is centred on the origin for an empty document), grown to fit.
    pub fn fitting(bounds: Option<CellBounds>, footprint: i32, height: i32) -> BuildBox {
        let Some((lo, hi)) = bounds else {
            return BuildBox::around((0, 0), footprint, height);
        };
        let centre = ((lo.0 + hi.0).div_euclid(2), (lo.1 + hi.1).div_euclid(2));
        let side = footprint.max(hi.0 - lo.0 + 3).max(hi.1 - lo.1 + 3);
        let mut b = BuildBox::around(centre, side, height.max(hi.2 + 3));
        // A model that already dips below z = 0 keeps its cells editable.
        b.min.2 = b.min.2.min(lo.2);
        b
    }
}
