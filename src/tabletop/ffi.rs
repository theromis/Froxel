//! The C ABI of the tabletop core: `froxel_tt_*`, declared in
//! `visionos/FroxelTabletop/Sources/CFroxelTabletop/include/froxel_tabletop.h`.
//!
//! Rules every function keeps:
//! - The handle is opaque. `froxel_tt_new` checks the caller's ABI version
//!   and returns NULL on a mismatch; `froxel_tt_free` takes it back. A
//!   handle is used from one thread at a time.
//! - Functions return an `int32_t`: 0 or more is success (some carry a
//!   count or an outcome), a negative value is an `FX_ERR_*` code, and
//!   `froxel_tt_last_error` copies the message.
//! - A Rust panic never crosses the boundary: it is caught, reported as
//!   `FX_ERR_PANIC`, and the handle refuses every later call except
//!   `froxel_tt_last_error` and `froxel_tt_free`.
//! - Pointers handed out (`FxChunk`) stay valid until the next
//!   `froxel_tt_sync_meshes`, `froxel_tt_reset_meshes` or `froxel_tt_free`.
//! - Matrices are column-major `float[16]`, the layout of `simd_float4x4`.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use glam::{Mat4, Vec3};

use super::hands::{self, Chirality, HandReport, Skeleton, JOINT_COUNT};
use super::meshes::{Part, Vertex};
use super::placement::{Placement, Plane, Pose, Surface};
use super::{Mode, Preview, Tabletop};

/// 2: hand tracking (`FxHandSkeleton`, `FxHands`, `froxel_tt_hand_frame`,
/// `FX_OUTCOME_HANDS_ACTIVE`).
pub const ABI_VERSION: u32 = 2;

pub const FX_OK: i32 = 0;
pub const FX_ERR_NULL: i32 = -1;
pub const FX_ERR_VERSION: i32 = -2;
pub const FX_ERR_ARG: i32 = -3;
pub const FX_ERR_IO: i32 = -4;
pub const FX_ERR_STATE: i32 = -5;
pub const FX_ERR_PANIC: i32 = -6;
pub const FX_ERR_RANGE: i32 = -7;

pub const PINCH_BEGIN: u32 = 0;
pub const PINCH_MOVE: u32 = 1;
pub const PINCH_END: u32 = 2;
pub const PINCH_CANCEL: u32 = 3;

