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

use super::dock;
use super::hands::{self, Chirality, HandReport, Skeleton, JOINT_COUNT};
use super::library;
use super::meshes::{Part, Vertex};
use super::placement::{Placement, Plane, Pose, Surface};
use super::{Mode, Preview, Tabletop};

/// 2: hand tracking (`FxHandSkeleton`, `FxHands`, `froxel_tt_hand_frame`,
/// `FX_OUTCOME_HANDS_ACTIVE`).
/// 3: the model library, two-hand grab (`FX_OUTCOME_GRABBED`, `_MOVED`,
/// `FxState.placement_epoch`), brush size and mirror, the hand dock
/// (`FxDock`), saving without replacing (`froxel_tt_save_in`), USDZ export,
/// and the brush extent in `FxTarget`.
/// 4: system pinches by spatial event id (`froxel_tt_spatial_pinch`) and
/// the shell's texts in the catalogs' languages (`froxel_tt_set_language`,
/// `froxel_tt_outcome_text`, `froxel_tt_hands_note`, `froxel_tt_file_text`).
pub const ABI_VERSION: u32 = 4;

/// `froxel_tt_file_text` kinds.
pub const FX_FILE_SAVED: u32 = 0;
pub const FX_FILE_OPENED: u32 = 1;

/// Items an `FxDock` holds at most.
pub const DOCK_ITEMS: usize = 12;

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
    /// The brush's cells, inclusive, clipped to the build box.
    pub brush_min: [i32; 3],
    pub brush_max: [i32; 3],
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
    /// Two pinches hold the model.
    pub grabbing: u8,
    /// The brush edge, cells.
    pub brush_size: u8,
    /// `FX_MIRROR_*`: off, across X, across Y.
    pub mirror: u8,
    /// The mirror plane's coordinate along its axis, world cells.
    pub mirror_at: f32,
    /// Bumped when a grab or a library model changed the placement: move
    /// the world anchor to `froxel_tt_anchor_pose` and keep the new record.
    pub placement_epoch: u32,
}

/// One item of the hand dock, in room metres.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxDockItem {
    pub centre: [f32; 3],
    /// The swatch's colour (RGBA bytes); zero for the other kinds.
    pub rgba: [u8; 4],
    /// `FX_DOCK_*`.
    pub kind: u8,
    /// The palette slot of a swatch.
    pub slot: u8,
    pub active: u8,
    pub hovered: u8,
    pub disabled: u8,
    pub reserved: [u8; 3],
}

/// The dock beside a hand ([`dock`]).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxDock {
    /// Room transform: origin at the dock's centre, +Z toward the eyes.
    pub frame: FxMat4,
    pub items: [FxDockItem; DOCK_ITEMS],
    pub count: u32,
    pub shown: u8,
    /// `FX_HAND_*` of the hand that carries it.
    pub hand: u8,
    pub item_radius_mm: u8,
    pub reserved: u8,
}

impl Default for FxMat4 {
    fn default() -> Self {
        FxMat4::of(Mat4::IDENTITY)
    }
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
    /// The dock item the cursor is on, plus one (0: none).
    pub docked: u8,
    pub reserved: u8,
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
    /// 1 while both hands hold the model.
    pub grabbing: u8,
    pub reserved: [u8; 2],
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
            brush_min: [p.brush_min.0, p.brush_min.1, p.brush_min.2],
            brush_max: [p.brush_max.0, p.brush_max.1, p.brush_max.2],
        }
    }
}

fn dock_state(t: &Tabletop) -> FxDock {
    let d = t.dock();
    let mut out = FxDock {
        frame: FxMat4::of(d.frame),
        shown: u8::from(d.hand.is_some()),
        hand: d.hand.map_or(0, |h| h as u8),
        item_radius_mm: (dock::ITEM_RADIUS * 1000.0).round() as u8,
        ..FxDock::default()
    };
    for (n, item) in d.items.iter().take(DOCK_ITEMS).enumerate() {
        let slot = match item.action {
            dock::Action::Slot(s) => s,
            _ => 0,
        };
        out.items[n] = FxDockItem {
            centre: item.centre.to_array(),
            rgba: if slot != 0 {
                t.session.palette[slot as usize]
            } else {
                [0; 4]
            },
            kind: item.action.kind(),
            slot,
            active: u8::from(item.active),
            hovered: u8::from(d.hovered == Some(n)),
            disabled: u8::from(item.disabled),
            reserved: [0; 3],
        };
        out.count = n as u32 + 1;
    }
    out
}

