/*
 * froxel_tabletop.h: the C ABI of Froxel's tabletop core (Rust,
 * `src/tabletop/ffi.rs`), linked into the visionOS app as the static
 * library built with `cargo rustc --lib --features tabletop
 * --crate-type staticlib`.
 *
 * The Rust editor Session is the only document. This interface passes
 * plain numbers: poses and rays in room metres (+Y up), cells in Froxel's
 * world cells (+Z up), column-major float[16] matrices (simd_float4x4).
 *
 * Rules:
 * - Create with froxel_tt_new(FROXEL_TT_ABI_VERSION); NULL means the
 *   library has another ABI version. Free with froxel_tt_free.
 * - One thread at a time per handle.
 * - int32_t results: >= 0 success (a flag, a count or an outcome), < 0 an
 *   FX_ERR_* code; froxel_tt_last_error copies the message.
 * - After FX_ERR_PANIC the handle refuses every call but
 *   froxel_tt_last_error and froxel_tt_free.
 * - FxChunk pointers stay valid until the next froxel_tt_sync_meshes,
 *   froxel_tt_reset_meshes or froxel_tt_free.
 *
 * tests/tabletop.rs checks every constant and struct size here against
 * the Rust side.
 */
#ifndef FROXEL_TABLETOP_H
#define FROXEL_TABLETOP_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* 2: hand tracking (FxHandSkeleton, FxHands, froxel_tt_hand_frame). */
#define FROXEL_TT_ABI_VERSION 2u

#define FX_OK 0
#define FX_ERR_NULL (-1)
#define FX_ERR_VERSION (-2)
#define FX_ERR_ARG (-3)
#define FX_ERR_IO (-4)
#define FX_ERR_STATE (-5)
#define FX_ERR_PANIC (-6)
#define FX_ERR_RANGE (-7)

/* Placement stages (FxState.stage). */
#define FX_STAGE_UNPLACED 0
#define FX_STAGE_CANDIDATE 1
#define FX_STAGE_PLACED 2
#define FX_STAGE_LOST 3

/* Edit modes. */
#define FX_MODE_ADD 0u
#define FX_MODE_PAINT 1u
#define FX_MODE_ERASE 2u

/* Pinch phases. */
#define FX_PINCH_BEGIN 0u
#define FX_PINCH_MOVE 1u
#define FX_PINCH_END 2u
#define FX_PINCH_CANCEL 3u

/* Pinch outcomes. */
#define FX_OUTCOME_IGNORED 0
#define FX_OUTCOME_ARMED 1
#define FX_OUTCOME_EDITED 2
#define FX_OUTCOME_COMMITTED 3
#define FX_OUTCOME_CANCELLED 4
#define FX_OUTCOME_BLOCKED 5
#define FX_OUTCOME_OUTSIDE 6
#define FX_OUTCOME_TOO_FAST 7
#define FX_OUTCOME_SECOND_HAND 8
/* A system pinch while hand tracking sees a hand: the hand edits instead. */
#define FX_OUTCOME_HANDS_ACTIVE 9

/* Hand tracking (froxel_tt_set_hand_tracking, FxHands.status). */
#define FX_HANDS_OFF 0u
#define FX_HANDS_REQUESTING 1u
#define FX_HANDS_RUNNING 2u
#define FX_HANDS_DENIED 3u
#define FX_HANDS_UNSUPPORTED 4u
#define FX_HANDS_STOPPED 5u

/* Hands (FxHandSkeleton.chirality, FxHands.hand index). */
#define FX_HAND_LEFT 0u
#define FX_HAND_RIGHT 1u

/* A hand's pinch (FxHandReport.phase). */
#define FX_HAND_PHASE_OPEN 0
#define FX_HAND_PHASE_CLOSING 1
#define FX_HAND_PHASE_HELD 2
#define FX_HAND_PHASE_SPENT 3

/* Hand skeleton joints: ar_hand_skeleton_joint_name_t's count and the two
 * the core reads (the others may be left untracked). */
#define FX_JOINT_COUNT 27
#define FX_JOINT_THUMB_TIP 4
#define FX_JOINT_INDEX_TIP 9

/* Plane surfaces (ARKit's classification) and verdicts. */
#define FX_SURFACE_UNKNOWN 0u
#define FX_SURFACE_TABLE 1u
#define FX_SURFACE_FLOOR 2u
#define FX_SURFACE_OTHER 3u
#define FX_PLANE_TABLE 0
#define FX_PLANE_NOT_HORIZONTAL 1
#define FX_PLANE_NOT_TABLE 2
#define FX_PLANE_TOO_SMALL 3
#define FX_PLANE_WRONG_HEIGHT 4

