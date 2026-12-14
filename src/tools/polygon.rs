//! MCP `fill_polygon`: a closed 2D outline in one of the three axis planes,
//! extruded straight along the remaining axis between two depths. A gable
//! roof's cross-section run the length of a house, a sail, a windmill
//! blade, a ramp.
//!
//! A point names the centre of a cell in the plane. A cell is filled when
//! its centre lies inside the outline or on it, and every cell an edge
//! passes through is filled too, so a steep or thin outline stays connected.

use crate::state::Cell;

/// The most outline points.
pub const MAX_POLYGON_POINTS: usize = 1024;

/// Most cells one extrusion may cover (its outline's box times its depth).
pub const MAX_POLYGON_CELLS: i64 = 2_000_000;

/// The plane of the outline: its two axes, and the axis it is extruded along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolygonPlane {
    /// Outline `[x, y]`, extruded along z.
    Xy,
    /// Outline `[x, z]`, extruded along y.
    Xz,
    /// Outline `[y, z]`, extruded along x.
    Yz,
}

impl PolygonPlane {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "xy" => Some(Self::Xy),
            "xz" => Some(Self::Xz),
            "yz" => Some(Self::Yz),
            _ => None,
        }
    }

    /// The outline's first and second axis, and the depth axis.
    pub fn axes(self) -> [usize; 3] {
        match self {
            Self::Xy => [0, 1, 2],
            Self::Xz => [0, 2, 1],
            Self::Yz => [1, 2, 0],
        }
    }
}

/// One extrusion.
#[derive(Clone, Debug)]
pub struct PolygonSpec {
    pub plane: PolygonPlane,
    /// Outline points in the plane's axes, in order; closed back to the first.
    pub points: Vec<[f64; 2]>,
    /// Inclusive depths along the remaining axis, in either order.
    pub from: i32,
    pub to: i32,
}

/// The cells of the extruded outline, or why it cannot be filled.
pub fn polygon_cells(spec: &PolygonSpec) -> Result<Vec<Cell>, String> {
    let points = &spec.points;
    if points.len() < 3 || points.len() > MAX_POLYGON_POINTS {
        return Err(format!(
            "points must hold 3..={MAX_POLYGON_POINTS} points, not {}",
            points.len()
        ));
    }
    if points.iter().flatten().any(|value| !value.is_finite()) {
        return Err("points must be finite numbers".into());
    }
    let (lo_d, hi_d) = (spec.from.min(spec.to), spec.from.max(spec.to));
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for point in points {
        for i in 0..2 {
            lo[i] = lo[i].min(point[i]);
            hi[i] = hi[i].max(point[i]);
        }
    }
    let lo = [round(lo[0]), round(lo[1])];
    let hi = [round(hi[0]), round(hi[1])];
    let area = (i64::from(hi[0] - lo[0]) + 1) * (i64::from(hi[1] - lo[1]) + 1);
    let cells = area * (i64::from(hi_d) - i64::from(lo_d) + 1);
    if cells > MAX_POLYGON_CELLS {
        return Err(format!(
            "the outline's box times its depth is {cells} cells, more than {MAX_POLYGON_CELLS}"
        ));
    }
    let width = (hi[0] - lo[0] + 1) as usize;
    let mut inside = vec![false; area as usize];
    let mut mark = |u: i32, v: i32| {
        if (lo[0]..=hi[0]).contains(&u) && (lo[1]..=hi[1]).contains(&v) {
            inside[(v - lo[1]) as usize * width + (u - lo[0]) as usize] = true;
        }
    };
    const EPS: f64 = 1.0e-6;
    // Scanlines through the cell centres, even-odd, the boundary included.
    let mut crossings = Vec::new();
    for v in lo[1]..=hi[1] {
        let y = f64::from(v);
        crossings.clear();
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            let (low, high) = if a[1] <= b[1] { (*a, b) } else { (b, *a) };
            if low[1] <= y && y < high[1] {
                let t = (y - low[1]) / (high[1] - low[1]);
                crossings.push(low[0] + t * (high[0] - low[0]));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            let start = (pair[0] - EPS).ceil() as i32;
            let end = (pair[1] + EPS).floor() as i32;
            for u in start..=end {
                mark(u, v);
            }
        }
    }
    // Every cell an edge passes through.
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().max(1.0) as i32;
        for step in 0..=steps {
            let t = f64::from(step) / f64::from(steps);
            mark(
                round(a[0] + t * (b[0] - a[0])),
                round(a[1] + t * (b[1] - a[1])),
            );
        }
    }
    let [u_axis, v_axis, d_axis] = spec.plane.axes();
    let mut out = Vec::new();
    for d in lo_d..=hi_d {
        for (index, _) in inside.iter().enumerate().filter(|(_, on)| **on) {
            let mut cell = [0i32; 3];
            cell[u_axis] = lo[0] + (index % width) as i32;
            cell[v_axis] = lo[1] + (index / width) as i32;
            cell[d_axis] = d;
            out.push((cell[0], cell[1], cell[2]));
        }
    }
    Ok(out)
}

/// The nearest cell: halves round up.
fn round(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

/// The convex hull of 2D points, counter-clockwise, without collinear
/// points (Andrew's monotone chain). The editor's Fill polygon panel turns
/// a selection's cells into an outline with it.
pub fn convex_hull(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut sorted = points.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() < 3 {
        return sorted;
    }
    let cross = |o: (i32, i32), a: (i32, i32), b: (i32, i32)| {
        i64::from(a.0 - o.0) * i64::from(b.1 - o.1) - i64::from(a.1 - o.1) * i64::from(b.0 - o.0)
    };
    let mut hull: Vec<(i32, i32)> = Vec::with_capacity(sorted.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let items: Box<dyn Iterator<Item = &(i32, i32)>> = if pass == 0 {
            Box::new(sorted.iter())
        } else {
            Box::new(sorted.iter().rev())
        };
        for &point in items {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0
            {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
    }
    hull
}
