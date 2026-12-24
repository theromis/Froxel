//! Loopback bridge for Godot and Blender.
//!
//! `froxel bridge` and `froxel --bridge PORT` speak the same protocol: one
//! JSON object per line on `127.0.0.1`. A client asks for script parameters,
//! sends a new set, and receives a glTF of the document. The client never
//! supplies a path. The session file is the only secret, and it is mode
//! 0600 on Unix.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::script::{ParamValue, SCRIPT_TIMEOUT};
use crate::state::Session;

pub const DEFAULT_PORT: u16 = 29771;
const MAX_FRAME: usize = 65_536;
const KEPT_RESULTS: usize = 8;
/// Clients served at once. Each one has its own thread.
const MAX_CLIENTS: usize = 8;
/// A connection has this long, in all, to send a request that passes the
/// token check. Until then a silent or trickling peer holds a client slot.
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
/// Every script of one evaluate shares `SCRIPT_TIMEOUT`. The reply wait adds
/// this much for a job queued behind the editor and for the glTF export, so
/// a run that ends in time is never answered with a timeout.
const REPLY_MARGIN: Duration = Duration::from_secs(60);
pub const REPLY_TIMEOUT: Duration = SCRIPT_TIMEOUT.saturating_add(REPLY_MARGIN);

#[derive(Debug)]
pub enum Op {
    Describe,
    Evaluate(Map<String, Value>),
    /// How many times the document was saved, for a client's refresh on save.
    Status,
    /// The glb of the document as it is: no values, no script run.
    Export,
}

pub struct BridgeJob {
    pub id: i64,
    pub op: Op,
    pub reply: Sender<Result<Value, String>>,
}

pub struct BridgeServer {
    pub port: u16,
    pub session_path: PathBuf,
    pub root: PathBuf,
    jobs: Receiver<BridgeJob>,
    wake: Arc<Mutex<Option<egui::Context>>>,
    shutdown: Arc<AtomicBool>,
}

impl BridgeServer {
    pub fn start(port: u16) -> io::Result<Self> {
        Self::launch(port, AUTH_TIMEOUT, REPLY_TIMEOUT)
    }