const MAGIC: u64 = 0x4652_4f58_454c_5454; // "FROXELTT"

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl FxVec3 {
    fn get(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxMat4 {
    pub m: [f32; 16],
}

impl FxMat4 {
    fn get(&self) -> Mat4 {
        Mat4::from_cols_array(&self.m)
    }

    fn of(m: Mat4) -> FxMat4 {
        FxMat4 {
            m: m.to_cols_array(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FxTarget {
    pub cell: [i32; 3],
    pub normal: [i32; 3],
    pub write: [i32; 3],
    pub ground: u8,
    pub inside: u8,
    pub reserved: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FxChunk {
    pub object: u32,
    pub key: [i32; 3],
    pub removed: u8,
    pub reserved: [u8; 3],
    pub vertices: *const Vertex,
    pub vertex_count: u32,
    pub indices: *const u32,
    pub index_count: u32,
    pub parts: *const Part,
    pub part_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxPlacement {
    pub at: [f32; 3],
    pub yaw: f32,
    pub focus: [f32; 3],
    pub cell_size: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxState {
    /// `room_from_cells`: the model root's transform.
    pub root: FxMat4,
    pub at: [f32; 3],
    pub yaw: f32,
    pub focus: [f32; 3],
    pub cell_size: f32,
    pub box_min: [i32; 3],
    pub box_max: [i32; 3],
    pub stage: i32,
    pub mode: i32,
    pub undo_count: u32,
    pub redo_count: u32,
    pub cell_count: u32,
    pub table_count: u32,
    pub active_slot: u8,
    pub locked: u8,
    pub stroking: u8,
    pub armed: u8,
    pub unsaved: u8,
    pub reserved: [u8; 3],
}

/// One hand's skeleton in one frame, as `ar_hand_anchor_t` gives it: the
/// anchor's room transform, each joint's anchor transform
/// (`ar_skeleton_joint_get_anchor_from_joint_transform`) in
/// `ar_hand_skeleton_joint_name_t` order, and the tracking flags.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FxHandSkeleton {
    pub origin_from_anchor: FxMat4,
    pub joints: [FxMat4; JOINT_COUNT],
    pub joint_tracked: [u8; JOINT_COUNT],
    pub tracked: u8,
    /// 0 left, 1 right.
    pub chirality: u8,
    pub reserved: [u8; 3],
}

/// What one hand shows and did in the last frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxHandReport {
    /// The cursor in room metres (valid when `tracked` and `has_cursor`).
    pub cursor: [f32; 3],
    /// Thumb tip to index tip, metres.
    pub gap: f32,
    /// The hover (or stroke) target, valid when `has_target`.
    pub target: FxTarget,
    pub tracked: u8,
    pub has_cursor: u8,
    pub has_target: u8,
    /// `FX_HAND_PHASE_*`.
    pub phase: u8,
    pub owner: u8,
    /// 1 when `outcome` is a pinch event this frame made.
    pub has_outcome: u8,
    pub reserved: [u8; 2],
    pub outcome: i32,
}

/// Both hands (index 0 left, 1 right) and the tracking state.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxHands {
    pub hand: [FxHandReport; 2],
    /// `FX_HANDS_*`.
    pub status: u32,
    /// 1 while system pinches are kept out of editing.
    pub claims_indirect: u8,
    pub reserved: [u8; 3],
}

impl FxTarget {
    fn of(p: Preview) -> FxTarget {
        FxTarget {
            cell: [p.cell.0, p.cell.1, p.cell.2],
            normal: [p.normal.0, p.normal.1, p.normal.2],
            write: [p.write.0, p.write.1, p.write.2],
            ground: u8::from(p.ground),
            inside: u8::from(p.inside),
            reserved: [0; 2],
        }
    }
}

impl FxHandReport {
    fn of(r: &HandReport) -> FxHandReport {
        let cursor = r.cursor.unwrap_or_default();
        FxHandReport {
            cursor: cursor.to_array(),
            gap: r.gap,
            target: r.target.map(FxTarget::of).unwrap_or_default(),
            tracked: u8::from(r.tracked),
            has_cursor: u8::from(r.cursor.is_some()),
            has_target: u8::from(r.target.is_some()),
            phase: r.phase as u8,
            owner: u8::from(r.owner),
            has_outcome: u8::from(r.outcome.is_some()),
            reserved: [0; 2],
            outcome: r.outcome.map_or(0, |o| o as i32),
        }
    }
}

fn hands_state(t: &Tabletop) -> FxHands {
    let h = t.hands();
    let reports = h.reports();
    FxHands {
        hand: [FxHandReport::of(&reports[0]), FxHandReport::of(&reports[1])],
        status: h.status as u32,
        claims_indirect: u8::from(h.claims_indirect()),
        reserved: [0; 3],
    }
}

fn skeleton_arg(s: &FxHandSkeleton) -> Result<Skeleton, (i32, String)> {
    let chirality = Chirality::from_code(u32::from(s.chirality))
        .ok_or((FX_ERR_RANGE, format!("no chirality {}", s.chirality)))?;
    let origin_from_anchor = s.origin_from_anchor.get();
    let joints: [Mat4; JOINT_COUNT] = std::array::from_fn(|i| s.joints[i].get());
    let mut joint_tracked: [bool; JOINT_COUNT] = std::array::from_fn(|i| s.joint_tracked[i] != 0);
    // A joint with a broken transform is not tracked; a broken anchor is
    // no hand at all.
    for (j, m) in joints.iter().enumerate() {
        if !m.is_finite() {
            joint_tracked[j] = false;
        }
    }
    Ok(Skeleton {
        chirality,
        tracked: s.tracked != 0 && origin_from_anchor.is_finite(),
        origin_from_anchor,
        joints,
        joint_tracked,
    })
}

/// The sizes the header asserts, by the numbers `froxel_tt_struct_size`
/// takes, so a shell can check its own layout at launch.
pub fn struct_size(which: u32) -> usize {
    match which {
        9 => std::mem::size_of::<FxHandSkeleton>(),
        10 => std::mem::size_of::<FxHandReport>(),
        11 => std::mem::size_of::<FxHands>(),
        1 => std::mem::size_of::<FxTarget>(),
        2 => std::mem::size_of::<Vertex>(),
        3 => std::mem::size_of::<Part>(),
        4 => std::mem::size_of::<FxChunk>(),
        5 => std::mem::size_of::<FxState>(),
        6 => std::mem::size_of::<FxPlacement>(),
        7 => std::mem::size_of::<FxMat4>(),
        8 => std::mem::size_of::<FxVec3>(),
        _ => 0,
    }
}

/// The opaque handle behind `FxTabletop *`.
pub struct Handle {
    magic: u64,
    table: Tabletop,
    error: String,
    poisoned: bool,
}

fn handle<'a>(ptr: *mut Handle) -> Result<&'a mut Handle, i32> {
    // SAFETY: the caller passes a pointer from `froxel_tt_new` that it has
    // not freed; NULL and a wrong magic number are refused.
    let handle = unsafe { ptr.as_mut() }.ok_or(FX_ERR_NULL)?;
    if handle.magic != MAGIC {
        return Err(FX_ERR_NULL);
    }
    Ok(handle)
}

/// Run `body` on a live handle: NULL, a poisoned handle and a panic become
/// error codes, and an `Err(message)` is stored for `froxel_tt_last_error`.
fn call(ptr: *mut Handle, body: impl FnOnce(&mut Handle) -> Result<i32, (i32, String)>) -> i32 {
    let handle = match handle(ptr) {
        Ok(handle) => handle,
        Err(code) => return code,
    };
    if handle.poisoned {
        return FX_ERR_STATE;
    }
    let result = catch_unwind(AssertUnwindSafe(|| body(&mut *handle)));
    match result {
        Ok(Ok(code)) => {
            handle.error.clear();
            code
        }
        Ok(Err((code, message))) => {
            handle.error = message;
            code
        }
        Err(panic) => {
            handle.poisoned = true;
            handle.error = match panic.downcast_ref::<&str>() {
                Some(text) => format!("panic: {text}"),
                None => match panic.downcast_ref::<String>() {
                    Some(text) => format!("panic: {text}"),
                    None => "panic".into(),
                },
            };
            FX_ERR_PANIC
        }
    }
}

fn path_arg(path: *const c_char) -> Result<PathBuf, (i32, String)> {
    if path.is_null() {
        return Err((FX_ERR_NULL, "path is NULL".into()));
    }
    // SAFETY: a NUL-terminated string the caller keeps alive for the call.
    let text = unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|_| (FX_ERR_ARG, "path is not UTF-8".to_owned()))?;
    if text.is_empty() {
        return Err((FX_ERR_ARG, "path is empty".into()));
    }
    Ok(PathBuf::from(text))
}

fn mat_arg(m: *const FxMat4) -> Result<Mat4, (i32, String)> {
    // SAFETY: a matrix the caller keeps alive for the call, or NULL.
    let m = unsafe { m.as_ref() }.ok_or((FX_ERR_NULL, "matrix is NULL".to_owned()))?;
    let m = m.get();
    if !m.is_finite() {
        return Err((FX_ERR_ARG, "matrix is not finite".into()));
    }
    Ok(m)
}

fn ray_arg(origin: FxVec3, dir: FxVec3) -> Result<(Vec3, Vec3), (i32, String)> {
    let (origin, dir) = (origin.get(), dir.get());
    if !origin.is_finite() || !dir.is_finite() || dir.length_squared() < 1e-12 {
        return Err((FX_ERR_ARG, "ray is not finite or has no direction".into()));
    }
    Ok((origin, dir.normalize()))
}

fn flag(ok: bool) -> Result<i32, (i32, String)> {
    Ok(i32::from(ok))
}

// --- Lifetime ----------------------------------------------------------------

#[no_mangle]
pub extern "C" fn froxel_tt_abi_version() -> u32 {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn froxel_tt_struct_size(which: u32) -> usize {
    struct_size(which)
}

/// A new blank document, or NULL when `abi_version` is not this library's.
#[no_mangle]
pub extern "C" fn froxel_tt_new(abi_version: u32) -> *mut Handle {
    if abi_version != ABI_VERSION {
        return std::ptr::null_mut();
    }
    match catch_unwind(Tabletop::new) {
        Ok(table) => Box::into_raw(Box::new(Handle {
            magic: MAGIC,
            table,
            error: String::new(),
            poisoned: false,
        })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `ptr` is NULL or a handle from `froxel_tt_new` not yet freed.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_free(ptr: *mut Handle) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: see above; the magic is cleared so a second free is refused.
    let mut boxed = unsafe { Box::from_raw(ptr) };
    if boxed.magic != MAGIC {
        // Not ours, or freed already: leak rather than free twice.
        std::mem::forget(boxed);
        return;
    }
    boxed.magic = 0;
    let _ = catch_unwind(AssertUnwindSafe(move || drop(boxed)));
}

/// Copy the last error message, NUL-terminated and cut to `capacity`.
/// Returns its full length in bytes, without the NUL.
#[no_mangle]
pub extern "C" fn froxel_tt_last_error(
    ptr: *mut Handle,
    buffer: *mut c_char,
    capacity: usize,
) -> i32 {
    let handle = match handle(ptr) {
        Ok(handle) => handle,
        Err(code) => return code,
    };
    let bytes = handle.error.as_bytes();
    if !buffer.is_null() && capacity > 0 {
        let n = bytes.len().min(capacity - 1);
        // SAFETY: the caller owns `capacity` bytes at `buffer`.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.cast::<u8>(), n);
            *buffer.add(n) = 0;
        }
    }
    bytes.len().min(i32::MAX as usize) as i32
}

#[no_mangle]
pub extern "C" fn froxel_tt_state(ptr: *mut Handle, out: *mut FxState) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxState` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "state is NULL".to_owned()))?;
        let t = &mut h.table;
        let p = t.placement();
        let b = t.build_box();
        let (undo, redo) = t.history();
        *out = FxState {
            root: FxMat4::of(t.room_from_cells()),
            at: p.pose.at.to_array(),
            yaw: p.pose.yaw,
            focus: p.focus.to_array(),
            cell_size: p.cell,
            box_min: [b.min.0, b.min.1, b.min.2],
            box_max: [b.max.0, b.max.1, b.max.2],
            stage: t.stage() as i32,
            mode: t.mode as i32,
            undo_count: undo as u32,
            redo_count: redo as u32,
            cell_count: t.cell_count() as u32,
            table_count: t.table_count() as u32,
            active_slot: t.session.active_slot,
            locked: u8::from(t.locked),
            stroking: u8::from(t.stroking()),
            armed: u8::from(t.armed()),
            unsaved: u8::from(t.has_unsaved_changes()),
            reserved: [0; 3],
        };
        Ok(FX_OK)
    })
}

// --- Placement ---------------------------------------------------------------

#[no_mangle]
pub extern "C" fn froxel_tt_set_head(ptr: *mut Handle, room_from_head: *const FxMat4) -> i32 {
    call(ptr, |h| {
        h.table.set_head(mat_arg(room_from_head)?);
        Ok(FX_OK)
    })
}

/// A plane added or updated: `room_from_plane` is ARKit's extent frame
/// (`originFromAnchorTransform · anchorFromExtentTransform`), `width` and
/// `depth` the extent's width and height. Returns its verdict: 0 table,
/// 1 not horizontal, 2 not a table, 3 too small, 4 wrong height.
#[no_mangle]
pub extern "C" fn froxel_tt_update_plane(
    ptr: *mut Handle,
    id: u64,
    room_from_plane: *const FxMat4,
    width: f32,
    depth: f32,
    surface: u32,
) -> i32 {
    call(ptr, |h| {
        let room_from_plane = mat_arg(room_from_plane)?;
        if !(width.is_finite() && depth.is_finite()) {
            return Err((FX_ERR_ARG, "extent is not finite".into()));
        }
        let verdict = h.table.update_plane(Plane::from_extent_frame(
            id,
            room_from_plane,
            width,
            depth,
            Surface::from_code(surface),
        ));
        Ok(verdict as i32)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_remove_plane(ptr: *mut Handle, id: u64) -> i32 {
    call(ptr, |h| {
        h.table.remove_plane(id);
        Ok(FX_OK)
    })
}

/// Aim the candidate along a room ray. Returns 1 when it moved.
#[no_mangle]
pub extern "C" fn froxel_tt_aim_candidate(ptr: *mut Handle, origin: FxVec3, dir: FxVec3) -> i32 {
    call(ptr, |h| {
        let (origin, dir) = ray_arg(origin, dir)?;
        flag(h.table.aim_candidate(origin, dir))
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_place_manually(ptr: *mut Handle, room_from_head: *const FxMat4) -> i32 {
    call(ptr, |h| {
        let head = mat_arg(room_from_head)?;
        flag(h.table.place_manually(head))
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_turn(ptr: *mut Handle, steps: i32) -> i32 {
    call(ptr, |h| flag(h.table.turn(steps)))
}

#[no_mangle]
pub extern "C" fn froxel_tt_set_cell_size(ptr: *mut Handle, metres: f32) -> i32 {
    call(ptr, |h| flag(h.table.set_cell_size(metres)))
}

#[no_mangle]
pub extern "C" fn froxel_tt_confirm(ptr: *mut Handle) -> i32 {
    call(ptr, |h| flag(h.table.confirm()))
}

#[no_mangle]
pub extern "C" fn froxel_tt_unplace(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.unplace();
        Ok(FX_OK)
    })
}

/// The world anchor's transform (NULL keeps the last one) and tracking.
#[no_mangle]
pub extern "C" fn froxel_tt_update_anchor(
    ptr: *mut Handle,
    room_from_anchor: *const FxMat4,
    tracked: u8,
) -> i32 {
    call(ptr, |h| {
        let pose = if room_from_anchor.is_null() {
            None
        } else {
            Some(mat_arg(room_from_anchor)?)
        };
        h.table.update_anchor(pose, tracked != 0);
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_set_tracking(ptr: *mut Handle, tracked: u8) -> i32 {
    call(ptr, |h| {
        h.table.set_tracking(tracked != 0);
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_placement(ptr: *mut Handle, out: *mut FxPlacement) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxPlacement` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "placement is NULL".to_owned()))?;
        let p = h.table.placement();
        *out = FxPlacement {
            at: p.pose.at.to_array(),
            yaw: p.pose.yaw,
            focus: p.focus.to_array(),
            cell_size: p.cell,
        };
        Ok(FX_OK)
    })
}

/// The pose the shell creates its world anchor at: the placement's point
/// and heading, upright.
#[no_mangle]
pub extern "C" fn froxel_tt_anchor_pose(ptr: *mut Handle, out: *mut FxMat4) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxMat4` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "matrix is NULL".to_owned()))?;
        *out = FxMat4::of(h.table.placement().pose.matrix());
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_restore_placement(ptr: *mut Handle, record: *const FxPlacement) -> i32 {
    call(ptr, |h| {
        // SAFETY: a record the caller keeps alive for the call, or NULL.
        let r = unsafe { record.as_ref() }.ok_or((FX_ERR_NULL, "placement is NULL".to_owned()))?;
        let ok = h.table.restore_placement(Placement {
            pose: Pose {
                at: Vec3::from_array(r.at),
                yaw: r.yaw,
            },
            cell: r.cell_size,
            focus: Vec3::from_array(r.focus),
        });
        if ok {
            Ok(FX_OK)
        } else {
            Err((FX_ERR_ARG, "placement is not finite".into()))
        }
    })
}

// --- Editing -----------------------------------------------------------------

/// 0 Add, 1 Paint, 2 Erase.
#[no_mangle]
pub extern "C" fn froxel_tt_set_mode(ptr: *mut Handle, mode: u32) -> i32 {
    call(ptr, |h| {
        let mode = Mode::from_code(mode).ok_or((FX_ERR_RANGE, format!("no mode {mode}")))?;
        h.table.set_mode(mode);
        Ok(FX_OK)
    })
}

/// The palette slot Add and Paint write, 1 to 255.
#[no_mangle]
pub extern "C" fn froxel_tt_set_slot(ptr: *mut Handle, slot: u32) -> i32 {
    call(ptr, |h| {
        let slot = u8::try_from(slot)
            .ok()
            .filter(|s| *s != 0)
            .ok_or((FX_ERR_RANGE, format!("slot {slot} is not 1 to 255")))?;
        flag(h.table.set_slot(slot))
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_set_locked(ptr: *mut Handle, locked: u8) -> i32 {
    call(ptr, |h| {
        h.table.locked = locked != 0;
        if h.table.locked {
            h.table.cancel_all();
        }
        Ok(FX_OK)
    })
}

/// The target of a room ray. Returns 1 with `out` filled, 0 when the ray
/// hits nothing editable (or the model is not placed).
#[no_mangle]
pub extern "C" fn froxel_tt_preview(
    ptr: *mut Handle,
    origin: FxVec3,
    dir: FxVec3,
    out: *mut FxTarget,
) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxTarget` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "target is NULL".to_owned()))?;
        let (origin, dir) = ray_arg(origin, dir)?;
        match h.table.preview(origin, dir) {
            Some(p) => {
                *out = FxTarget {
                    cell: [p.cell.0, p.cell.1, p.cell.2],
                    normal: [p.normal.0, p.normal.1, p.normal.2],
                    write: [p.write.0, p.write.1, p.write.2],
                    ground: u8::from(p.ground),
                    inside: u8::from(p.inside),
                    reserved: [0; 2],
                };
                Ok(1)
            }
            None => {
                *out = FxTarget::default();
                Ok(0)
            }
        }
    })
}

