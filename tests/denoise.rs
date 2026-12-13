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
    let err = denoise_buffers(&mut color, &[[0.0; 3]; 3], &[[0.0; 3]; 4], 2, 2, false).unwrap_err();
    assert!(err.contains("guides"), "{err}");
}

/// A noisy step edge of `w` x `h`: colour, albedo, and normal.
type Field = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 3]>);

fn noisy_edge(w: u32, h: u32) -> Field {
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
    (color, albedo, normal)
}

/// Open Image Denoise flattens noise on a flat field and keeps a step edge,
/// with and without the prefilter passes.
/// Skipped where the library is not found (run tools/fetch_oidn.py).
#[test]
fn open_image_denoise_flattens_noise_and_keeps_an_edge() {
    if !available() {
        eprintln!("Open Image Denoise not found; skipped");
        return;
    }
    for prefilter in [false, true] {
        flattens_and_keeps(prefilter);
    }
}

fn flattens_and_keeps(prefilter: bool) {
    let (w, h) = (64u32, 48u32);
    let (mut color, albedo, normal) = noisy_edge(w, h);
    let before = color.clone();
    denoise_buffers(&mut color, &albedo, &normal, w, h, prefilter).unwrap();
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

/// The filters kept between frames give the frame a fresh device would: a
/// second call of the same size, and one after a call of another size (the
/// filters are built again), match the first byte for byte.
#[test]
fn kept_filters_give_the_same_frame() {
    if !available() {
        eprintln!("Open Image Denoise not found; skipped");
        return;
    }
    let run = |w: u32, h: u32| {
        let (mut color, albedo, normal) = noisy_edge(w, h);
        denoise_buffers(&mut color, &albedo, &normal, w, h, false).unwrap();
        color
    };
    let first = run(40, 30);
    assert_eq!(run(40, 30), first);
    let other = run(24, 18);
    assert_eq!(other.len(), 24 * 18);
    assert_eq!(run(40, 30), first);
}

#[test]
fn only_a_lens_makes_the_guides_noisy() {
    let mut session = crate::state::Session::new();
    assert!(!noisy_guides(&session));
    session.aperture = 0.5;
    assert!(noisy_guides(&session));
}

#[test]
fn the_flatpak_takes_the_oidn_archive_fetch_oidn_pins() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = std::fs::read_to_string(root.join("tools/fetch_oidn.py")).unwrap();
    let manifest =
        std::fs::read_to_string(root.join("packaging/flatpak/com.lonje.Froxel.yml")).unwrap();
    let version = script
        .lines()
        .find_map(|line| line.strip_prefix("VERSION = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("VERSION in fetch_oidn.py");
    let start = script
        .find("\"linux-x86_64\"")
        .expect("linux-x86_64 in fetch_oidn.py");
    let digest = script[start..].split('"').nth(5).expect("its digest");
    assert_eq!(digest.len(), 64, "{digest}");
    let url = format!(
        "https://github.com/RenderKit/oidn/releases/download/v{version}/oidn-{version}.x86_64.linux.tar.gz"
    );
    assert!(
        manifest.contains(&format!("url: {url}")),
        "the Flatpak oidn module is not {url}"
    );
    assert!(
        manifest.contains(&format!("sha256: {digest}")),
        "the Flatpak oidn digest is not {digest}"
    );
    assert!(manifest.contains(&format!("libOpenImageDenoise_core.so.{version}")));
}

#[test]
fn the_source_build_is_the_version_fetch_oidn_installs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let version = |file: &str| {
        let script = std::fs::read_to_string(root.join(file)).unwrap();
        script
            .lines()
            .find_map(|line| line.strip_prefix("VERSION = \""))
            .and_then(|rest| rest.strip_suffix('"'))
            .map(str::to_owned)
            .unwrap_or_else(|| panic!("VERSION in {file}"))
    };
    assert_eq!(
        version("tools/build_oidn.py"),
        version("tools/fetch_oidn.py"),
        "tools/build_oidn.py builds another OIDN than tools/fetch_oidn.py fetches"
    );
}

#[test]
fn the_aarch64_flatpak_builds_the_sources_build_oidn_pins() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = std::fs::read_to_string(root.join("tools/build_oidn.py")).unwrap();
    let manifest =
        std::fs::read_to_string(root.join("packaging/flatpak/com.lonje.Froxel.yml")).unwrap();
    let value = |name: &str| {
        script
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name} = \"")))
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or_else(|| panic!("{name} in build_oidn.py"))
            .to_owned()
    };
    let (version, ispc, tbb) = (value("VERSION"), value("ISPC"), value("TBB"));
    for key in ["\"oidn\"", "\"tbb\"", "\"ispc-linux-aarch64\""] {
        let start = script.find(&format!("{key}: (")).expect(key);
        let mut parts = script[start..].split('"').skip(3);
        let url = parts
            .next()
            .unwrap()
            .replace("{VERSION}", &version)
            .replace("{ISPC}", &ispc)
            .replace("{TBB}", &tbb);
        let digest = parts.nth(1).unwrap();
        assert_eq!(digest.len(), 64, "{key}: {digest}");
        assert!(
            manifest.contains(&format!("url: {url}\n        sha256: {digest}")),
            "the Flatpak has no {url} with {digest}"
        );
    }
}
