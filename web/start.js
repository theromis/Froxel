// Loads the editor, shows how much of it has arrived, and says why when it
// cannot start or go on. `page.js` is the part the editor itself calls.
// tools/build_web.py fills in the names between at signs.
(async () => {
  // The build's files. The version is in their names, so a script and a
  // program of two versions never meet in a cache.
  const NAME = "@NAME@";
  // The program's bytes. The header has the compressed size.
  const SIZE = Number("@SIZE@");

  const progress = document.getElementById("progress");
  document
    .getElementById("reload")
    .addEventListener("click", () => location.reload());

  // `stopped` in page.js does the same.
  const stopped = (error) => {
    document.documentElement.dataset.froxel = "stopped";
    const place = document.getElementById("reason");
    if (!place.textContent) place.textContent = String(error?.message || error);
  };

  // A trap (no memory left, a stack too deep) ends the program where it is,
  // and no code of the editor runs to say so.
  const watch = (error) => {
    const ours = error?.stack?.includes(NAME) || error?.stack?.includes("wasm");
    if (error instanceof WebAssembly.RuntimeError || (error instanceof RangeError && ours)) {
      stopped(error);
    }
  };
  addEventListener("error", (event) => watch(event.error));
  addEventListener("unhandledrejection", (event) => watch(event.reason));

  if (location.protocol === "file:") {
    return stopped("A browser does not run Froxel from a file. Open the folder through a web server.");
  }
  try {
    const { default: start } = await import(`./${NAME}.js`);
    const program = await fetch(`./${NAME}_bg.wasm`);
    if (!program.ok) throw new Error(`${program.url}: ${program.status}`);
    let arrived = 0;
    const counted = new TransformStream({
      transform(bytes, out) {
        arrived += bytes.length;
        progress.value = Math.min(arrived / SIZE, 1);
        out.enqueue(bytes);
      },
    });
    const headers = { "Content-Type": "application/wasm" };
    await start({
      module_or_path: new Response(program.body.pipeThrough(counted), { headers }),
    });
  } catch (error) {
    stopped(error);
  }
})();