    fn launch(port: u16, auth_timeout: Duration, reply_timeout: Duration) -> io::Result<Self> {
        let token = random_token()?;
        // The directory name is its own random value: a listing of a shared
        // temp directory reveals nothing of the token.
        let root = std::env::temp_dir().join(format!("froxel-bridge-{}", &random_token()?[..16]));
        let _guard = DirGuard(root.clone());
        fs::create_dir(&root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        crate::sandbox::check_port("bridge")?;
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let port = listener.local_addr()?.port();
        let session_path = root.join("session.json");
        write_private(
            &session_path,
            &serde_json::to_vec(&json!({
                "v": 1,
                "host": "127.0.0.1",
                "port": port,
                "token": token,
                "root": root.display().to_string(),
            }))
            .map_err(|err| io::Error::other(err.to_string()))?,
        )?;
        let (tx, jobs) = mpsc::channel();
        let wake = Arc::new(Mutex::new(None));
        let shutdown = Arc::new(AtomicBool::new(false));
        let wake_thread = wake.clone();
        let shutdown_thread = shutdown.clone();
        thread::Builder::new()
            .name("froxel-bridge".into())
            .spawn(move || {
                accept_loop(
                    listener,
                    token,
                    auth_timeout,
                    reply_timeout,
                    tx,
                    wake_thread,
                    shutdown_thread,
                )
            })?;
        remove_on_signal(root.clone());
        eprintln!("bridge listening on 127.0.0.1:{port}");
        eprintln!("FROXEL_SESSION={}", session_path.display());
        let _ = std::io::stderr().flush();
        std::mem::forget(_guard);
        Ok(Self {
            port,
            session_path,
            root,
            jobs,
            wake,
            shutdown,
        })
    }

    pub fn bind_context(&self, ctx: &egui::Context) {
        *self.wake.lock().expect("bridge wake") = Some(ctx.clone());
    }

    pub fn poll(&self) -> Vec<BridgeJob> {
        let mut jobs = Vec::new();
        while let Ok(job) = self.jobs.try_recv() {
            jobs.push(job);
        }
        jobs
    }

    /// Block until a client request arrives. `Ok(None)` is a timeout.
    /// `Err` means the listener thread has gone.
    pub fn wait(&self, timeout: Duration) -> Result<Option<BridgeJob>, ()> {
        match self.jobs.recv_timeout(timeout) {
            Ok(job) => Ok(Some(job)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(()),
        }
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_millis(200),
        );
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Ctrl-C and SIGTERM skip `Drop`, which would leave the session directory
/// and its token behind. The handler only sets a flag; a thread removes the
/// directory and exits with the usual status for an interrupted process.
#[cfg(unix)]
fn remove_on_signal(root: PathBuf) {
    static STOP: AtomicBool = AtomicBool::new(false);
    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }
    let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
    let _ = thread::Builder::new()
        .name("froxel-bridge-signal".into())
        .spawn(move || loop {
            if STOP.load(Ordering::SeqCst) {
                let _ = fs::remove_dir_all(&root);
                std::process::exit(130);
            }
            thread::sleep(Duration::from_millis(100));
        });
}

/// Windows has no handler here: Ctrl-C ends the process and the directory
/// stays in the temp folder.
#[cfg(not(unix))]
fn remove_on_signal(_root: PathBuf) {}

struct DirGuard(PathBuf);

impl Drop for DirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(args: &[String]) -> i32 {
    match run_args(args) {
        Ok(None) => 0,
        Ok(Some(serve_args)) => match serve(&serve_args) {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("{err}");
                1
            }
        },
        Err(err) => {
            eprintln!("{err}");
            2
        }
    }
}

pub(crate) struct ServeArgs {
    port: u16,
    input: PathBuf,
    color_atlas: bool,
    ao_strength: f32,
    ao_radius: u32,
    ao_target: crate::export::AoTarget,
    bake: Option<crate::export::bake::Bake>,
}

fn run_args(args: &[String]) -> Result<Option<ServeArgs>, String> {
    let mut port = DEFAULT_PORT;
    let mut input = None;
    let mut color_atlas = false;
    let mut ao_strength = 0.0;
    let mut ao_radius = DEFAULT_AO_RADIUS;
    let mut ao_target = crate::export::AoTarget::Auto;
    let mut bake = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            "--port" => {
                index += 1;
                let text = args
                    .get(index)
                    .filter(|s| !s.starts_with('-'))
                    .ok_or_else(|| "--port needs a port".to_string())?;
                port = text
                    .parse()
                    .map_err(|_| format!("port `{text}` is not a number"))?;
            }
            "--input" => {
                index += 1;
                let text = args
                    .get(index)
                    .filter(|s| !s.starts_with('-'))
                    .ok_or_else(|| "--input needs a .vox path".to_string())?;
                input = Some(PathBuf::from(text));
            }
            "--color-atlas" => color_atlas = true,
            "--ao" => {
                index += 1;
                ao_strength = parse_ao_strength(args.get(index).map(String::as_str))?;
            }
            "--ao-radius" => {
                index += 1;
                ao_radius = parse_ao_radius(args.get(index).map(String::as_str))?;
            }
            "--ao-target" => {
                index += 1;
                ao_target = parse_ao_target(args.get(index).map(String::as_str))?;
            }
            "--bake" => {
                index += 1;
                let value = parse_bake(args.get(index).map(String::as_str))?;
                bake = crate::export::bake::Bake::parse(Some(&value))?;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        index += 1;
    }
    let Some(input) = input else {
        print_help();
        return Err("missing --input".into());
    };
    Ok(Some(ServeArgs {
        port,
        input,
        color_atlas,
        ao_strength,
        ao_radius,
        ao_target,
        bake,
    }))
}

/// `ao_radius` when a caller turns occlusion on without one.
pub const DEFAULT_AO_RADIUS: u32 = 3;

/// `--ao STRENGTH`, 0..1.
pub fn parse_ao_strength(text: Option<&str>) -> Result<f32, String> {
    let text = text.ok_or("--ao needs a strength from 0 to 1")?;
    text.parse::<f32>()
        .ok()
        .filter(|value| (0.0..=1.0).contains(value))
        .ok_or_else(|| format!("--ao `{text}` is not a strength from 0 to 1"))
}

/// `--ao-target vertex|texture|both|auto`.
pub fn parse_ao_target(text: Option<&str>) -> Result<crate::export::AoTarget, String> {
    let names = crate::export::AoTarget::NAMES;
    let text = text.ok_or_else(|| format!("--ao-target needs {names}"))?;
    crate::export::AoTarget::parse(text)
        .ok_or_else(|| format!("--ao-target `{text}` is not {names}"))
}

/// `--ao-radius CELLS`, 0..=8.
pub fn parse_ao_radius(text: Option<&str>) -> Result<u32, String> {
    let max = crate::export::occlusion::MAX_RADIUS;
    let text = text.ok_or("--ao-radius needs a number of cells")?;
    text.parse::<u32>()
        .ok()
        .filter(|value| *value <= max)
        .ok_or_else(|| format!("--ao-radius `{text}` is not a whole number from 0 to {max}"))
}

/// `--bake JSON`: the export option `bake`, as a JSON object or the path of
/// a file holding one.
pub fn parse_bake(text: Option<&str>) -> Result<Value, String> {
    let text = text.ok_or("--bake needs a JSON object or a JSON file")?;
    let source = if text.trim_start().starts_with('{') {
        text.to_string()
    } else {
        std::fs::read_to_string(text).map_err(|err| format!("Could not read {text}: {err}"))?
    };
    serde_json::from_str(&source).map_err(|err| format!("--bake is not JSON: {err}"))
}

fn print_help() {
    eprintln!(
        "\
usage: froxel bridge --input <file.vox> [--port PORT] [--color-atlas]
                     [--ao STRENGTH] [--ao-radius CELLS]
                     [--ao-target vertex|texture|both] [--bake JSON|FILE]

Listens on 127.0.0.1. PORT defaults to {DEFAULT_PORT}; 0 picks a free port.
Prints FROXEL_SESSION=<path> and serves that .vox until the process stops.
--color-atlas merges faces across palette slots and paints the cells into a
per-mesh colour atlas, as the export_mesh option colorAtlas.
--ao bakes ambient occlusion (0..1, default 0 = off) into COLOR_0, and
--ao-radius sets its hemisphere reach in cells (0..8, default 3), and
--ao-target where it goes (texture with --color-atlas, else vertex), as the
export_mesh options aoStrength, aoRadius and aoTarget.
--bake paints ray-traced occlusion and a sun with shadows into the atlas (needs
--color-atlas), as the export_mesh option bake: a JSON object or a JSON file.
Godot and Blender connect with the session file. See docs/bridges.md."
    );
}

fn serve(args: &ServeArgs) -> Result<(), String> {
    let mut session = open_input(args)?;
    if let Some(note) = session.scene_shift_note() {
        eprintln!("{note}");
    }
    let mut stamp = file_stamp(&args.input);
    let server = BridgeServer::start(args.port).map_err(|err| err.to_string())?;
    loop {
        let job = server.wait(Duration::from_secs(1));
        // The input saved by another program counts as a save of this
        // document: it is read again before the next request.
        reload_if_saved(&mut session, args, &mut stamp);
        match job {
            Ok(Some(job)) => {
                let result = dispatch(&mut session, &server.root, job.id, &job.op);
                let _ = job.reply.send(result);
            }
            Ok(None) => {}
            Err(()) => return Err("bridge stopped".into()),
        }
    }
}

fn open_input(args: &ServeArgs) -> Result<Session, String> {
    let mut session = Session::new();
    session.read_vox(&args.input, false)?;
    session.export.color_atlas = args.color_atlas;
    session.export.ao_strength = args.ao_strength;
    session.export.ao_radius = args.ao_radius;
    session.export.ao_target = args.ao_target;
    session.export.bake = args.bake.clone();
    Ok(session)
}

/// The input's modification time and length, `None` while it cannot be read.
pub(crate) fn file_stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Open the input again when its stamp changed, keeping the save count and
/// adding one. A file that does not open keeps the document as it was and
/// is reported once.
pub(crate) fn reload_if_saved(
    session: &mut Session,
    args: &ServeArgs,
    stamp: &mut Option<(std::time::SystemTime, u64)>,
) {
    let now = file_stamp(&args.input);
    if now.is_none() || now == *stamp {
        return;
    }
    *stamp = now;
    match open_input(args) {
        Ok(mut fresh) => {
            fresh.saves = session.saves + 1;
            *session = fresh;
            eprintln!("Reloaded {}", args.input.display());
        }
        Err(err) => eprintln!("Kept the open document: {err}"),
    }
}

/// Apply one request. `Ok` is the reply without `v` and `id`.
pub fn dispatch(session: &mut Session, root: &Path, id: i64, op: &Op) -> Result<Value, String> {
    match op {
        Op::Describe => Ok(json!({
            "op": "schema",
            "parameters": parameters(session),
            // Which Froxel answered, for a client to tell a version skew
            // from a bug; the protocol itself is still `v` 1.
            "server": env!("CARGO_PKG_VERSION"),
        })),
        Op::Evaluate(values) => evaluate(session, root, id, values),
        Op::Status => Ok(json!({
            "op": "status",
            "saves": session.saves,
            "unsaved": session.has_unsaved_changes(),
        })),
        Op::Export => {
            let path = root.join(format!("result-{id}.glb"));
            crate::export::export_with(session, &path, &export_options(session))?;
            prune_results(root);
            let path = path.to_str().ok_or("result path is not utf-8")?;
            Ok(json!({"op": "result", "path": path}))
        }
    }
}

/// The Export panel's options, as File > Export Mesh uses them.
fn export_options(session: &Session) -> crate::export::MeshExport {
    crate::export::MeshExport {
        vertex_colors: session.export.vertex_colors,
        merge: session.export.merge,
        export_hidden: session.export.export_hidden,
        split_objects: session.export.split_objects,
        object_pivots: session.export.object_pivots,
        color_atlas: session.export.color_atlas,
        ao_strength: session.export.ao_strength,
        ao_radius: session.export.ao_radius,
        ao_target: session.export.ao_target,
        bake: session.export.bake.clone(),
        game_view: session.export.game_view.clone(),
        bevel: session.export.bevel,
        face_uv: session.export.face_uv,
    }
}

fn parameters(session: &Session) -> Vec<Value> {
    let mut out = Vec::new();
    for (index, object) in session.objects.iter().enumerate() {
        for param in &object.script.params {
            let mut max_len = None;
            let (kind, value, min, max) = match &param.value {
                &ParamValue::Float { value, min, max } => {
                    ("float", json!(value), Some(json!(min)), Some(json!(max)))
                }
                &ParamValue::Int { value, min, max } => {
                    ("int", json!(value), Some(json!(min)), Some(json!(max)))
                }
                &ParamValue::Bool(value) => ("bool", json!(value), None, None),
                &ParamValue::Color([r, g, b]) => (
                    "color",
                    json!([
                        f64::from(r) / 255.0,
                        f64::from(g) / 255.0,
                        f64::from(b) / 255.0
                    ]),
                    None,
                    None,
                ),
                ParamValue::Floats {
                    values,
                    width,
                    min,
                    max,
                    max_len: len,
                } => {
                    max_len = Some(*len);
                    (
                        crate::script::list_kind(*width),
                        crate::script::floats_json(values, *width),
                        Some(json!(min)),
                        Some(json!(max)),
                    )
                }
            };
            let mut spec = json!({
                "id": format!("{index}/{}", param.name),
                "name": param.name,
                "object": index,
                "objectName": object.name,
                "type": kind,
                "value": value,
            });
            if let (Some(min), Some(max)) = (min, max) {
                spec["min"] = min;
                spec["max"] = max;
            }
            if let Some(max_len) = max_len {
                spec["maxLen"] = json!(max_len);
            }
            out.push(spec);
        }
    }
    out
}

fn evaluate(
    session: &mut Session,
    root: &Path,
    id: i64,
    values: &Map<String, Value>,
) -> Result<Value, String> {
    evaluate_within(session, root, id, values, SCRIPT_TIMEOUT)
}

/// The scripts of all objects share `budget`, so the reply wait in
/// `serve_conn` bounds the whole run.
fn evaluate_within(
    session: &mut Session,
    root: &Path,
    id: i64,
    values: &Map<String, Value>,
    budget: Duration,
) -> Result<Value, String> {
    let deadline = Instant::now() + budget;
    let path = root.join(format!("result-{id}.glb"));
    // One undo step in the window. A rejected value or a failing script
    // leaves the document as it was.
    session.transaction(|session| {
        apply_values(session, values)?;
        let count = session.objects.len();
        for index in 0..count {
            if session.objects[index].script.source.is_empty() {
                continue;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(timed_out("bake", budget));
            }
            // The script's own message would name the leftover seconds.
            session
                .regenerate_script_within(index, Some(left))
                .map_err(|err| {
                    if Instant::now() >= deadline {
                        timed_out("bake", budget)
                    } else {
                        err
                    }
                })?;
        }
        crate::export::export_with(session, &path, &export_options(session))
    })?;
    prune_results(root);
    let path = path.to_str().ok_or("result path is not utf-8")?;
    Ok(json!({"op": "result", "path": path}))
}

pub(crate) fn apply_values(
    session: &mut Session,
    values: &Map<String, Value>,
) -> Result<(), String> {
    let mut grouped: BTreeMap<usize, Vec<(String, ParamValue)>> = BTreeMap::new();
    for (key, value) in values {
        let (index, name) = resolve(session, key)?;
        let spec = session.objects[index]
            .script
            .params
            .iter()
            .find(|param| param.name == name)
            .expect("resolve checks the parameter")
            .value
            .clone();
        let typed = coerce(key, value, &spec)?;
        grouped.entry(index).or_default().push((name, typed));
    }
    for (index, updates) in grouped {
        session.set_script_params(index, &updates)?;
    }
    Ok(())
}

/// `0/radius` selects one object, and so does `wall/radius`, the key a
/// variants manifest writes. A bare name is accepted when only one parameter
/// has it, so a variant file can say `{"radius": 12}`.
fn resolve(session: &Session, key: &str) -> Result<(usize, String), String> {
    if let Some((index, name)) = key.split_once('/') {
        if !name.is_empty() {
            if let Ok(index) = index.parse::<usize>() {
                let found = session.objects.get(index).and_then(|object| {
                    object.script.params.iter().find(|param| param.name == name)
                });
                if found.is_some() {
                    return Ok((index, name.to_string()));
                }
            }
        }
    }
    let mut named = session
        .objects
        .iter()
        .enumerate()
        .filter_map(|(index, object)| {
            let name = key.strip_prefix(object.name.as_str())?.strip_prefix('/')?;
            let has = object.script.params.iter().any(|param| param.name == name);
            has.then(|| (index, name.to_string()))
        });
    if let Some(first) = named.next() {
        if named.next().is_some() {
            return Err(format!(
                "parameter `{key}` is ambiguous: two objects have that name; use index/name"
            ));
        }
        return Ok(first);
    }
    let mut found = None;
    for (index, object) in session.objects.iter().enumerate() {
        if object.script.params.iter().any(|param| param.name == key) {
            if found.is_some() {
                return Err(format!("parameter `{key}` is ambiguous; use object/name"));
            }
            found = Some(index);
        }
    }
    match found {
        Some(index) => Ok((index, key.to_string())),
        None => Err(format!("unknown parameter `{key}`")),
    }
}

fn coerce(key: &str, value: &Value, spec: &ParamValue) -> Result<ParamValue, String> {
    let fail = |message: &str| format!("parameter `{key}`: {message}");
    match spec {
        ParamValue::Bool(_) => match value {
            Value::Bool(flag) => Ok(ParamValue::Bool(*flag)),
            _ => Err(fail("expected bool")),
        },
        ParamValue::Int { min, max, .. } => {
            if !value.is_i64() {
                return Err(fail("expected int"));
            }
            let number = value.as_i64().expect("json integer");
            let number = i32::try_from(number).map_err(|_| fail("outside parameter range"))?;
            if number < *min || number > *max {
                return Err(fail("outside parameter range"));
            }
            Ok(ParamValue::Int {
                value: number,
                min: *min,
                max: *max,
            })
        }
        ParamValue::Float { min, max, .. } => {
            let Some(number) = value.as_f64().filter(|n| n.is_finite()) else {
                return Err(fail("expected number"));
            };
            let number = number as f32;
            if !number.is_finite() || number < *min || number > *max {
                return Err(fail("outside parameter range"));
            }
            Ok(ParamValue::Float {
                value: number,
                min: *min,
                max: *max,
            })
        }
        ParamValue::Color(_) => crate::script::parse_color(value)
            .map(ParamValue::Color)
            .map_err(|err| fail(&err)),
        ParamValue::Floats {
            width,
            min,
            max,
            max_len,
            ..
        } => {
            let values = crate::script::floats_from_json(value, *width)
                .and_then(|values| {
                    crate::script::check_floats(&values, *width, *min, *max, *max_len)
                        .map(|_| values)
                })
                .map_err(|err| fail(&err))?;
            Ok(ParamValue::Floats {
                values,
                width: *width,
                min: *min,
                max: *max,
                max_len: *max_len,
            })
        }
    }
}

fn prune_results(root: &Path) {
    let mut files: Vec<PathBuf> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("glb"))
        .collect();
    files.sort_by(|a, b| {
        let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
        modified(a).cmp(&modified(b)).then_with(|| a.cmp(b))
    });
    if files.len() > KEPT_RESULTS {
        for old in &files[..files.len() - KEPT_RESULTS] {
            let _ = fs::remove_file(old);
        }
    }
}