/* froxel_tt_struct_size keys. */
#define FX_SIZE_TARGET 1u
#define FX_SIZE_VERTEX 2u
#define FX_SIZE_PART 3u
#define FX_SIZE_CHUNK 4u
#define FX_SIZE_STATE 5u
#define FX_SIZE_PLACEMENT 6u
#define FX_SIZE_MAT4 7u
#define FX_SIZE_VEC3 8u
#define FX_SIZE_HAND_SKELETON 9u
#define FX_SIZE_HAND_REPORT 10u
#define FX_SIZE_HANDS 11u

typedef struct FxTabletop FxTabletop;

typedef struct FxVec3 {
    float x, y, z;
} FxVec3;

typedef struct FxMat4 {
    float m[16];
} FxMat4;

typedef struct FxTarget {
    int32_t cell[3];
    int32_t normal[3];
    int32_t write[3];
    uint8_t ground;
    uint8_t inside;
    uint8_t reserved[2];
} FxTarget;

typedef struct FxVertex {
    float position[3];
    float normal[3];
    float color[3];
    uint32_t slot;
} FxVertex;

typedef struct FxPart {
    uint32_t slot;
    uint32_t first;
    uint32_t count;
} FxPart;

typedef struct FxChunk {
    uint32_t object;
    int32_t key[3];
    uint8_t removed;
    uint8_t reserved[3];
    const FxVertex *vertices;
    uint32_t vertex_count;
    const uint32_t *indices;
    uint32_t index_count;
    const FxPart *parts;
    uint32_t part_count;
} FxChunk;

typedef struct FxPlacement {
    float at[3];
    float yaw;
    float focus[3];
    float cell_size;
} FxPlacement;

typedef struct FxState {
    FxMat4 root; /* room_from_cells */
    float at[3];
    float yaw;
    float focus[3];
    float cell_size;
    int32_t box_min[3];
    int32_t box_max[3];
    int32_t stage;
    int32_t mode;
    uint32_t undo_count;
    uint32_t redo_count;
    uint32_t cell_count;
    uint32_t table_count;
    uint8_t active_slot;
    uint8_t locked;
    uint8_t stroking;
    uint8_t armed;
    uint8_t unsaved;
    uint8_t reserved[3];
} FxState;

/* One hand in one frame, as ar_hand_anchor_t gives it: the anchor's room
 * transform, each joint's anchor transform in ar_hand_skeleton_joint_name_t
 * order, and the tracking flags. */
typedef struct FxHandSkeleton {
    FxMat4 origin_from_anchor;
    FxMat4 joints[27];
    uint8_t joint_tracked[27];
    uint8_t tracked;
    uint8_t chirality; /* FX_HAND_LEFT or FX_HAND_RIGHT */
    uint8_t reserved[3];
} FxHandSkeleton;

/* What one hand shows and did in the last frame. */
typedef struct FxHandReport {
    float cursor[3]; /* room metres, when has_cursor */
    float gap;       /* thumb tip to index tip, metres */
    FxTarget target; /* when has_target */
    uint8_t tracked;
    uint8_t has_cursor;
    uint8_t has_target;
    uint8_t phase; /* FX_HAND_PHASE_* */
    uint8_t owner; /* this hand's pinch edits */
    uint8_t has_outcome;
    uint8_t reserved[2];
    int32_t outcome; /* FX_OUTCOME_* this frame made, when has_outcome */
} FxHandReport;

typedef struct FxHands {
    FxHandReport hand[2]; /* [FX_HAND_LEFT], [FX_HAND_RIGHT] */
    uint32_t status;      /* FX_HANDS_* */
    uint8_t claims_indirect; /* system pinches edit nothing now */
    uint8_t reserved[3];
} FxHands;

_Static_assert(sizeof(FxVec3) == 12, "FxVec3");
_Static_assert(sizeof(FxHandSkeleton) == 1824, "FxHandSkeleton");
_Static_assert(sizeof(FxHandReport) == 68, "FxHandReport");
_Static_assert(sizeof(FxHands) == 144, "FxHands");
_Static_assert(sizeof(FxMat4) == 64, "FxMat4");
_Static_assert(sizeof(FxTarget) == 40, "FxTarget");
_Static_assert(sizeof(FxVertex) == 40, "FxVertex");
_Static_assert(sizeof(FxPart) == 12, "FxPart");
_Static_assert(sizeof(FxPlacement) == 32, "FxPlacement");
_Static_assert(sizeof(FxState) == 152, "FxState");
#if UINTPTR_MAX == 0xFFFFFFFFFFFFFFFFu
_Static_assert(sizeof(FxChunk) == 72, "FxChunk");
#endif

