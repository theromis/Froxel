// A gabled cottage built from flat-sided shapes instead of cell lists: a
// hollow body (generate rounded_box with wall), a gable roof that is one
// fill_polygon cross-section run the length of the house, gable walls
// filled the same way, a lean-to porch roof (generate wedge), and a hollow
// chimney open at the top (generate prism with wall and open). Z is up; the
// ridge runs along Y.
//
// Parameters
//   width     house width along X in cells (odd keeps the ridge one cell)
//   depth     house length along Y
//   height    wall height
//   overhang  roof overhang past the walls on every side
//   chimney   chimney sides (4 square, 6 or more round)

let width = param_int("width", 17, 9, 41);
let depth = param_int("depth", 14, 6, 48);
let height = param_int("height", 8, 4, 20);
let overhang = param_int("overhang", 1, 0, 4);
let chimney = param_int("chimney", 6, 3, 12);

set_slot(2, [214, 196, 160]); // plaster
set_slot(3, [150, 62, 44]); // roof tiles
set_slot(4, [96, 64, 40]); // timber
set_slot(5, [120, 116, 110]); // chimney stone

let w = width - 1;
let d = depth - 1;
let top = height - 1;
let half = w / 2;

// The body: a closed box shell one cell thick.
generate(0, 0, 0, w, d, top, "rounded_box", #{radius: 0, wall: 1, palette: 2});

// Gable walls: the triangle above the walls at both ends, in the xz plane.
let gable = [[0, height], [w, height], [half, height + half]];
fill_polygon("xz", gable, 0, 0, 2);
fill_polygon("xz", gable, d, d, 2);

// The roof: one gable cross-section, two cells thick, run the house's length
// plus the overhang. The outer edge is the eaves; the inner, the ceiling.
let o = overhang;
let roof = [
    [-o, height - o], [half, height + half], [w + o, height - o],
    [w + o, height - o + 1], [half, height + half + 2], [-o, height - o + 1],
];
fill_polygon("xz", roof, -o, d + o, 3);

// A door and two windows cut through the front wall (y = 0).
carve_box(half - 1, 0, 0, half + 1, 0, 3);
carve_box(2, 0, 3, 3, 0, 4);
carve_box(w - 3, 0, 3, w - 2, 0, 4);

// A lean-to porch roof over the door: a wedge rising toward the wall.
generate(half - 3, -4, 4, half + 3, -1, 5, "wedge", #{axis: "z", slope: "+y", palette: 4});
fill_box(half - 3, -4, 0, half - 3, -4, 3, 4);
fill_box(half + 3, -4, 0, half + 3, -4, 3, 4);

// A hollow chimney through the roof slope, open at the top.
let cx = w - 6;
generate(cx, d - 6, height, cx + 4, d - 2, height + half + 3, "prism",
    #{axis: "z", sides: chimney, wall: 1, open: "max", palette: 5});

// The chimney's ring walls off a bit of the attic; fill such pockets, so the
// mesh has no hidden faces. The attic itself stays hollow when it is large.
repair_model("fill_pockets");
