#!/usr/bin/env python3
"""Build an offline asset catalog from VOX files and JSON or YAML recipes using the Froxel CLI."""

import argparse
import html
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
RECIPE_SUFFIXES = (".froxel.json", ".froxel.yaml", ".froxel.yml")


def standalone(path):
    return path.name.lower().endswith(RECIPE_SUFFIXES)


def read_recipe(path):
    text = path.read_text(encoding="utf-8-sig")
    try:
        if path.suffix.lower() in (".yaml", ".yml"):
            try:
                if __package__:
                    from . import recipe_yaml
                else:
                    import recipe_yaml
            except ModuleNotFoundError as error:
                raise ValueError("Install PyYAML for YAML recipes: python3 -m pip install PyYAML") from error
            value = recipe_yaml.read(text)
        else:
            value = json.loads(text)
        json.dumps(value, allow_nan=False)
        if not isinstance(value, dict) or set(value) - {"layers", "object", "poses"}:
            raise ValueError("Expected a recipe with optional layers, object and poses")
        if not isinstance(value.get("layers", []), list):
            raise ValueError("layers must be a list")
        return value
    except (ValueError, RecursionError) as error:
        raise ValueError(f"{path}: {error}") from error


def run(binary, source, tool, args=None, *, index=None, output=None):
    command = [str(binary), "run", tool]
    if source:
        command.extend(["--input", str(source)])
    if index is not None:
        command.extend(["--object", str(index)])
    if output:
        command.extend(["--out", str(output)])
    if args:
        command.extend(["--json", json.dumps(args, allow_nan=False)])
    proc = subprocess.run(command, capture_output=True, text=True)
    if proc.returncode:
        raise ValueError(f"{source or tool} / {tool}: {proc.stderr.strip() or proc.stdout.strip()}")
    return json.loads(proc.stdout)


def apply_stack(binary, source, folder, stack):
    """Replay from source each time. The editable original is never a destination."""
    operations = []
    for item in stack.get("layers", []):
        enabled = item.get("enabled", True)
        if not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean")
        if enabled:
            operations.append({"tool": item["tool"], "arguments": item["arguments"]})
    model = folder / "model.vox"
    if operations:
        run(binary, source, "batch", {"operations": operations},
            index=stack.get("object", 0) if source else None, output=model)
    elif source:
        shutil.copyfile(source, model)
    else:
        raise ValueError("A standalone recipe needs at least one enabled layer")
    return model


def review(binary, model, budget):
    data = run(binary, model, "inspect_document")
    findings = []
    if not any(not o["hidden"] and o["voxels"] for o in data["objects"]):
        raise ValueError(f"{model}: no visible voxels")
    for obj in data["objects"]:
        if obj["hidden"]:
            continue
        if not obj["voxels"]:
            findings.append(f'{obj["name"]} is empty')
            continue
        parts = run(binary, model, "components", {"op": "list", "connectivity": 26},
                    index=obj["index"])
        obj["parts"] = parts["count"]
        obj["outsideLargest"] = parts["voxels"] - parts["largest"]
        if parts["count"] > 1:
            findings.append(f'{obj["name"]} has {parts["count"]} disconnected parts')
    bounds = data["bounds"]
    if bounds["min"][2]:
        findings.append(f'Lowest world Z is {bounds["min"][2]}')
    export = run(binary, model, "export_mesh", {"path": str(model.with_suffix(".glb"))})
    if export["triangles"] > budget:
        findings.append(f'{export["triangles"]:,} triangles exceed the {budget:,} budget')
    return {"voxels": data["voxels"], "bounds": bounds, "objects": data["objects"],
            "triangles": export["triangles"], "findings": findings}


