// A village well: a round stone wall open at the top, two timber posts
// carrying a small gable roof, a crossbar, and a bucket on a rope. The
// stones are cut into courses, each stone a shade picked from the seed. Z
// is up; the roof's ridge runs along X.
//
// Parameters
//   diameter  the wall's outer width in cells
//   wall      the wall's height in cells
//   posts     the posts' height above the wall (0 leaves the roof off)
//   seed      the stones' shades

let diameter = param_int("diameter", 11, 7, 25);
let wall = param_int("wall", 5, 3, 10);
let posts = param_int("posts", 8, 0, 16);
let seed = param_int("seed", 4, 0, 9999);

set_slot(40, [128, 124, 116]); // stone
set_slot(41, [104, 100, 94]); // stone, darker
set_slot(42, [150, 146, 136]); // stone, lighter
set_slot(43, [70, 76, 92]); // water
set_slot(44, [104, 70, 42]); // timber
set_slot(45, [140, 60, 42]); // roof shingles
set_slot(46, [176, 150, 110]); // rope

let d = diameter - 1;
let c = d / 2;
let top = wall - 1;
// The wall: a cylinder shell two cells thick, open at both ends, standing
// on a stone floor, with water two cells down.
generate(0, 0, 0, d, d, top, "cylinder", #{wall: 2, open: true, palette: 40});
generate(0, 0, 0, d, d, 0, "cylinder", #{palette: 41});
generate(2, 2, 1, d - 2, d - 2, max(1, top - 2), "cylinder", #{palette: 43});

// Courses of stones: each run of three cells along a course takes one
// shade, and every other course is offset by half a stone.
for z in 0..wall {
    for x in 0..diameter {
        for y in 0..diameter {
            let here = get(x, y, z);
            if here != 40 {
                continue;
            }
            let along = if (x - c).abs() > (y - c).abs() { y } else { x };
            let stone = (along + (z % 2) * 2) / 3;
            let pick = (stone * 7 + z * 13 + seed) % 5;
            let shade = if pick == 0 { 41 } else if pick == 1 { 42 } else { 40 };
            set(x, y, z, shade);
        }
    }
}

if posts > 0 {
    // Two posts on the rim, across X, a crossbar between them with a rope
    // and bucket hanging into the well, and a gable roof over it all.
    let p_top = top + posts;
    fill_box(0, c, top + 1, 0, c, p_top, 44);
    fill_box(d, c, top + 1, d, c, p_top, 44);
    fill_box(0, c, p_top - 2, d, c, p_top - 2, 44);
    let hang = top + 2;
    fill_box(c, c, hang + 1, c, c, p_top - 3, 46);
    fill_box(c - 1, c - 1, hang - 1, c + 1, c + 1, hang, 44);
    let half = c;
    // The gable cross-section lies in the yz plane and runs along X.
    let outline = [[c - half, p_top + 1], [c + half, p_top + 1], [c, p_top + 1 + half]];
    fill_polygon("yz", outline, -1, d + 1, 45);
    let inner = [[c - half + 2, p_top + 1], [c + half - 2, p_top + 1], [c, p_top + half - 1]];
    // The roof hangs one cell past the posts along X.
    fill_polygon("yz", inner, -1, d + 1, 0);
}
