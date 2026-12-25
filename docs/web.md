# Froxel in the browser

The browser version is the same editor, compiled to WebAssembly. It runs on
the device: the page loads its own files and nothing else, and no model
leaves the browser (see [PRIVACY.md](../PRIVACY.md)).

Open it at <https://theromis.github.io/Froxel/app/>.

- [What works](#what-works)
- [Files](#files)
- [Keys](#keys)
- [Build and try it](#build-and-try-it)
- [Put it on a site](#put-it-on-a-site)
- [How it works](#how-it-works)

## What works

Everything that the window does works here too: the tools, bones, clips,
modifiers, scripts, the model library, Sprite Studio, mesh import, glTF
export, and Render mode. A narrow window or a touch screen gets the phone's
layout.

| Browser | Edit view | Render mode |
|---|---|---|
| with WebGPU | on the GPU | on the GPU |
| with WebGL 2 only | on the GPU | on the processor, as a small preview |

A browser gives a page WebGPU only over HTTPS or from `localhost`. Where it
has none, Froxel uses WebGL 2 by itself; `?webgl` at the end of the address
asks for that on purpose.

Not in the browser:

- The MCP server, the `--control` port, the Godot and Blender bridge, and the
  command line. A page cannot listen for connections.
- Projects and **Bake scene…**, which read folders of files.
- Open Image Denoise and CLIP. Denoise uses the edge-aware filter.
- MP4 and WebM videos of a sprite sheet, which need ffmpeg. An animated GIF,
  WebP, or PNG works.

A page has one thread. What the desktop app does on others (a script, a stack
of modifiers, a sprite sheet) holds the page still until it is done.

## Files

A page cannot write to a disk. Froxel keeps documents, settings, and recovery
copies in the browser's own storage, for this site only.

- **Open…** and a dropped file copy the model into that storage. A second
  model of the same name becomes `frog 2.vox`; the same file again does not.
- **Save** writes to that storage. **Save As…** asks for a name in the window.
- **File > Your files** lists what is kept there, to open, download, or delete.
- **File > Download** hands out the open document as a `.vox` file.
- Exports, renders, and sprite sheets are downloads. An export of several
  files is one `.zip`.
- A page reads only the files that you pick, so a panel's field for a picture
  or a mesh shows a name instead of taking a path: **…** beside it picks one.
- **Import Mesh…** needs everything a `.gltf` or an `.obj` names beside
  itself: pick its `.bin`, `.mtl`, and textures together with it. A `.glb`
  has them inside. **Light presets…** needs the LUT images that its presets
  name in the same way.

Clearing the site's data deletes these files, and so does closing a private
window. Safari deletes them after seven days of browsing without a visit to
the site, and any browser may when the disk is nearly full. Froxel asks the
browser to keep them, which it may refuse. Download what you want to keep.

Two tabs share the files, and a save in one shows in the other's lists. Each
has a document of its own; the last save of a file is the one that stays.
Unsaved work comes back as on the desktop: a recovery copy is written every
45 seconds, and when the tab is hidden or closed. The next start offers it,
unless the tab that wrote it is still open.

## Keys

The shortcuts are those of the desktop, except for three that belong to the
browser:

| Command | Here |
|---|---|
| New | Alt+N |
| New Object | Alt+Shift+N |
| Sprite Studio… | Alt+P |

On a Mac, Alt is the Option key.

## Build and try it

```sh
rustup target add wasm32-unknown-unknown
python3 tools/build_web.py --serve 8080
```

Then open <http://localhost:8080>. The script needs Python 3.12 or newer; the
`python3` that comes with macOS is older. It fills `dist/web`:

- It compiles the program with `tools/public_build.py`, which removes this
  machine's paths from it and checks it for private text.
- It runs [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen), which
  writes the JavaScript around the program. The tool has to be the version in
  `Cargo.lock`, so the script downloads the official program for it once,
  checks its SHA-256, and keeps it in `~/.cache/froxel/wasm-bindgen`. Pass
  `--wasm-bindgen PATH` to use one that is installed. After `cargo update`
  moves wasm-bindgen, add the digests of the new version to the script.
- It adds the page in `web/`, the icons, and `licenses.txt`, the licences of
  everything that is in the program.

`--zip FILE` packs the folder, `--no-build` only serves or packs it, and
`--target-dir DIR` moves Cargo's files. A quick check of the code alone:

```sh
cargo check --bin froxel --target wasm32-unknown-unknown
```

Then use the built page in a Chrome that shows no window. The script draws,
saves, exports, and reloads, and checks what two tabs do with the same files:

```sh
CHROME_PATH="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  python3 tests/web_page.py
```

Always name `--bin froxel`: the Android library in `Cargo.toml` would write
another `froxel.wasm` over it. If Cargo comes from Homebrew, put
`~/.cargo/bin` first in `PATH`, since only rustup's toolchain has the target;
the script does that itself.

## Put it on a site

The public page is <https://theromis.github.io/Froxel/app/>, in the same GitHub Pages site as
the apt repository. [releasing.md](releasing.md#browser-version) says how it
gets there. That address stays: the files people saved belong to it.

Any web server can hand out the folder. It needs no special headers, only
HTTPS: without it a page gets no WebGPU and cannot tell which tabs are open.
Let the server compress the files. The program is about 25 MB, and 8 MB
with gzip.

The build's files have the version in their names, so an old script never
meets a new program in a cache. `index.html` must not be cached for long.

**Choose the address once.** A browser keeps files for an origin (the scheme,
host, and port), so people who open Froxel at another host later do not see
the files they saved. Everything on one host shares the storage: the database
is called `froxel`.

Opening `index.html` from a disk does not work. A browser loads no program
from a `file:` address, and the page says so.

## How it works

The window's code is the desktop's. What a page has no equivalent for goes
through a few modules with the same names on every platform:

| Module | On a desktop or phone | In a browser |
|---|---|---|
| `src/fs.rs` | `std::fs` and `tempfile` | files in memory (`src/fs/memory.rs`) |
| `src/clock.rs` | `std::time` | `web-time` |
| `src/job.rs` | a named thread | work that runs once the window has drawn that it is busy |
| `src/background.rs` | a thread | a future between two frames |
| `src/state/dialog.rs` | a system dialog, which answers at once | the browser's file picker, which answers later |

Shared code must not ask `std` for files, times, threads, or processes: that
compiles for a browser and then fails when it runs. `tests/web.rs` reads the
sources and names the line that does.

- `src/web.rs` starts the page and holds what the window asks of a browser.
  `web/page.js` is its JavaScript side.
- `src/web/storage.rs` reads the kept files (`/Support` and `/Documents`)
  from IndexedDB when the page opens, and writes what a frame changed when it
  ends: a transaction for each file, so one that the browser refuses does not
  stop the others. Froxel says so, tries that file again every 30 seconds,
  and until then counts the document as unsaved. `src/fs/writes.rs` keeps the
  books: which files were sent, what the browser answered, and which recovery
  copy may go because a newer one is stored.
- A file that the browser cannot read is named when the page opens and stays
  where it is. A recovery copy like that is deleted after seven days.
- `src/web/files.rs` brings picked and dropped files in, and downloads what
  an export wrote.
- `src/mobile/fit.rs` picks the phone's layout by the size of the page.
- `web/start.js` loads the program, shows its progress, and says why when it
  cannot start. A Rust panic and a lost GPU end there too.
- The page's Content Security Policy lets it load only its own files.
- The browser input fixes in eframe are listed in
  [vendor/README.md](../vendor/README.md).

`trace.wgsl` is the same shader on every platform. Nothing on the page's
thread may wait for the GPU, so Save Render and Bloom read their pixels over
the next frames (`Readback` in `src/trace_gpu.rs`). A software GPU, one without
compute shaders, or a scene larger than its buffers falls back to the
processor.