/* Lifetime and errors. */
uint32_t froxel_tt_abi_version(void);
size_t froxel_tt_struct_size(uint32_t which);
FxTabletop *froxel_tt_new(uint32_t abi_version);
void froxel_tt_free(FxTabletop *tabletop);
int32_t froxel_tt_last_error(FxTabletop *tabletop, char *buffer, size_t capacity);
int32_t froxel_tt_state(FxTabletop *tabletop, FxState *out);

/* Placement. */
int32_t froxel_tt_set_head(FxTabletop *tabletop, const FxMat4 *room_from_head);
int32_t froxel_tt_update_plane(FxTabletop *tabletop, uint64_t id, const FxMat4 *room_from_plane,
                               float width, float depth, uint32_t surface);
int32_t froxel_tt_remove_plane(FxTabletop *tabletop, uint64_t id);
int32_t froxel_tt_aim_candidate(FxTabletop *tabletop, FxVec3 origin, FxVec3 dir);
int32_t froxel_tt_place_manually(FxTabletop *tabletop, const FxMat4 *room_from_head);
int32_t froxel_tt_turn(FxTabletop *tabletop, int32_t steps);
int32_t froxel_tt_set_cell_size(FxTabletop *tabletop, float metres);
int32_t froxel_tt_confirm(FxTabletop *tabletop);
int32_t froxel_tt_unplace(FxTabletop *tabletop);
int32_t froxel_tt_update_anchor(FxTabletop *tabletop, const FxMat4 *room_from_anchor, uint8_t tracked);
int32_t froxel_tt_set_tracking(FxTabletop *tabletop, uint8_t tracked);
int32_t froxel_tt_placement(FxTabletop *tabletop, FxPlacement *out);
int32_t froxel_tt_anchor_pose(FxTabletop *tabletop, FxMat4 *room_from_anchor);
int32_t froxel_tt_restore_placement(FxTabletop *tabletop, const FxPlacement *record);

/* Editing. */
int32_t froxel_tt_set_mode(FxTabletop *tabletop, uint32_t mode);
int32_t froxel_tt_set_slot(FxTabletop *tabletop, uint32_t slot);
int32_t froxel_tt_set_locked(FxTabletop *tabletop, uint8_t locked);
int32_t froxel_tt_preview(FxTabletop *tabletop, FxVec3 origin, FxVec3 dir, FxTarget *out);
int32_t froxel_tt_pinch(FxTabletop *tabletop, uint32_t phase, uint32_t hand, double time,
                        FxVec3 origin, FxVec3 dir, float speed);

/* Hands: the shell polls ARKit hand tracking once per frame and passes the
 * raw skeletons; cursors, targets, pinches and edits are the core's. */
int32_t froxel_tt_set_hand_tracking(FxTabletop *tabletop, uint32_t status);
int32_t froxel_tt_hand_frame(FxTabletop *tabletop, double time, const FxHandSkeleton *hands,
                             uint32_t count, FxHands *out);
int32_t froxel_tt_hands(FxTabletop *tabletop, FxHands *out);

int32_t froxel_tt_undo(FxTabletop *tabletop);
int32_t froxel_tt_redo(FxTabletop *tabletop);
int32_t froxel_tt_palette(FxTabletop *tabletop, uint8_t *out_rgba, size_t capacity);

/* Files and recovery. */
int32_t froxel_tt_new_document(FxTabletop *tabletop);
int32_t froxel_tt_open(FxTabletop *tabletop, const char *path);
int32_t froxel_tt_save(FxTabletop *tabletop, const char *path);
int32_t froxel_tt_start_recovery(FxTabletop *tabletop, const char *folder);
int32_t froxel_tt_recover(FxTabletop *tabletop, uint32_t index);
int32_t froxel_tt_keep_recovery(FxTabletop *tabletop);
int32_t froxel_tt_tick(FxTabletop *tabletop);
int32_t froxel_tt_flush(FxTabletop *tabletop);

/* Meshes. */
int32_t froxel_tt_sync_meshes(FxTabletop *tabletop);
int32_t froxel_tt_chunk(FxTabletop *tabletop, uint32_t index, FxChunk *out);
int32_t froxel_tt_reset_meshes(FxTabletop *tabletop);

#ifdef __cplusplus
}
#endif

#endif /* FROXEL_TABLETOP_H */