/// One pinch event: `phase` 0 begin, 1 move, 2 end, 3 cancel. `hand`
/// tells hands apart, `time` is seconds, `speed` the hand's speed in m/s
/// at a begin (0 when unknown). Returns the outcome (`FX_OUTCOME_*`).
#[no_mangle]
pub extern "C" fn froxel_tt_pinch(
    ptr: *mut Handle,
    phase: u32,
    hand: u32,
    time: f64,
    origin: FxVec3,
    dir: FxVec3,
    speed: f32,
) -> i32 {
    call(ptr, |h| {
        if phase == PINCH_CANCEL {
            return Ok(h.table.pinch_cancel(hand) as i32);
        }
        if !time.is_finite() {
            return Err((FX_ERR_ARG, "time is not finite".into()));
        }
        let (origin, dir) = ray_arg(origin, dir)?;
        let outcome = match phase {
            PINCH_BEGIN => h.table.pinch_begin(
                hand,
                time,
                origin,
                dir,
                if speed.is_finite() { speed } else { 0.0 },
            ),
            PINCH_MOVE => h.table.pinch_move(hand, time, origin, dir),
            PINCH_END => h.table.pinch_end(hand, time, origin, dir),
            _ => return Err((FX_ERR_RANGE, format!("no pinch phase {phase}"))),
        };
        Ok(outcome as i32)
    })
}