/// Copy `text` NUL-terminated into `buffer` (cut to `capacity`, never
/// inside a UTF-8 character); the full length in bytes, without the NUL.
fn copy_text(text: &str, buffer: *mut c_char, capacity: usize) -> i32 {
    let bytes = text.as_bytes();
    if !buffer.is_null() && capacity > 0 {
        let mut n = bytes.len().min(capacity - 1);
        // A cut never splits a UTF-8 character.
        while !text.is_char_boundary(n) {
            n -= 1;
        }
        // SAFETY: the caller owns `capacity` bytes at `buffer`.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.cast::<u8>(), n);
            *buffer.add(n) = 0;
        }
    }
    bytes.len().min(i32::MAX as usize) as i32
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
            docked: r.docked.map_or(0, |n| (n + 1).min(255) as u8),
            reserved: 0,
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
        grabbing: u8::from(t.grab().is_some_and(|g| g.holds(hands::LEFT_ID))),
        reserved: [0; 2],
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
        12 => std::mem::size_of::<FxDock>(),
        13 => std::mem::size_of::<FxDockItem>(),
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
    // SAFETY: see above; ownership transfers back exactly once.
    let mut boxed = unsafe { Box::from_raw(ptr) };
    if boxed.magic != MAGIC {
        // Unexpected tag. A dangling pointer cannot be checked here.
        std::mem::forget(boxed);
        return;
    }
    boxed.magic = 0;
    let _ = catch_unwind(AssertUnwindSafe(move || drop(boxed)));
}

/// Copy the last error message, NUL-terminated and cut to `capacity`.
/// Returns its full length in bytes, without the NUL.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_last_error(
    ptr: *mut Handle,
    buffer: *mut c_char,
    capacity: usize,
) -> i32 {
    let handle = match handle(ptr) {
        Ok(handle) => handle,
        Err(code) => return code,
    };
    copy_text(&handle.error, buffer, capacity)
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_state(ptr: *mut Handle, out: *mut FxState) -> i32 {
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
            grabbing: u8::from(t.grab().is_some()),
            brush_size: t.brush_size().clamp(0, 255) as u8,
            mirror: t.mirror().map_or(0, |(axis, _)| axis as u8 + 1),
            mirror_at: t.mirror().map_or(0.0, |(_, at)| at),
            placement_epoch: t.placement_epoch(),
        };
        Ok(FX_OK)
    })
}

// --- Placement ---------------------------------------------------------------

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_head(
    ptr: *mut Handle,
    room_from_head: *const FxMat4,
) -> i32 {
    call(ptr, |h| {
        h.table.set_head(mat_arg(room_from_head)?);
        Ok(FX_OK)
    })
}

/// A plane added or updated: `room_from_plane` is ARKit's extent frame
/// (`originFromAnchorTransform · anchorFromExtentTransform`), `width` and
/// `depth` the extent's width and height. Returns its verdict: 0 table,
/// 1 not horizontal, 2 not a table, 3 too small, 4 wrong height.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_update_plane(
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

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_remove_plane(ptr: *mut Handle, id: u64) -> i32 {
    call(ptr, |h| {
        h.table.remove_plane(id);
        Ok(FX_OK)
    })
}

