//! What the browser build (`docs/web.md`) asks of the shared sources. A
//! browser has no files, clocks, threads, or processes, and `std` builds
//! there all the same: the calls fail or panic only when they run.

use std::path::Path;

/// Files that only a system runs: the command line, MCP, the ports, the
/// Vision Pro app, and what a browser build leaves out.
const NATIVE: &[&str] = &[
    "background.rs",
    "bridge.rs",
    "cli.rs",
    "clock.rs",
    "control.rs",
    "fs.rs",
    "job.rs",
    "mcp.rs",
    "mcp/",
    "native_menu.rs",
    "sandbox.rs",
    "tabletop/",
    "tools/clip.rs",
];

/// A call that fails in a browser, and what the shared code has for it.
const CALLS: &[(&str, &str)] = &[
    ("std::fs", "crate::fs"),
    ("tempfile::", "crate::fs"),
    ("std::env::temp_dir", "crate::fs::temp_dir"),
    ("std::process", "nothing"),
    ("std::thread", "crate::job"),
    ("std::time::Instant", "crate::clock"),
    ("std::time::SystemTime", "crate::clock"),
    (".exists()", "crate::fs::exists"),
    (".try_exists()", "crate::fs::exists"),
    (".canonicalize()", "crate::fs::canonicalize"),
    (".read_dir()", "crate::fs::read_dir"),
    (".read_link()", "crate::fs::read_link"),
    (".symlink_metadata()", "crate::fs::symlink_metadata"),
];

/// The ones that stay, and why no browser gets to them.
const KEPT: &[(&str, &str, &str)] = &[
    ("denoise.rs", ".canonicalize()", "`open` returns before it"),
    ("denoise.rs", ".exists()", "`open` returns before it"),
    ("export/bake.rs", "std::thread", "one core, no thread"),
    ("fs/memory.rs", "std::fs", "the type of an error"),
    ("remote.rs", "std::thread", "`write_in_background`"),
    ("trace/mod.rs", "std::thread", "one core, no thread"),
    ("trace_gpu.rs", "std::thread", "`Headless::new` fails"),
];

/// The lines of `source` that a browser build has, with their numbers: no
/// tests, and nothing under a `cfg` that leaves the browser out. An item ends
/// where `cargo fmt` puts its last brace.
fn shared(source: &str) -> Vec<(usize, &str)> {
    let left_out = |line: &str| {
        line == "#[test]"
            || line.starts_with("#[cfg(test)]")
            || line.starts_with("#[cfg(not(") && line.contains("target_arch = \"wasm32\"")
            || line.starts_with("#[cfg(any(target_os = ")
            || line.starts_with("#[cfg(target_os = ")
    };
    let mut kept = Vec::new();
    let mut lines = source.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        let text = line.trim_start();
        if !left_out(text) {
            if !text.starts_with("//") {
                kept.push((number + 1, line));
            }
            continue;
        }
        let indent = &line[..line.len() - text.len()];
        // The item's other attributes, then the item.
        for (_, line) in lines.by_ref() {
            let text = line.trim_start();
            if text.starts_with("#[") || text.starts_with("//") {
                continue;
            }
            // `) -> u8 {` and `} else {` open what follows them.
            let last = |line: &str| {
                !line.ends_with('{')
                    && line
                        .strip_prefix(indent)
                        .is_some_and(|rest| rest.starts_with(['}', ')', ']']))
            };
            if !text.ends_with([';', ',']) && !text.ends_with('}') {
                lines.by_ref().find(|(_, line)| last(line));
            }
            break;
        }
    }
    kept
}

fn sources(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn shared_code_asks_nothing_a_browser_does_not_have() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut problems = Vec::new();
    let mut used = std::collections::HashSet::new();
    for path in files {
        let name = path.strip_prefix(&root).unwrap().to_string_lossy();
        let name = name.replace('\\', "/");
        let native = |entry: &str| name == entry || entry.ends_with('/') && name.starts_with(entry);
        if NATIVE.iter().any(|entry| native(entry)) {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for (number, line) in shared(&source) {
            for (call, instead) in CALLS.iter().filter(|(call, _)| line.contains(call)) {
                let kept = KEPT
                    .iter()
                    .find(|(file, kept, _)| *file == name && kept == call);
                match kept {
                    Some(kept) => {
                        used.insert(kept);
                    }
                    None => problems.push(format!(
                        "src/{name}:{number}: {call} (use {instead}): {}",
                        line.trim()
                    )),
                }
            }
        }
    }
    let stale = KEPT.iter().filter(|entry| !used.contains(entry));
    problems.extend(stale.map(|(file, call, _)| format!("src/{file} has no {call} any more")));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scan_reads_only_what_a_browser_gets() {
    let source = r#"use std::fs;
#[cfg(test)]
mod tests {
    use std::fs;
}
fn a() {
    // std::fs
    #[cfg(not(target_arch = "wasm32"))]
    return std::fs::exists();
    #[cfg(target_arch = "wasm32")]
    b()
}
#[cfg(test)]
#[path = "x.rs"]
mod more;
#[test]
fn c() {
    if d {
    }
    std::fs
}
fn e() {}
#[cfg(not(any(target_os = "visionos", target_arch = "wasm32")))]
fn main(
    #[cfg(target_os = "android")] app: App,
) -> u8 {
    std::process::exit(0)
}
fn f() {}
"#;
    let lines: Vec<_> = shared(source).into_iter().map(|(at, _)| at).collect();
    assert_eq!(lines, [1, 6, 10, 11, 12, 22, 29]);
}
