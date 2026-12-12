use super::*;

#[test]
fn the_same_pixel_sample_and_seed_draw_the_same_numbers() {
    let draw = |x, y, sample, seed| {
        let mut sampler = Sampler::new(x, y, sample, seed);
        (0..8).map(|_| sampler.next_2d()).collect::<Vec<_>>()
    };
    assert_eq!(draw(3, 7, 5, 1), draw(3, 7, 5, 1));
    assert_ne!(draw(3, 7, 5, 1), draw(4, 7, 5, 1));
    assert_ne!(draw(3, 7, 5, 1), draw(3, 7, 6, 1));
    assert_ne!(draw(3, 7, 5, 1), draw(3, 7, 5, 2));
}

#[test]
fn every_power_of_two_of_samples_fills_the_square_one_point_a_cell() {
    // A (0, 2)-sequence: for 2^m samples, every 2^a x 2^b box with a + b = m
    // holds one point, in every dimension pair of every pixel.
    for (x, y, dim) in [(0, 0, 0), (17, 3, 1), (250, 999, 5)] {
        let points: Vec<(f32, f32)> = (0..64)
            .map(|sample| {
                let mut sampler = Sampler::new(x, y, sample, 1);
                for _ in 0..dim {
                    sampler.next_2d();
                }
                sampler.next_2d()
            })
            .collect();
        for m in 0..=6u32 {
            let count = 1usize << m;
            for a in 0..=m {
                let (cols, rows) = (1u32 << a, 1u32 << (m - a));
                let mut seen = vec![false; count];
                for &(u, v) in &points[..count] {
                    assert!((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v));
                    let cell = (u * cols as f32) as u32 + (v * rows as f32) as u32 * cols;
                    assert!(
                        !seen[cell as usize],
                        "pixel ({x}, {y}) dim {dim}: two of {count} samples in one {cols} x {rows} cell"
                    );
                    seen[cell as usize] = true;
                }
            }
        }
    }
}

#[test]
fn neighbouring_pixels_do_not_share_a_pattern() {
    let first = |x: u32| Sampler::new(x, 0, 0, 1).next_2d();
    let mean: f32 = (0..4096).map(|x| first(x).0).sum::<f32>() / 4096.0;
    assert!((mean - 0.5).abs() < 0.02, "mean {mean}");
    let equal = (0..4095).filter(|&x| first(x) == first(x + 1)).count();
    assert_eq!(equal, 0);
}

#[test]
fn an_animated_seed_differs_per_frame_and_a_fixed_one_does_not() {
    assert_eq!(frame_seed(7, 0, false), 7);
    assert_eq!(frame_seed(7, 12, false), 7);
    assert_ne!(frame_seed(7, 0, true), frame_seed(7, 1, true));
    assert_eq!(frame_seed(7, 3, true), frame_seed(7, 3, true));
}

#[test]
fn sobol_second_dimension_matches_its_first_points() {
    // Direction numbers 1/2, 3/4, 5/8 (Joe and Kuo, dimension 2), taken
    // by the bits of the index (not in Gray-code order).
    let expected = [0.0, 0.5, 0.75, 0.25, 0.625, 0.125, 0.375, 0.875];
    for (index, want) in expected.iter().enumerate() {
        assert_eq!(sobol_1(index as u32) as f64 / 4294967296.0, *want);
    }
}
