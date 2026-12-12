use super::*;

fn frame(w: usize, h: usize, bright: &[(usize, usize, f32)]) -> Vec<[f32; 3]> {
    let mut image = vec![[0.2f32; 3]; w * h];
    for (x, y, value) in bright {
        image[y * w + x] = [*value; 3];
    }
    image
}

#[test]
fn nothing_above_the_threshold_leaves_the_frame_alone() {
    let image = frame(32, 32, &[]);
    assert!(glow(&image, None, 32, 32, &Bloom::default()).is_none());
    let lamp = frame(32, 32, &[(16, 16, 50.0)]);
    let off = Bloom {
        intensity: 0.0,
        ..Bloom::default()
    };
    assert!(glow(&lamp, None, 32, 32, &off).is_none());
    // A pixel no sample of the model hit adds nothing.
    let coverage = vec![0.0; 32 * 32];
    assert!(glow(&lamp, Some(&coverage), 32, 32, &Bloom::default()).is_none());
}

#[test]
fn a_bright_pixel_glows_round_itself_and_keeps_its_energy() {
    let (w, h) = (129, 129);
    let image = frame(w, h, &[(64, 64, 11.0)]);
    let bloom = Bloom {
        threshold: 1.0,
        intensity: 0.5,
        radius: 0.05,
    };
    let glow = glow(&image, None, w as u32, h as u32, &bloom).expect("glow");
    let at = |x: usize, y: usize| glow[y * w + x][0];
    // The light above the threshold, 10, spread with intensity 0.5.
    let total: f32 = glow.iter().map(|c| c[0]).sum();
    assert!((total - 5.0).abs() < 0.05, "{total}");
    // Brightest at the lamp, falling off evenly each way.
    assert!(at(64, 64) > at(66, 64) && at(66, 64) > at(70, 64) && at(70, 64) > at(80, 64));
    assert!(at(80, 64) > 0.0);
    assert!((at(70, 64) - at(64, 70)).abs() <= 1.0e-4 * at(64, 64));
    assert!((at(70, 64) - at(58, 64)).abs() <= 1.0e-4 * at(64, 64));
    // Grey pixels under the threshold add nothing.
    assert!(glow.iter().all(|c| c[0] == c[1] && c[1] == c[2]));
}

#[test]
fn box_radii_follow_sigma() {
    assert_eq!(box_radii(0.5), [0, 0, 0]);
    let wide = box_radii(20.0);
    assert!(wide.iter().all(|r| (18..=21).contains(r)), "{wide:?}");
}