// --- Hands ---------------------------------------------------------------------

/// The shell's hand tracking state (`FX_HANDS_*`): off, requesting,
/// running, denied, unsupported or stopped. Anything but running cancels a
/// hand stroke and forgets the hands.
#[no_mangle]
pub extern "C" fn froxel_tt_set_hand_tracking(ptr: *mut Handle, status: u32) -> i32 {
    call(ptr, |h| {
        let status = hands::Status::from_code(status)
            .ok_or((FX_ERR_RANGE, format!("no hand tracking status {status}")))?;
        h.table.set_hand_status(status);
        Ok(FX_OK)
    })
}

/// One frame of hand tracking: `count` skeletons (at most one per hand; a
/// missing hand is untracked, `hands` may be NULL when `count` is 0) at
/// `time` seconds, on the clock of `froxel_tt_pinch`. Fills `out` (or
/// not, when NULL) with both hands' cursors, targets and pinch events.
#[no_mangle]
pub extern "C" fn froxel_tt_hand_frame(
    ptr: *mut Handle,
    time: f64,
    hands: *const FxHandSkeleton,
    count: u32,
    out: *mut FxHands,
) -> i32 {
    call(ptr, |h| {
        if !time.is_finite() {
            return Err((FX_ERR_ARG, "time is not finite".into()));
        }
        if count > 2 {
            return Err((FX_ERR_RANGE, format!("{count} hands")));
        }
        let given: &[FxHandSkeleton] = if count == 0 {
            &[]
        } else if hands.is_null() {
            return Err((FX_ERR_NULL, "hands is NULL".into()));
        } else {
            // SAFETY: the caller owns `count` skeletons at `hands`.
            unsafe { std::slice::from_raw_parts(hands, count as usize) }
        };
        let mut skeletons = Vec::with_capacity(given.len());
        for s in given {
            let s = skeleton_arg(s)?;
            if skeletons
                .iter()
                .any(|o: &Skeleton| o.chirality == s.chirality)
            {
                return Err((FX_ERR_ARG, "two skeletons for one hand".into()));
            }
            skeletons.push(s);
        }
        h.table.hand_frame(time, &skeletons);
        // SAFETY: the caller owns an `FxHands` at `out`, or passes NULL.
        if let Some(out) = unsafe { out.as_mut() } {
            *out = hands_state(&h.table);
        }
        Ok(FX_OK)
    })
}

