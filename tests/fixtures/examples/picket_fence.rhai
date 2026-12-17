// A picket fence along X: posts at both ends and every few pickets, two
// rails, and pointed pickets whose heights and lean vary a little by the
// seed, as a weathered fence does. Z is up.
//
// Parameters
//   length   the fence's length in cells
//   height   a picket's height in cells
//   gap      cells between pickets
//   seed     the weathering

let length = param_int("length", 30, 8, 120);
let height = param_int("height", 8, 4, 20);
let gap = param_int("gap", 1, 1, 4);
let seed = param_int("seed", 3, 0, 9999);

set_slot(60, [226, 222, 208]); // paint
set_slot(61, [196, 190, 174]); // weathered paint
set_slot(62, [120, 96, 70]); // posts and rails

let roll = rng(seed);
let step = gap + 1;
let last = length - 1;
// Rails on the back side (y = 1), a third and two thirds up.
let low = height / 3;
let high = height * 2 / 3;
fill_box(0, 1, low, last, 1, low, 62);
fill_box(0, 1, high, last, 1, high, 62);
let x = 0;
let n = 0;
while x <= last {
    if n % 4 == 0 || x + step > last {
        // A post: square, a cell taller than the pickets.
        fill_box(x, 1, 0, x, 2, height, 62);
    } else {
        let h = height - 1 + roll.int(-1, 0);
        let slot = if roll.float(0.0, 1.0) < 0.3 { 61 } else { 60 };
        fill_box(x, 0, 0, x, 0, h - 1, slot);
        // The point.
        set(x, 0, h, slot);
    }
    x += step;
    n += 1;
}