fn json_i64(value: &Value) -> Option<i64> {
    if value.is_i64() {
        value.as_i64()
    } else {
        None
    }
}

fn parse_request(msg: &Value, token: &str, last_id: i64) -> Result<(i64, Op), String> {
    let version_ok = msg.get("v").and_then(json_i64) == Some(1);
    if !version_ok {
        return Err("unsupported protocol version; this Froxel speaks v 1".into());
    }
    let given = msg.get("token").and_then(Value::as_str).unwrap_or("");
    if !crate::control::same_token(given, token) {
        return Err("invalid token".into());
    }
    let Some(id) = msg.get("id").and_then(json_i64).filter(|id| *id >= 0) else {
        return Err("invalid id".into());
    };
    if id <= last_id {
        return Err("id must increase within connection".into());
    }
    match msg.get("op").and_then(Value::as_str) {
        Some("describe") => Ok((id, Op::Describe)),
        Some("status") => Ok((id, Op::Status)),
        Some("export") => Ok((id, Op::Export)),
        Some("evaluate") => match msg.get("values") {
            Some(Value::Object(values)) => Ok((id, Op::Evaluate(values.clone()))),
            _ => Err("expected values".into()),
        },
        _ => Err("unknown operation".into()),
    }
}

struct Frames {
    buffer: Vec<u8>,
}

