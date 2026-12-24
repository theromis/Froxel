// What Froxel asks of the browser that is shorter to say in JavaScript than
// through web-sys: storage, locks, file pickers, and downloads. `src/web.rs`
// declares these functions; wasm-bindgen copies this file beside the build.

const DATABASE = "froxel";
const FILES = "files";

let database = null;
let opening = null;
let channel = null;
// The stored files were read. A page that could not read them does not write
// over what nobody has seen.
let loaded = false;
// This tab, as the owner of the files it writes under `ownedFolder`.
let tab = "";
let ownedFolder = "";

const done = (request) =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

const finished = (transaction) =>
  new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    // Firefox and Safari refuse a file at its request, before the transaction
    // has an error of its own.
    transaction.onerror = (event) => reject(event.target.error);
    transaction.onabort = () =>
      reject(transaction.error ?? new Error("the write was stopped"));
  });

async function openDatabase() {
  const request = indexedDB.open(DATABASE, 1);
  request.onupgradeneeded = () => request.result.createObjectStore(FILES);
  const opened = await done(request);
  // Another tab brings a newer layout: let it, and stop writing here.
  opened.onversionchange = () => {
    opened.close();
    database = null;
  };
  // The site's data was cleared, or the browser's storage was restarted.
  opened.onclose = () => {
    database = null;
  };
  database = opened;
}

// Open the database, also again after the browser has closed it. There is
// one attempt at a time, so what waits for it goes on in order.
function connect() {
  opening ??= openDatabase().finally(() => {
    opening = null;
  });
  return opening;
}

const lockName = (owner) => `froxel-tab-${owner}`;

// Hold this tab's lock until the page is left. A page kept for the Back
// button counts as closed, since nobody may ever go back to it.
async function holdLock() {
  try {
    await new Promise((held, refused) => {
      navigator.locks
        .request(lockName(tab), () => {
          held();
          return new Promise((free) => addEventListener("pagehide", free, { once: true }));
        })
        .catch(refused);
    });
  } catch {
    // A page in a sandboxed frame has no locks.
  }
}

// Without locks (an insecure page) every tab counts as closed.
async function takeTab() {
  const random = crypto.getRandomValues(new Uint8Array(12));
  tab = Array.from(random, (byte) => byte.toString(16).padStart(2, "0")).join("");
  if (!navigator.locks) return;
  await holdLock();
  addEventListener("pageshow", (event) => event.persisted && holdLock());
}

async function runningTabs() {
  try {
    const { held } = await navigator.locks.query();
    return new Set(held.map((lock) => lock.name));
  } catch {
    return new Set();
  }
}

// Give the files [path, file] another owner, in one transaction, so two tabs
// that open at once do not both get them. One whose owner is not what `file`
// says any more stays as it is. Returns the others.
async function pass(owned, owner) {
  const transaction = database.transaction(FILES, "readwrite");
  const files = transaction.objectStore(FILES);
  const passed = [];
  for (const [path, file] of owned) {
    files.get(path).onsuccess = ({ target }) => {
      if (target.result?.owner !== file.owner) return;
      files.put({ ...target.result, owner }, path);
      passed.push([path, target.result]);
    };
  }
  await finished(transaction);
  return passed;
}

// Let go of this tab's files at `paths`: the next tab that opens gets them.
export async function release(paths) {
  try {
    if (!database) await connect();
    await pass(paths.map((path) => [path, { owner: tab }]), "");
  } catch {
    // They stay this tab's until it is closed.
  }
}

// The files at `paths`: null for one the browser cannot read, undefined for
// one that is gone. Each has a transaction of its own, which a damaged file
// ends.
async function read(paths) {
  const opened = database;
  const get = (path) => done(opened.transaction(FILES).objectStore(FILES).get(path));
  const files = await Promise.all(paths.map((path) => get(path).catch(() => null)));
  if (database !== opened) throw new Error("the browser closed its storage");
  return files;
}

// Every stored file as [path, bytes, milliseconds], with null for the bytes
// of one the browser cannot read. A file under `owned` belongs to the tab
// that wrote it: one whose tab still runs stays out, and the others become
// this tab's.
export async function load(owned) {
  ownedFolder = owned;
  await takeTab();
  await connect();
  const names = await done(database.transaction(FILES).objectStore(FILES).getAllKeys());
  const files = new Map();
  const add = async (paths) =>
    (await read(paths)).forEach((file, i) => files.set(paths[i], file));
  await add(names);
  const unread = names.filter((path) => files.get(path) === null);
  if (unread.length) {
    // They are damaged, or the browser has lost the connection without a
    // word, as Safari does. A new one tells.
    database.close();
    await connect();
    await add(unread);
  }
  const running = await runningTabs();
  const found = [];
  const left = [];
  for (const [path, file] of files) {
    if (file === undefined) continue;
    if (!file?.bytes) found.push([path, null, 0]);
    else if (!path.startsWith(owned)) found.push([path, file.bytes, file.time]);
    else if (!running.has(lockName(file.owner))) left.push([path, file]);
  }
  // A full storage does not take the new owner. Two tabs may then offer the
  // same copy, which is better than none.
  const copies = left.length ? await pass(left, tab).catch(() => left) : [];
  for (const [path, file] of copies) found.push([path, file.bytes, file.time]);
  loaded = true;
  if ("BroadcastChannel" in globalThis) channel = new BroadcastChannel(DATABASE);
  return found;
}