/// Aim the candidate along a room ray. Returns 1 when it moved.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_aim_candidate(
    ptr: *mut Handle,
    origin: FxVec3,
    dir: FxVec3,
) -> i32 {
    call(ptr, |h| {
        let (origin, dir) = ray_arg(origin, dir)?;
        flag(h.table.aim_candidate(origin, dir))
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_place_manually(
    ptr: *mut Handle,
    room_from_head: *const FxMat4,
) -> i32 {
    call(ptr, |h| {
        let head = mat_arg(room_from_head)?;
        flag(h.table.place_manually(head))
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_turn(ptr: *mut Handle, steps: i32) -> i32 {
    call(ptr, |h| flag(h.table.turn(steps)))
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_cell_size(ptr: *mut Handle, metres: f32) -> i32 {
    call(ptr, |h| flag(h.table.set_cell_size(metres)))
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_confirm(ptr: *mut Handle) -> i32 {
    call(ptr, |h| flag(h.table.confirm()))
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_unplace(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.unplace();
        Ok(FX_OK)
    })
}

/// The world anchor's transform (NULL keeps the last one) and tracking.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_update_anchor(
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

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_tracking(ptr: *mut Handle, tracked: u8) -> i32 {
    call(ptr, |h| {
        h.table.set_tracking(tracked != 0);
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_placement(ptr: *mut Handle, out: *mut FxPlacement) -> i32 {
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_anchor_pose(ptr: *mut Handle, out: *mut FxMat4) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxMat4` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "matrix is NULL".to_owned()))?;
        *out = FxMat4::of(h.table.placement().pose.matrix());
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_restore_placement(
    ptr: *mut Handle,
    record: *const FxPlacement,
) -> i32 {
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_mode(ptr: *mut Handle, mode: u32) -> i32 {
    call(ptr, |h| {
        let mode = Mode::from_code(mode).ok_or((FX_ERR_RANGE, format!("no mode {mode}")))?;
        h.table.set_mode(mode);
        Ok(FX_OK)
    })
}

/// The palette slot Add and Paint write, 1 to 255.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_slot(ptr: *mut Handle, slot: u32) -> i32 {
    call(ptr, |h| {
        let slot = u8::try_from(slot)
            .ok()
            .filter(|s| *s != 0)
            .ok_or((FX_ERR_RANGE, format!("slot {slot} is not 1 to 255")))?;
        flag(h.table.set_slot(slot))
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_locked(ptr: *mut Handle, locked: u8) -> i32 {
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_preview(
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
                *out = FxTarget::of(p);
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_pinch(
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

/// One SwiftUI spatial event: `id` names the touch (its hash), `phase` as
/// `froxel_tt_pinch`. The first event of an id begins its pinch, an id seen
/// first at its end is a tap, and its end or cancel forgets it; before the
/// base is placed a pinch aims the candidate. Returns the outcome.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_spatial_pinch(
    ptr: *mut Handle,
    id: u64,
    phase: u32,
    time: f64,
    origin: FxVec3,
    dir: FxVec3,
) -> i32 {
    call(ptr, |h| {
        let phase = super::spatial::Phase::from_code(phase)
            .ok_or((FX_ERR_RANGE, format!("no pinch phase {phase}")))?;
        if !time.is_finite() {
            return Err((FX_ERR_ARG, "time is not finite".into()));
        }
        let (origin, dir) = ray_arg(origin, dir)?;
        Ok(h.table.spatial_pinch(id, phase, time, origin, dir) as i32)
    })
}

/// Show the shell's texts in the language of `locale` (`ru-RU`, `pt_BR`),
/// or English when no catalog has it. Returns 1 when a catalog was chosen.
///
/// # Safety
/// `locale` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_language(locale: *const c_char) -> i32 {
    if locale.is_null() {
        return FX_ERR_NULL;
    }
    // SAFETY: see above.
    let Ok(text) = unsafe { CStr::from_ptr(locale) }.to_str() else {
        return FX_ERR_ARG;
    };
    let code = crate::i18n::match_locale(text).unwrap_or("en");
    crate::i18n::set(code);
    i32::from(code != "en")
}

/// The status line for a pinch outcome (`FX_OUTCOME_*`, from a system pinch
/// or a hand), copied as `froxel_tt_last_error` copies; length 0 for none.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_outcome_text(
    ptr: *mut Handle,
    outcome: i32,
    buffer: *mut c_char,
    capacity: usize,
) -> i32 {
    call(ptr, |h| {
        let outcome = super::Outcome::from_code(outcome)
            .ok_or((FX_ERR_RANGE, format!("no outcome {outcome}")))?;
        let text = h.table.outcome_text(outcome).unwrap_or("");
        Ok(copy_text(text, buffer, capacity))
    })
}

/// What the hands toggle says for hand tracking `status` (`FX_HANDS_*`),
/// copied as `froxel_tt_last_error` copies.
///
/// # Safety
/// `buffer` is NULL or valid for `capacity` bytes of writes.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_hands_note(
    status: u32,
    buffer: *mut c_char,
    capacity: usize,
) -> i32 {
    match hands::Status::from_code(status) {
        Some(status) => copy_text(super::spatial::hands_note(status), buffer, capacity),
        None => FX_ERR_RANGE,
    }
}

/// A text of the shell (`shell::TEXTS`, by its English) in the language
/// shown, `{0}` filled with `arg` (NULL: empty), copied as
/// `froxel_tt_last_error` copies. `FX_ERR_RANGE` for a text not in the list.
///
/// # Safety
/// `english` and `arg` are NULL or NUL-terminated strings; `buffer` is NULL
/// or valid for `capacity` bytes of writes.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_text(
    english: *const c_char,
    arg: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
) -> i32 {
    if english.is_null() {
        return FX_ERR_NULL;
    }
    // SAFETY: see above.
    let Ok(english) = unsafe { CStr::from_ptr(english) }.to_str() else {
        return FX_ERR_ARG;
    };
    let arg = if arg.is_null() {
        ""
    } else {
        // SAFETY: see above.
        match unsafe { CStr::from_ptr(arg) }.to_str() {
            Ok(arg) => arg,
            Err(_) => return FX_ERR_ARG,
        }
    };
    match super::shell::text(english, arg) {
        Some(text) => copy_text(&text, buffer, capacity),
        None => FX_ERR_RANGE,
    }
}

/// The status line after a save (`FX_FILE_SAVED`) or an open
/// (`FX_FILE_OPENED`) of the file named `name`.
///
/// # Safety
/// `name` is NULL or a NUL-terminated string; `buffer` is NULL or valid for
/// `capacity` bytes of writes.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_file_text(
    kind: u32,
    name: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
) -> i32 {
    if name.is_null() {
        return FX_ERR_NULL;
    }
    // SAFETY: see above.
    let Ok(name) = unsafe { CStr::from_ptr(name) }.to_str() else {
        return FX_ERR_ARG;
    };
    let opened = match kind {
        FX_FILE_SAVED => false,
        FX_FILE_OPENED => true,
        _ => return FX_ERR_RANGE,
    };
    copy_text(&super::spatial::file_text(opened, name), buffer, capacity)
}

// --- Hands ---------------------------------------------------------------------

/// The shell's hand tracking state (`FX_HANDS_*`): off, requesting,
/// running, denied, unsupported or stopped. Anything but running cancels a
/// hand stroke and forgets the hands.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_hand_tracking(ptr: *mut Handle, status: u32) -> i32 {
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_hand_frame(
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_hands(ptr: *mut Handle, out: *mut FxHands) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxHands` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "hands is NULL".to_owned()))?;
        *out = hands_state(&h.table);
        Ok(FX_OK)
    })
}

/// The dock beside a hand as the last hand frame left it.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_dock(ptr: *mut Handle, out: *mut FxDock) -> i32 {
    call(ptr, |h| {
        // SAFETY: the caller owns an `FxDock` at `out`, or passes NULL.
        let out = unsafe { out.as_mut() }.ok_or((FX_ERR_NULL, "dock is NULL".to_owned()))?;
        *out = dock_state(&h.table);
        Ok(FX_OK)
    })
}

/// The brush edge, 1 to `FX_MAX_BRUSH` cells (others are clamped). Returns
/// 1 when it changed.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_brush_size(ptr: *mut Handle, size: i32) -> i32 {
    call(ptr, |h| flag(h.table.set_brush_size(size)))
}

/// The mirror: `FX_MIRROR_OFF`, `FX_MIRROR_X` or `FX_MIRROR_Y`. Returns 1
/// when it changed.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_set_mirror(ptr: *mut Handle, mirror: u32) -> i32 {
    call(ptr, |h| {
        let axis = match mirror {
            0 => None,
            1 => Some(0),
            2 => Some(1),
            _ => return Err((FX_ERR_RANGE, format!("no mirror {mirror}"))),
        };
        flag(h.table.set_mirror(axis))
    })
}

// --- Library -------------------------------------------------------------------

/// How many bundled models the library has.
#[no_mangle]
pub extern "C" fn froxel_tt_library_count() -> u32 {
    library::ENTRIES.len() as u32
}

/// Library model `index`: its name and category copied NUL-terminated (cut
/// to their capacities; either buffer may be NULL). Returns 1 for a
/// parametric (scripted) model, 0 for another, `FX_ERR_RANGE` past the end.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_library_entry(
    index: u32,
    name: *mut c_char,
    name_capacity: usize,
    category: *mut c_char,
    category_capacity: usize,
) -> i32 {
    let Some(entry) = library::ENTRIES.get(index as usize) else {
        return FX_ERR_RANGE;
    };
    copy_text(&entry.name, name, name_capacity);
    copy_text(
        crate::i18n::tr(&entry.category),
        category,
        category_capacity,
    );
    i32::from(entry.parametric())
}

/// Open library model `index` as a copy in place of the document; it is
/// unsaved from its first edit on.
/// With unsaved changes and `discard` 0 it is refused with `FX_ERR_STATE`
/// and the document is untouched.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_open_library(ptr: *mut Handle, index: u32, discard: u8) -> i32 {
    call(ptr, |h| {
        if index as usize >= library::ENTRIES.len() {
            return Err((FX_ERR_RANGE, format!("no library model {index}")));
        }
        let unsaved = h.table.has_unsaved_changes();
        h.table
            .open_library(index as usize, discard != 0)
            .map_err(|e| {
                if unsaved && discard == 0 {
                    (FX_ERR_STATE, e)
                } else {
                    (FX_ERR_IO, e)
                }
            })?;
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_undo(ptr: *mut Handle) -> i32 {
    call(ptr, |h| flag(h.table.undo()))
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_redo(ptr: *mut Handle) -> i32 {
    call(ptr, |h| flag(h.table.redo()))
}

/// Copy the 256 palette entries as RGBA bytes into `out` (1024 bytes).
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_palette(ptr: *mut Handle, out: *mut u8, capacity: usize) -> i32 {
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

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_new_document(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.new_document();
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_open(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        h.table.open(&path).map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_save(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        h.table.save(&path).map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

/// Save into the folder `dir` without replacing another file (the
/// document's own file when it lives there, else a new name). The path
/// written is copied into `out` (cut to `capacity`, NULL allowed); returns
/// its full length.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_save_in(
    ptr: *mut Handle,
    dir: *const c_char,
    out: *mut c_char,
    capacity: usize,
) -> i32 {
    call(ptr, |h| {
        let dir = path_arg(dir)?;
        let path = h.table.save_in(&dir).map_err(|e| (FX_ERR_IO, e))?;
        Ok(copy_text(&path.to_string_lossy(), out, capacity))
    })
}

/// Write the model as USDZ to `path` (replacing it), at its size on the
/// table. `FX_ERR_IO` when there are no cells or the write fails.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_export_usdz(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        h.table.export_usdz(&path).map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

/// Export USDZ into the folder `dir` under a free name (never replacing a
/// file); the path written is copied into `out` as `froxel_tt_save_in`
/// does. Returns its full length.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_export_usdz_in(
    ptr: *mut Handle,
    dir: *const c_char,
    out: *mut c_char,
    capacity: usize,
) -> i32 {
    call(ptr, |h| {
        let dir = path_arg(dir)?;
        let path = h.table.export_usdz_in(&dir).map_err(|e| (FX_ERR_IO, e))?;
        Ok(copy_text(&path.to_string_lossy(), out, capacity))
    })
}

/// Keep recovery copies in the folder `path`. Returns how many copies an
/// earlier run left to offer.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_start_recovery(ptr: *mut Handle, path: *const c_char) -> i32 {
    call(ptr, |h| {
        let path = path_arg(path)?;
        Ok(h.table.start_recovery(path).min(i32::MAX as usize) as i32)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_recover(ptr: *mut Handle, index: u32) -> i32 {
    call(ptr, |h| {
        h.table
            .recover(index as usize)
            .map_err(|e| (FX_ERR_STATE, e))?;
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_keep_recovery(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.keep_recovery();
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_tick(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.tick().map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_flush(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.flush().map_err(|e| (FX_ERR_IO, e))?;
        Ok(FX_OK)
    })
}

// --- Meshes --------------------------------------------------------------------

/// Rebuild the chunks that changed since the last call. Returns how many;
/// read each with `froxel_tt_chunk`.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_sync_meshes(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        Ok(h.table.sync_meshes().len().min(i32::MAX as usize) as i32)
    })
}

/// Chunk `index` of the last sync. Its pointers stay valid until the next
/// sync, reset or free.
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_chunk(ptr: *mut Handle, index: u32, out: *mut FxChunk) -> i32 {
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
///
/// # Safety
/// Non-null handles must be live and exclusively borrowed. Other non-null
/// pointers must be aligned and valid for the reads or writes and lengths
/// specified by the C header, without overlapping writable buffers.
#[no_mangle]
pub unsafe extern "C" fn froxel_tt_reset_meshes(ptr: *mut Handle) -> i32 {
    call(ptr, |h| {
        h.table.reset_meshes();
        Ok(FX_OK)
    })
}
