use super::*;

#[test]
fn every_denoiser_parses_from_its_key() {
    for choice in Denoiser::ALL {
        assert_eq!(Denoiser::parse(choice.key()), Ok(choice));
    }
    assert!(Denoiser::parse("OIDN").is_err());
    assert_eq!(Denoiser::default(), Denoiser::Auto);
}

#[test]
fn the_filter_and_off_never_need_the_library() {
    for choice in Denoiser::ALL {
        assert_eq!(runs_oidn(false, choice), None);
        assert_eq!(ran(false, choice), "off");
    }
    assert_eq!(runs_oidn(true, Denoiser::Filter), Some(false));
    assert_eq!(ran(true, Denoiser::Filter), "filter");
    assert!(check(true, Denoiser::Filter).is_ok());
    assert!(check(false, Denoiser::Oidn).is_ok());
    assert_eq!(runs_oidn(true, Denoiser::Auto), Some(available()));
    assert_eq!(check(true, Denoiser::Oidn).is_ok(), available());
}

#[test]
fn the_library_is_looked_for_beside_the_binary_and_then_by_name() {
    let paths = candidates();
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    assert!(paths.contains(&exe.parent().unwrap().join(FILE)));
    assert_eq!(paths.last().unwrap(), &PathBuf::from(FILE));
}

#[test]
fn mismatched_guides_are_refused() {
    let mut color = vec![[0.5; 3]; 4];
    let err = denoise_buffers(&mut color, &[[0.0; 3]; 3], &[[0.0; 3]; 4], 2, 2).unwrap_err();
    assert!(err.contains("guides"), "{err}");
}

/// Open Image Denoise flattens noise on a flat field and keeps a step edge.
/// Skipped where the library is not found (run tools/fetch_oidn.py).
#[test]
fn open_image_denoise_flattens_noise_and_keeps_an_edge() {
    if !available() {
        eprintln!("Open Image Denoise not found; skipped");
        return;
    }
    let (w, h) = (64u32, 48u32);
    let mut state = 12345u32;
    let mut noise = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state as f32 / u32::MAX as f32) - 0.5
    };
    let mut color = Vec::new();
    let mut albedo = Vec::new();
    let normal = vec![[0.0, 0.0, 1.0]; (w * h) as usize];
    for _y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 0.2 } else { 0.8 };
            let v = (base + noise() * 0.3_f32).max(0.0);
            color.push([v; 3]);
            albedo.push([base; 3]);
        }
    }
    let before = color.clone();
    denoise_buffers(&mut color, &albedo, &normal, w, h).unwrap();
    let error = |img: &[[f32; 3]]| -> f32 {
        img.iter()
            .zip(&albedo)
            .map(|(c, a)| (c[0] - a[0]).powi(2))
            .sum::<f32>()
            / img.len() as f32
    };
    assert!(
        error(&color) < error(&before) / 4.0,
        "{} vs {}",
        error(&color),
        error(&before)
    );
    // Columns either side of the edge stay apart.
    let row = (h / 2 * w) as usize;
    let left = color[row + (w / 2) as usize - 1][0];
    let right = color[row + (w / 2) as usize][0];
    assert!(right - left > 0.4, "{left} {right}");
}
