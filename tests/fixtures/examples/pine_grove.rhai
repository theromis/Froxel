// A grove of linked pines: this object is one pine, and the first run
// places linked copies of it (instance_object) around the host object, so
// painting or reshaping any tree changes every tree in one undo step. Each
// copy can be turned in Object mode, recolored with set_instance, or made
// independent. The tree is a trunk under stacked, drooping tiers that narrow
// to a tip, each tier's needles shaded by the seed. Z is up; the trunk
// stands on z 0 at x 0, y 0.
//
// The placement is drawn from the seed on the first run only (while this
// object is not linked, instance_count() is 0): a rerun with new values
// reshapes every tree in place and places none.
//
// Parameters
//   height   trunk-to-tip height in cells
//   tiers    needle tiers
//   spread   widest tier's radius in cells
//   trees    linked copies to place around the first tree
//   area     radius of the ground the copies stand on
//   spacing  least distance between two trunks
//   seed     needle shading and placement

let height = param_int("height", 26, 14, 48);
let tiers = param_int("tiers", 4, 2, 7);
let spread = param_float("spread", 7.0, 4.0, 14.0);
let trees = param_int("trees", 6, 0, 24);
let area = param_int("area", 40, 16, 96);
let spacing = param_int("spacing", 14, 8, 32);
let seed = param_int("seed", 7, 0, 9999);

set_slot(1, [74, 52, 36]); // bark
set_slot(2, [38, 84, 52]); // needles
set_slot(3, [29, 66, 43]); // needles in shade
set_slot(4, [58, 104, 62]); // needle tips

let trunk = height / 4;
fill_box(-1, -1, 0, 0, 0, height - 2, 1);

// Tiers from the bottom: each a drooping disc whose radius shrinks upward;
// the rim hangs one cell below the middle.
let top = height;
let span = (top - trunk) / tiers;
let roll = rng(seed);
for t in 0..tiers {
    let base = trunk + t * span;
    let r = spread * (1.0 - to_float(t) / to_float(tiers)) + 1.5;
    let reach = to_int(floor(r));
    for x in -reach..=reach {
        for y in -reach..=reach {
            let d = sqrt(to_float(x * x + y * y));
            if d > r {
                continue;
            }
            let droop = if d > r * 0.6 { 1 } else { 0 };
            let thick = if d < r * 0.4 { 3 } else { 2 };
            for z in 0..thick {
                let n = noise3(to_float(x) * 0.5, to_float(y) * 0.5, to_float(base + z), seed);
                let slot = if d > r - 1.0 && n > 0.55 {
                    4
                } else if z == 0 && n < 0.45 {
                    3
                } else {
                    2
                };
                set(x, y, base + z - droop, slot);
            }
        }
    }
}
fill_box(-1, -1, top - 2, 0, 0, top, 2);

// The copies: rejection sampling inside the area, each trunk at least
// spacing cells from the others and from this tree.
if trees > 0 && instance_count() == 0 {
    let origin = host_position();
    let placed = [[0, 0]];
    let spots = [];
    let tries = 0;
    while spots.len() < trees && tries < trees * 60 {
        tries += 1;
        let x = roll.int(-area, area);
        let y = roll.int(-area, area);
        if x * x + y * y > area * area {
            continue;
        }
        let clear = true;
        for p in placed {
            let dx = p[0] - x;
            let dy = p[1] - y;
            if dx * dx + dy * dy < spacing * spacing {
                clear = false;
                break;
            }
        }
        if clear {
            let px = origin[0] + x;
            let py = origin[1] + y;
            if px >= -1024 && px <= 1023 && py >= -1024 && py <= 1023 {
                placed.push([x, y]);
                spots.push([px, py, origin[2]]);
            }
        }
    }
    if spots.len() > 0 {
        instance_object(spots);
    }
}