// Write one file, or take it away when `bytes` is null. `answer` gets the
// error's text, or null. Each file has a transaction of its own: a browser
// that has no room for one still takes the others.
export function store(path, bytes, time, answer) {
  const failed = (error) => answer(String(error?.message || error));
  if (!loaded) return failed("the browser gives this page no storage");
  if (!database) {
    connect().then(() => store(path, bytes, time, answer), failed);
    return;
  }
  try {
    const transaction = database.transaction(FILES, "readwrite");
    const files = transaction.objectStore(FILES);
    const owned = path.startsWith(ownedFolder);
    if (!bytes) files.delete(path);
    else files.put(owned ? { bytes, time, owner: tab } : { bytes, time }, path);
    finished(transaction).then(() => {
      if (!owned) channel?.postMessage(path);
      answer(null);
    }, failed);
    // The page may be closing: do not wait for it to come back to this.
    transaction.commit?.();
  } catch (error) {
    failed(error);
  }
}

// `changed` gets a file that another tab wrote, as `load` lists them, with
// null for the bytes of a deleted one.
export function watch(changed) {
  if (!channel) return;
  channel.onmessage = async ({ data: path }) => {
    try {
      if (!database) await connect();
      const file = await done(database.transaction(FILES).objectStore(FILES).get(path));
      changed([path, file?.bytes ?? null, file?.time ?? 0]);
    } catch {
      // The next start reads it.
    }
  };
}

// Ask the browser not to clear this site's storage by itself.
export function persist() {
  navigator.storage?.persist?.().catch(() => {});
}

// Ask for files. `accept` is what an <input> takes, or "" for any file.
// `picked` gets [[name, bytes], ...]; nothing is called when the person
// cancels. A browser opens its file dialog only from a click or a key press
// it saw; without one, `label` and `cancel` name the buttons of a small
// dialog that gives it the click.
export function pick(accept, multiple, label, cancel, picked, failed) {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = accept;
  input.multiple = multiple;
  input.hidden = true;
  document.body.append(input);
  input.addEventListener("cancel", () => input.remove());
  input.addEventListener("change", async () => {
    input.remove();
    try {
      const files = await Promise.all(
        Array.from(input.files, async (file) => [
          file.name,
          new Uint8Array(await file.arrayBuffer()),
        ]),
      );
      if (files.length) picked(files);
    } catch (error) {
      failed(String(error?.message ?? error));
    }
  });
  try {
    if (navigator.userActivation && !navigator.userActivation.isActive) {
      throw new Error("no click");
    }
    input.showPicker ? input.showPicker() : input.click();
  } catch {
    const dialog = document.createElement("dialog");
    const button = (text, act) => {
      const made = document.createElement("button");
      made.textContent = text;
      made.addEventListener("click", () => {
        dialog.close();
        act();
      });
      dialog.append(made);
    };
    button(label, () => input.click());
    button(cancel, () => input.remove());
    dialog.addEventListener("cancel", () => input.remove());
    dialog.addEventListener("close", () => {
      dialog.remove();
      focus();
    });
    document.body.append(dialog);
    dialog.showModal();
  }
}

export function download(name, bytes) {
  const url = URL.createObjectURL(new Blob([bytes]));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.hidden = true;
  document.body.append(link);
  link.click();
  link.remove();
  // Safari reads the address after the click has returned.
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export const canvas = () => document.getElementById("froxel");

// The keyboard goes to what has focus.
export function focus() {
  canvas()?.focus({ preventScroll: true });
}

// A mouse, a trackpad, or a pen: something finer than a finger.
export const finePointer = () => matchMedia("(any-pointer: fine)").matches;

// The window's size, before the editor measures it.
export const width = () => innerWidth;
export const height = () => innerHeight;

// The languages the person reads, best first, as "de-AT,de,en".
export const languages = () => (navigator.languages ?? [navigator.language]).join();

// The part of the address after "?".
export const query = () => location.search.slice(1);

// When the browser has shown what is drawn now.
export const painted = () =>
  new Promise((shown) => requestAnimationFrame(() => requestAnimationFrame(shown)));

export function title(text) {
  document.title = text;
}

// "2026-12-24 09:05" in the person's time zone.
export function localTime(milliseconds) {
  const at = new Date(milliseconds);
  const two = (number) => String(number).padStart(2, "0");
  return (
    `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())} ` +
    `${two(at.getHours())}:${two(at.getMinutes())}`
  );
}

let unsaved = false;

// While `value` is true the browser asks before it closes the page.
export function guard(value) {
  unsaved = value;
}

// The editor has started: the page takes its own text away.
export function started() {
  document.documentElement.dataset.froxel = "started";
  // WebGL 2; WebGPU tells the editor itself.
  canvas().addEventListener("webglcontextlost", () =>
    stopped("The browser took the GPU away."),
  );
  // After eframe's own listener, which saves and calls `guard`. An editor
  // that has stopped has nothing left to save.
  addEventListener("beforeunload", (event) => {
    const runs = document.documentElement.dataset.froxel === "started";
    if (unsaved && runs) event.preventDefault();
  });
}

// The editor cannot go on. `reason` is for a bug report.
export function stopped(reason) {
  document.documentElement.dataset.froxel = "stopped";
  const place = document.getElementById("reason");
  if (place && !place.textContent) place.textContent = reason;
}