def sprites(binary, model, folder, size, directions, poses, pitch):
    """Use Froxel's orthographic scale to keep pixels per voxel consistent."""
    if not isinstance(poses, list) or not poses or not all(isinstance(p, dict) for p in poses):
        raise ValueError("poses must be a non-empty list of bone pose objects")
    if size * max(len(poses), directions) > 8192:
        raise ValueError("Atlas exceeds 8192 pixels per side. Reduce tile size or frame count.")
    frames = []
    with tempfile.TemporaryDirectory(dir=folder) as work:
        for row, pose in enumerate(poses):
            for column in range(directions):
                path = Path(work) / f"{row}-{column}.png"
                yaw = -90 + column * 360 / directions
                args = {"width": size, "height": size, "orthographic": True,
                        "yaw": yaw, "pitch": pitch, "margin": 0.06,
                        "background": "#00000000", "path": str(path)}
                if pose:
                    args["pose"] = pose
                result = run(binary, model, "preview", args)
                frames.append((path, result["pixelsPerVoxel"], yaw, column, row))
        scale = min(frame[1] for frame in frames)
        atlas = Image.new("RGBA", (size * directions, size * len(poses)))
        meta = []
        for path, ppv, yaw, column, row in frames:
            side = max(1, round(size * scale / ppv))
            with Image.open(path) as image:
                tile = image.convert("RGBA").resize((side, side), Image.Resampling.LANCZOS)
            box = tile.getchannel("A").getbbox()
            if not box:
                raise ValueError(f"Empty sprite at yaw {yaw}, row {row}")
            x, y = column * size, row * size
            atlas.paste(tile, (x + (size - side) // 2, y + size - box[3] - 2))
            meta.append({"x": x, "y": y, "width": size, "height": size, "yaw": yaw,
                         "pose": row, "pivot": [size // 2, size - 2]})
        atlas.save(folder / "sprites.png")
        views = Image.new("RGBA", (size * 2, size * 2))
        for i in range(4):
            x = i * directions // 4 * size
            views.paste(atlas.crop((x, 0, x + size, size)), (i % 2 * size, i // 2 * size))
        views.save(folder / "views.png")
    return {"image": "sprites.png", "pixelsPerVoxel": scale, "pitch": pitch, "frames": meta}


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def build(args):
    if args.output.exists():
        raise ValueError("Use a new output directory. Existing libraries are preserved.")
    sources = sorted({p.resolve() for src in args.inputs
                      for p in (src.rglob("*") if src.is_dir() else [src])
                      if p.is_file() and (p.suffix.lower() == ".vox" or standalone(p))})
    if not sources:
        raise ValueError("No VOX files or standalone recipes found")
    if args.recipe and (len(sources) != 1 or sources[0].suffix.lower() != ".vox"):
        raise ValueError("A recipe applies to one source model")

    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
        stage = Path(temp) / "library"
        stage.mkdir()
        manifest = []
        cards = []
        for number, source in enumerate(sources, 1):
            key = f"asset-{number:04d}"
            folder = stage / key
            folder.mkdir()
            generated = standalone(source)
            stack = source if generated else args.recipe
            recipe = read_recipe(stack) if stack else {}
            model = apply_stack(args.binary, None if generated else source, folder, recipe)
            report = review(args.binary, model, args.budget)
            atlas = sprites(args.binary, model, folder, args.size, args.directions,
                            recipe.get("poses", [{}]), args.pitch)
            write_json(folder / "sprites.json", atlas)
            write_json(folder / "report.json", report)
            write_json(folder / "recipe.json", recipe)
            manifest.append({"name": Path(source.stem).stem if generated else source.stem, "folder": key, "category": source.parent.name,
                             "triangles": report["triangles"], "findings": report["findings"]})
            cards.append(card(key, source, report, recipe, args.directions))
        write_json(stage / "library.json", manifest)
        (stage / "index.html").write_text(PAGE.replace("<!--cards-->", "\n".join(cards)),
                                          encoding="utf-8")
        stage.rename(args.output)
    print(args.output / "index.html")


def card(key, source, report, recipe, directions):
    links = [("VOX", "model.vox"), ("GLB", "model.glb"), ("Sprites", "sprites.png"),
             ("Frames", "sprites.json"), ("Report", "report.json"), ("Recipe", "recipe.json")]
    nav = " ".join(f'<a href="{key}/{path}" download>{label}</a>' for label, path in links)
    notes = "".join(f"<li>{html.escape(f)}</li>" for f in report["findings"])
    objects = ", ".join(o["name"] for o in report["objects"])
    layers = ""
    if recipe.get("layers"):
        rows = []
        for item in recipe["layers"]:
            checked = "checked" if item.get("enabled", True) else ""
            rows.append(f'<label><input type="checkbox" {checked}> {html.escape(item["tool"])}</label>')
        encoded = html.escape(json.dumps(recipe), quote=True)
        filename = "variant.froxel.json" if standalone(source) else "variant.json"
        layers = f"""<details class="stack" data-recipe="{encoded}" data-file="{filename}">
        <summary>Edit layers</summary>{"".join(rows)}
        <p>Download your settings and rebuild to see changes.</p>
        <button type="button">Save JSON</button>
        <button type="button" data-yaml>Save YAML</button></details>"""
    pose_count = len(recipe.get("poses", [{}]))
    slider = f'<label>Pose <input type="range" min="0" max="{pose_count-1}" value="0"></label>' if pose_count > 1 else ""
    viewer = f"""<details class="viewer" data-cols="{directions}" data-rows="{pose_count}">
    <summary>Inspect sprites</summary>
    <div style="background-image:url({key}/sprites.png);background-size:{directions*100}% {pose_count*100}%"></div>
    <label>Direction <input type="range" min="0" max="{directions-1}" value="0"></label>{slider}</details>"""
    return f"""<article data-review="{int(bool(notes))}">
    <a href="{key}/views.png"><img alt="Four views" src="{key}/views.png" loading="lazy"></a>
    <section><small>{html.escape(source.parent.name)}</small><h2>{html.escape(source.stem.removesuffix('.froxel'))}</h2>
    <p>{report['voxels']:,} voxels · {report['triangles']:,} triangles</p>
    <details><summary>{len(report['objects'])} objects</summary>{html.escape(objects)}</details>
    <ul>{notes}</ul>{viewer}{layers}<nav>{nav}</nav></section></article>"""


PAGE = """<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Froxel · Asset library</title>
<style>
*{box-sizing:border-box}body{margin:4vw auto;width:92%;max-width:1350px;background:#101522;
font:16px/1.45 system-ui;color:#f3f6ff}h1,h2{letter-spacing:-.04em;margin:.15em 0}
header,nav{display:flex;align-items:center;flex-wrap:wrap;gap:12px}input{padding:12px;
border:1px solid #52607c;border-radius:9px;background:#212c41;font:inherit;color:inherit}
main{display:grid;gap:20px;grid-template-columns:repeat(auto-fill,minmax(min(330px,100%),1fr));margin-top:24px}
article{overflow:hidden;background:#1d2639;border-radius:16px;overflow-wrap:anywhere}
img{display:block;width:100%;background:radial-gradient(#39475e,#25324a)}
section{padding:18px}a,small{color:#87efd1}p,details,output{color:#c7d1e6}ul{color:#ffcc93}
summary,button,input[type=range]{cursor:pointer}details{margin:.65em 0}details label{display:block}
button{font:inherit;padding:6px 12px;background:#87efd1;border:0;border-radius:6px}
.viewer div{width:100%;aspect-ratio:1;background-repeat:no-repeat}
.viewer input{vertical-align:middle;accent-color:#87efd1}nav a{font-weight:600;text-underline-offset:4px}
</style><header><h1>Froxel / Assets</h1><input type="search" placeholder="Find a model or object"
aria-label="Find a model or object"><label><input type="checkbox"> Needs review</label>
<output></output></header><main><!--cards--></main><script>
for(const viewer of document.querySelectorAll('.viewer')){
  const [angle,pose]=viewer.querySelectorAll('input');
  viewer.oninput=()=>{
    const x=100*angle.value/(viewer.dataset.cols-1);
    const y=pose?100*pose.value/(viewer.dataset.rows-1):0;
    viewer.querySelector('div').style.backgroundPosition=x+'% '+y+'%';
  }
}
// JSON strings and collections are valid YAML flow values.
function recipeYaml({layers,...settings}){
  const lines=Object.entries(settings).map(([key,value])=>key+': '+JSON.stringify(value));
  lines.push('layers:');
  for(const layer of layers){
    lines.push('  - enabled: '+layer.enabled);
    for(const [key,value] of Object.entries(layer)){
      if(key!=='enabled') lines.push('    '+JSON.stringify(key)+': '+JSON.stringify(value));
    }
  }
  return lines.join('\\n')+'\\n';
}
for(const stack of document.querySelectorAll('.stack')){
  for(const button of stack.querySelectorAll('button')) button.onclick=()=>{
    const recipe=JSON.parse(stack.dataset.recipe);
    stack.querySelectorAll('input').forEach((box,i)=>recipe.layers[i].enabled=box.checked);
    const yaml=button.hasAttribute('data-yaml');
    const text=yaml ? recipeYaml(recipe) : JSON.stringify(recipe,null,2);
    const file=new Blob([text],{type:yaml?'application/yaml':'application/json'});
    const link=document.createElement('a');
    link.download=yaml ? stack.dataset.file.replace('.json','.yaml') : stack.dataset.file;
    link.href=URL.createObjectURL(file);
    link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),2000);
  }
}
const [search,review]=document.querySelectorAll('header input');
function filter(){let n=0;for(const item of document.querySelectorAll('article')){
item.hidden=!item.textContent.toLowerCase().includes(search.value.toLowerCase())||
(review.checked&&item.dataset.review==='0');if(!item.hidden)n++}
document.querySelector('output').textContent=n+' shown'}
search.oninput=review.oninput=filter;filter()
</script></html>"""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", nargs="+", type=Path, help="VOX files, .froxel.json, .froxel.yaml, .froxel.yml recipes or directories")
    parser.add_argument("--output", required=True, type=Path, help="new library directory")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/froxel")
    parser.add_argument("--recipe", type=Path, help="JSON or YAML file with layers and optional poses")
    parser.add_argument("--size", type=int, default=256, help="tile side, 64 to 1024")
    parser.add_argument("--directions", type=int, choices=[4, 8, 16], default=8)
    parser.add_argument("--pitch", type=float, default=20)
    parser.add_argument("--budget", type=int, default=20000, help="triangle warning threshold")
    options = parser.parse_args()
    if not 64 <= options.size <= 1024 or not -90 <= options.pitch <= 90 or options.budget < 1:
        parser.error("Expected size 64..1024, pitch -90..90 and a positive triangle budget")
    try:
        build(options)
    except (ValueError, KeyError, TypeError, AttributeError, OSError) as err:
        parser.error(str(err))