/// The hands as the last frame left them.
#[no_mangle]
pub extern "C" fn froxel_tt_hands(ptr: *mut Handle, out: *mut FxHands) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxHands` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "hands is NULL".to_owned()))?;
        *out = hands_state(&h.table);
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_undo(ptr: *mut Handle) -> i32 {
    call(ptr, |h| flag(h.table.undo()))
}

#[no_mangle]
pub extern "C" fn froxel_tt_redo(ptr: *mut Handle) -> i32 {
    call(ptr, |h| flag(h.table.redo()))
}

/// Copy the 256 palette entries as RGBA bytes into `out` (1024 bytes).
#[no_mangle]
pub extern "C" fn froxel_tt_palette(ptr: *mut Handle, out: *mut u8, capacity: usize) -> i32 {
    call(ptr, |h| {
        if out.is_null() {
            return Err((FX_ERR_NULL, "palette buffer is NULL".into()));
        }
        if capacity < 1024 {
            return Err((FX_ERR_RANGE, "palette buffer needs 1024 bytes".into()));
        }
        // SAFETY: the caller owns `capacity` (at least 1024) bytes at `out`.
        let dst = unsafe { std::slice::from_raw_parts_mut(out, 1024) };
        for (slot, rgba) in h.table.session.palette.iter().enumerate() {
            dst[slot * 4..slot * 4 + 4].copy_from_slice(rgba);
        }
        Ok(256)
    })
}

// --- Files and recovery --------------------------------------------------------

#[no_mangle]
pub extern "C" fn froxel_tt_new_document(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.new_document();
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_open(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        h.table.open(&path).map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_save(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        h.table.save(&path).map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

/// Keep recovery copies in the folder `path`. Returns how many copies an
/// earlier run left to offer.
#[no_mangle]
pub extern "C" fn froxel_tt_start_recovery(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        Ok(h.table.start_recovery(path).min(i32::MAX as usize) as i32)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_recover(ptr: *mut Handle, index: u32) -> i32 {
    call(ptr, |h| {
        h.table
            .recover(index as usize)
            .map_err(|e| (FX_ERR_STATE, e))?;
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_keep_recovery(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.keep_recovery();
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_tick(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.tick().map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

#[no_mangle]
pub extern "C" fn froxel_tt_flush(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.flush().map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

// --- Meshes --------------------------------------------------------------------

/// Rebuild the chunks that changed since the last call. Returns how many;
/// read each with `froxel_tt_chunk`.
#[no_mangle]
pub extern "C" fn froxel_tt_sync_meshes(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        Ok(h.table.sync_meshes().len().min(i32::MAX as usize) as i32)
    })
}

/// Chunk `index` of the last sync. Its pointers stay valid until the next
/// sync, reset or free.
#[no_mangle]
pub extern "C" fn froxel_tt_chunk(ptr: *mut Handle, index: u32, out: *mut FxChunk) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxChunk` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "chunk is NULL".to_owned()))?;
        let chunk = h
            .table
            .synced()
            .get(index as usize)
            .ok_or((FX_ERR_RANGE, format!("no chunk {index}")))?;
        *out = FxChunk {
            object: chunk.object,
            key: [chunk.key.0, chunk.key.1, chunk.key.2],
            removed: u8::from(chunk.removed),
            reserved: [0; 3],
            vertices: chunk.vertices.as_ptr(),
            vertex_count: chunk.vertices.len() as u32,
            indices: chunk.indices.as_ptr(),
            index_count: chunk.indices.len() as u32,
            parts: chunk.parts.as_ptr(),
            part_count: chunk.parts.len() as u32,
        };
        Ok(FX_OK)
    })
}

/// Forget the chunks the shell holds; the next sync sends all of them.
#[no_mangle]
pub extern "C" fn froxel_tt_reset_meshes(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.reset_meshes();
        Ok(FX_OK)
    })
}
