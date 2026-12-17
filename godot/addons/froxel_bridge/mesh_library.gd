# SPDX-License-Identifier: MIT
extends SceneTree
## Headless MeshLibrary from a Froxel tileset (MCP export_tileset), for a GridMap:
##   godot --headless --path <project> --script res://addons/froxel_bridge/mesh_library.gd -- \
##     --glb /path/kit.glb --out res://kit.meshlib [--voxel-size 0.25]
## One item per tile, named after its object, in tile order. Each item's mesh keeps the tile's
## origin; its collision boxes become BoxShape3D shapes. --voxel-size scales both (metres per
## voxel, default 1). Writes the library beside a failed run's previous one only when complete.

func _initialize() -> void:
	call_deferred("run")

func option(name: String) -> String:
	var args := OS.get_cmdline_user_args()
	var index := args.find(name)
	if index < 0 or index + 1 >= args.size():
		return ""
	return args[index + 1]

func fail(message: String) -> void:
	push_error(message)
	quit(1)

func run() -> void:
	var glb := option("--glb")
	var out := option("--out")
	if glb == "" or out == "":
		fail("Usage: --glb <tileset.glb> --out <res://name.meshlib|.tres> [--voxel-size 1]")
		return
	if not out.begins_with("res://") or not out.get_extension() in ["meshlib", "tres", "res"]:
		fail("Out must be res://...meshlib, .tres or .res")
		return
	var voxel := 1.0
	if option("--voxel-size") != "":
		voxel = float(option("--voxel-size"))
		if voxel <= 0.0:
			fail("--voxel-size must be above 0")
			return
	var library := build(glb, voxel)
	if library == null:
		return
	var directory := out.get_base_dir()
	if directory != "res://" and not DirAccess.dir_exists_absolute(directory):
		DirAccess.make_dir_recursive_absolute(directory)
	var staging := out.get_basename() + ".building." + out.get_extension()
	var error := ResourceSaver.save(library, staging)
	if error == OK:
		error = DirAccess.rename_absolute(staging, out)
	if error != OK:
		if FileAccess.file_exists(staging):
			DirAccess.remove_absolute(staging)
		fail("Cannot write %s: %s" % [out, error])
		return
	print("MESH_LIBRARY=", out, " items=", library.get_item_list().size())
	quit(0)

## The library of the tileset at path, or null after fail().
func build(path: String, voxel: float) -> MeshLibrary:
	var document := GLTFDocument.new()
	var state := GLTFState.new()
	state.handle_binary_image = GLTFState.HANDLE_BINARY_EMBED_AS_UNCOMPRESSED
	if document.append_from_file(path, state) != OK:
		fail("Cannot read " + path)
		return null
	var nodes: Array = state.json.get("nodes", [])
	var scene: Node = document.generate_scene(state)
	if scene == null:
		fail("Cannot build a scene from " + path)
		return null
	var meshes := {}
	collect_meshes(scene, meshes)
	var scale := Transform3D(Basis.from_scale(Vector3.ONE * voxel), Vector3.ZERO)
	var library := MeshLibrary.new()
	var id := 0
	for node in nodes:
		var froxel: Dictionary = node.get("extras", {}).get("froxel", {})
		if froxel.get("kind") != "tile":
			continue
		var name := str(node.get("name", ""))
		var instance: MeshInstance3D = meshes.get(name)
		if instance == null:
			scene.free()
			fail("Tile %s has no mesh in %s" % [name, path])
			return null
		library.create_item(id)
		library.set_item_name(id, name)
		library.set_item_mesh(id, instance.mesh)
		library.set_item_mesh_transform(id, scale * instance.transform)
		var shapes := []
		for child in node.get("children", []):
			var box: Dictionary = nodes[int(child)].get("extras", {}).get("froxel", {})
			if box.get("kind") != "box":
				continue
			var low := Vector3(box.min[0], box.min[1], box.min[2])
			var high := Vector3(box.max[0], box.max[1], box.max[2])
			var shape := BoxShape3D.new()
			shape.size = (high - low).abs() * voxel
			shapes.append(shape)
			shapes.append(Transform3D(Basis.IDENTITY, (low + high) * 0.5 * voxel))
		library.set_item_shapes(id, shapes)
		id += 1
	scene.free()
	if id == 0:
		fail("No tiles in %s; write it with export_tileset" % path)
		return null
	return library

## Every MeshInstance3D under node by name, its transform taken from the glTF node.
func collect_meshes(node: Node, out: Dictionary) -> void:
	for child in node.get_children():
		if child is MeshInstance3D:
			out[str(child.name)] = child
		collect_meshes(child, out)
