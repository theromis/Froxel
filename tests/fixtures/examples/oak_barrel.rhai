// An oak barrel: staves that bulge at the middle, iron hoops near both
// ends and at the waist, and a lid of boards. Staves alternate two shades
// of oak round the barrel so the planks read. Z is up.
//
// Parameters
//   height   the barrel's height in cells
//   radius   its radius at the ends in cells
//   bulge    how much wider the waist is, in cells
//   hoops    iron hoops (2 at the ends, 3 adds the waist, 4 two near it);
//            under 14 cells tall at most 3, under 10 at most 2; ends under
//            4.5 cells in radius have no iron rim

let height = param_int("height", 16, 6, 40);
let radius = param_float("radius", 5.0, 2.5, 12.0);
let bulge = param_float("bulge", 1.2, 0.0, 4.0);
let hoops = param_int("hoops", 4, 2, 4);

set_slot(50, [150, 104, 62]); // oak
set_slot(51, [128, 86, 50]); // oak, darker stave
set_slot(52, [62, 62, 66]); // iron
set_slot(53, [112, 78, 46]); // lid boards

// A short barrel has room for fewer hoops: each wants oak between it and
// the next, or the barrel reads as iron.
let room = if height < 10 { 2 } else if height < 14 { 3 } else { 4 };
if hoops > room {
    hoops = room;
}

// A narrow barrel's ends are boards only: an iron rim would cover most of
// them.
let rim = if radius >= 4.5 { 1.0 } else { 0.0 };

let staves = 16;
let reach = to_int(ceil(radius + bulge)) + 1;
let top = height - 1;
// Hoop heights: near both ends, then the waist.
let rings = [1, top - 1];
if hoops == 3 {
    rings.push(top / 2);
}
if hoops == 4 {
    rings.push(top / 3);
    rings.push(top - top / 3);
}
for z in 0..height {
    let t = (to_float(z) + 0.5) / to_float(height);
    let r = radius + bulge * sin(t * PI);
    let hoop = false;
    for ring in rings {
        if ring == z {
            hoop = true;
        }
    }
    for x in -reach..=reach {
        for y in -reach..=reach {
            let d = sqrt(to_float(x * x + y * y));
            if d > r {
                continue;
            }
            let shell = d > r - 1.5;
            let ends = z == 0 || z == top;
            // Hollow inside, so the barrel is light to export.
            if !shell && !ends {
                continue;
            }
            let slot = if ends {
                // The ends: boards running along X inside an iron rim.
                if rim > 0.0 && d > r - rim { 52 } else if (y + reach) % 2 == 0 { 53 } else { 50 }
            } else if hoop {
                52
            } else {
                let a = atan(to_float(y), to_float(x)) + PI;
                let stave = to_int(floor(a / (2.0 * PI) * to_float(staves)));
                if stave % 2 == 0 { 50 } else { 51 }
            };
            set(x, y, z, slot);
        }
    }
}