impl Frames {
    fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    fn feed(&mut self, data: &[u8]) -> Result<Vec<String>, String> {
        self.buffer.extend_from_slice(data);
        let mut messages = Vec::new();
        while let Some(end) = self.buffer.iter().position(|&byte| byte == b'\n') {
            if end > MAX_FRAME {
                return Err("frame too large".into());
            }
            let mut line: Vec<u8> = self.buffer.drain(..=end).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line.is_empty() {
                continue;
            }
            let text = String::from_utf8(line).map_err(|_| "frame is not utf-8".to_string())?;
            messages.push(text);
        }
        if self.buffer.len() > MAX_FRAME {
            return Err("frame too large".into());
        }
        Ok(messages)
    }
}

fn accept_loop(
    listener: TcpListener,
    token: String,
    auth_timeout: Duration,
    reply_timeout: Duration,
    tx: Sender<BridgeJob>,
    wake: Arc<Mutex<Option<egui::Context>>>,
    shutdown: Arc<AtomicBool>,
) {
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        if shutdown.load(Ordering::Relaxed) {
            break;
        }
        let Ok((conn, _)) = listener.accept() else {
            break;
        };
        if shutdown.load(Ordering::Relaxed) {
            break;
        }
        // Each client is served on its own thread, so Godot holding its
        // connection open does not lock Blender (or a second editor) out.
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
            open.fetch_sub(1, Ordering::SeqCst);
            let mut conn = conn;
            let _ = write_json(
                &mut conn,
                &error_body(
                    -1,
                    &format!("the bridge already serves {MAX_CLIENTS} clients"),
                ),
            );
            continue;
        }
        let token = token.clone();
        let tx = tx.clone();
        let wake = wake.clone();
        let held = open.clone();
        let spawned = thread::Builder::new()
            .name("froxel-bridge-client".into())
            .spawn(move || {
                if let Err(err) = serve_conn(conn, &token, auth_timeout, reply_timeout, &tx, &wake)
                {
                    eprintln!("bridge connection: {err}");
                }
                held.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn serve_conn(
    mut conn: TcpStream,
    token: &str,
    auth_timeout: Duration,
    reply_timeout: Duration,
    tx: &Sender<BridgeJob>,
    wake: &Mutex<Option<egui::Context>>,
) -> io::Result<()> {
    conn.set_nodelay(true)?;
    conn.set_read_timeout(Some(auth_timeout))?;
    let mut write = conn.try_clone()?;
    let mut frames = Frames::new();
    let mut chunk = [0u8; 8192];
    let mut last_id = -1i64;
    let mut authenticated = false;
    let deadline = std::time::Instant::now() + auth_timeout;
    loop {
        if !authenticated {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            conn.set_read_timeout(Some(left))?;
        }
        let read = match conn.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err)
                if !authenticated
                    && matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
            {
                break;
            }
            Err(err) => return Err(err),
        };
        let lines = match frames.feed(&chunk[..read]) {
            Ok(lines) => lines,
            Err(_) => break,
        };
        for line in lines {
            let msg: Value = match serde_json::from_str(&line) {
                Ok(Value::Object(map)) => Value::Object(map),
                _ => return Ok(()),
            };
            match parse_request(&msg, token, last_id) {
                Ok((id, op)) => {
                    last_id = id;
                    if !authenticated {
                        authenticated = true;
                        conn.set_read_timeout(None)?;
                    }
                    let what = match op {
                        Op::Describe => "describe",
                        Op::Evaluate(_) => "bake",
                        Op::Status => "status",
                        Op::Export => "export",
                    };
                    let (reply_tx, reply_rx) = mpsc::channel();
                    if tx
                        .send(BridgeJob {
                            id,
                            op,
                            reply: reply_tx,
                        })
                        .is_err()
                    {
                        return Ok(());
                    }
                    if let Some(ctx) = wake.lock().expect("bridge wake").as_ref() {
                        ctx.request_repaint();
                    }
                    let body = match reply_rx.recv_timeout(reply_timeout) {
                        Ok(Ok(mut value)) => {
                            if let Some(object) = value.as_object_mut() {
                                object.insert("v".into(), json!(1));
                                object.insert("id".into(), json!(id));
                            }
                            value
                        }
                        Ok(Err(message)) => error_body(id, &message),
                        Err(RecvTimeoutError::Timeout) => {
                            error_body(id, &timed_out(what, reply_timeout))
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            error_body(id, &format!("{what} was dropped by Froxel"))
                        }
                    };
                    write_json(&mut write, &body)?;
                }
                Err(message) => {
                    let id = msg
                        .get("id")
                        .and_then(Value::as_i64)
                        .filter(|id| *id >= 0)
                        .unwrap_or(-1);
                    write_json(&mut write, &error_body(id, &message))?;
                    if !authenticated {
                        return Ok(());
                    }
                }
            }
        }
    }
    Ok(())
}

fn timed_out(what: &str, after: Duration) -> String {
    format!("{what} timed out after {} s", after.as_secs_f64())
}

fn error_body(id: i64, message: &str) -> Value {
    json!({"v": 1, "id": id, "op": "error", "message": message})
}

fn write_json(write: &mut TcpStream, body: &Value) -> io::Result<()> {
    let mut text = serde_json::to_string(body).map_err(|err| io::Error::other(err.to_string()))?;
    // The clients drop a frame past MAX_FRAME and close without a word, so
    // a reply too long for them is answered with an error that fits.
    if text.len() > MAX_FRAME {
        let id = body.get("id").and_then(Value::as_i64).unwrap_or(-1);
        let message = format!(
            "the reply is {} bytes, past the {MAX_FRAME}-byte frame limit; use fewer script parameters",
            text.len()
        );
        text = serde_json::to_string(&error_body(id, &message))
            .map_err(|err| io::Error::other(err.to_string()))?;
    }
    write.write_all(text.as_bytes())?;
    write.write_all(b"\n")?;
    write.flush()
}

fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|err| io::Error::other(err.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(bytes)
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes)
    }
}

#[cfg(test)]
#[path = "../tests/bridge.rs"]
mod tests;
