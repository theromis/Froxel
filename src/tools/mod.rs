//! The shape, face, generator, and foliage operations.
//!
//! Each one enumerates cells so the session can stamp them onto the same
//! `HashMap` the brush already edits.

use crate::state::Cell;

mod bark;
mod blend;
mod brush;
mod cavity;
#[cfg(feature = "clip")]
pub(crate) mod clip;
mod collision;
pub(crate) mod colors;
mod components;
mod crown;
mod debris;
mod decal;
mod deform;
mod depth;
mod field;
mod fit;
mod generate;
mod growth;
mod joints;
mod loft;
mod mask_edit;
mod mirror;
pub(crate) mod optimize;
pub(crate) mod orient;
mod paint_views;
mod pixelate;
mod planks;
mod plates;
mod polygon;
mod project;
mod radial;
mod reduce;
mod relief;
mod rig_split;
mod scatter;
mod sculpt;
mod shapes;
mod sheet_measure;
mod silhouette;
mod skin;
mod strand;
mod stroke;
mod surface;
mod sweep;
pub(crate) mod terrace;
mod terrain;
mod thin;
mod trim;
mod upright;
mod weather;

pub use bark::{bark, BarkDirection, BarkSpec};
pub use blend::{
    blend_shapes, blend_writes, BlendColors, BlendOp, BlendShape, BlendSpec, Form, MAX_BLEND_K,
    MAX_BLEND_SHAPES,
};
pub use brush::{brush, BrushOp, BrushSpec, Dab, Falloff};
pub use cavity::{cavities, CavitySpec, Shade, Shades, Tint, MAX_CAVITY_RADIUS};
pub use collision::{collision_cover, CollisionCover, CollisionSpec};
pub use components::{components, ComponentOp, ComponentSpec, Components, LISTED_COMPONENTS};
pub use crown::{foliage as foliage_crown, CrownShape, FoliageSpec, MAX_MASSES};
pub use debris::{break_end, BreakSpec, Broken, Splinters};
pub use decal::{decal, DecalSpec, Target, MAX_DECAL_DEPTH, MAX_DECAL_REACH, MAX_DECAL_SIZE};
pub use deform::{deform, DeformOp, DeformSpec, Displace, Magnify};
pub use depth::{depth_from_rgba, depth_from_values, Calibrate, Calibration, Depth, Gamma};
pub use fit::{fit_to_views, FitSpec, FitView, ViewScore, MAX_FIT_ITERATIONS};
pub use generate::{foliage, generate, Gen, MAX_GENERATOR_CELLS};
pub use growth::{grow, Face, GrowthKind, GrowthSpec, Layer};
pub use joints::{joints, JointPattern, JointSpec};
pub use loft::{loft, loft_length, Caps, LoftPoint, Section};
pub use mask_edit::{
    edit_mask, MaskEditReport, MaskEdits, Source as MaskSource, MAX_ERASE,
    MAX_EXCLUDE as MAX_EXCLUDE_COLORS,
};
pub use mirror::{mirrored, Mirror};
pub use optimize::{
    optimize_to_views, Agreement, OptimizeSpec, OptimizeView, Semantic, MAX_OPTIMIZE_BAND,
    MAX_OPTIMIZE_ITERATIONS,
};
pub use orient::{
    axis_names, euler_xyz, from_euler_xyz, orient, resample, surface_points, turned, Candidate,
    OrientSpec, OrientView, Oriented, Turns, DEFAULT_ORIENT_RESOLUTION,
};
pub use paint_views::{
    paint_from_views, Blend, Fit as ViewsFit, PaintViewsSpec, Quantize, SheetImage,
};
pub use pixelate::{
    pixelate, pixelated_image, view_grids, Features as PixelFeatures, Lines as PixelLines,
    PixelateSpec, Pixelated, PIXEL_CHARS,
};
pub use planks::{planks, PlankAxis, PlankSpec};
pub use plates::{
    shell_plates, PlateLayout, PlateSlots, PlateSpec, MAX_PLATES_PER_RING, MAX_PLATE_DEPTH,
    MAX_SEAM_WIDTH,
};
pub use polygon::{convex_hull, polygon_cells, PolygonPlane, PolygonSpec};
pub use project::{project_paint, PaintSpec, Toward, MAX_PAINT_DEPTH};
pub use radial::{
    radial_relief, RadialKind, RadialSpec, RecessEnds, RecessProfile, Tone, MAX_RECESSES,
    MAX_RIB_HEIGHT,
};
pub use reduce::{reduce_palette, Reduce, ReduceSpec, SnapTo};
pub use relief::{column_relief, relief_facing, ReliefSpec};
pub use rig_split::{split_parts, Metric, PartSeed, Plane, RigSplitSpec};
pub use scatter::{scatter, PieceKind, ScatterSpec, Scattered, MAX_PIECES};
#[cfg(test)]
pub use sculpt::{smooth, tube, tube_shaped};
pub use sculpt::{
    smooth_checked, tube_capped, Smoothed, TubeCell, TubePattern, TubePoint, TubeShape,
    MAX_SMOOTH_ITERATIONS, MAX_TUBE_RADIUS, MIN_TUBE_RADIUS,
};
pub use shapes::{
    bresenham, circle, cube, extrude, flood_empty, flood_face, rounded_inside, rounded_radius,
    square,
};
pub use sheet_measure::{luma_of, measure_sheet, PartsSpec, SheetSpec, SheetView};
pub use silhouette::{
    carve_from_views, mask_from_rgba, mask_from_rows, Background, CarveSpec, Colour, Crop, Ink,
    Mask, Scale, Side, View, MAX_CARVE_PASSES,
};
pub use skin::{skin_boxes, Skin, SkinAxis};
pub use strand::{
    box_cells, check_object as check_strands, object_boxes as strand_object_boxes, ray_box,
    strand_cells, Strand, StrandBox, StrandPattern, StrandPoint, MAX_STRANDS, MAX_STRAND_POINTS,
};
pub use stroke::{
    surface_stroke, StrokeSpec, MAX_STROKE_DEPTH, MAX_STROKE_REACH, MAX_STROKE_WIDTH,
};
pub use surface::{Exclude, Region, MAX_EXCLUDE};
pub use sweep::{sweep, Profile, SweepPoint};
pub use terrace::{deterrace, TerraceMode, TerraceSpec};
pub use terrain::{terrain, TerrainKind, TerrainSpec};
pub use thin::{thin_parts, ThinReport, MAX_MIN_FEATURE};
pub use trim::{trim_outline, TrimSkin, TrimSpec};
pub use upright::upright;
pub use weather::{weather, WeatherSpec};

pub(crate) fn plane_axes(axis: i32) -> (usize, usize) {
    if axis == 0 {
        (1, 2)
    } else if axis == 2 {
        (0, 1)
    } else {
        (0, 2)
    }
}

pub(crate) fn coord(cell: Cell, axis: usize) -> i32 {
    match axis {
        0 => cell.0,
        1 => cell.1,
        _ => cell.2,
    }
}

pub(crate) fn axis_delta(axis: i32, steps: i32) -> Cell {
    match axis {
        0 => (steps, 0, 0),
        1 => (0, steps, 0),
        _ => (0, 0, steps),
    }
}

pub fn add(a: Cell, b: Cell) -> Cell {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

#[cfg(test)]
#[path = "../../tests/tools.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/stone.rs"]
mod stone_tests;

#[cfg(test)]
#[path = "../../tests/organic.rs"]
mod organic_tests;
