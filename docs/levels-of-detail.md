# Levels of detail

`export_mesh` `lod` (2, 4, or 8; the Export section's **LOD**) writes the
model on a grid that many times coarser, under one root node scaled back by
the same factor, so a level stands where the full model stands and an engine
can swap it in at a distance. `export_models` items and File > Export Mesh
take the same option. Code: `src/export/lod.rs`; tests: `tests/lod.rs`.

- **Which cells.** A coarse cell is filled when at least `lodFill` of its
  factor³ cells are (at least one). 0 fills it when any is: thin parts such
  as a trunk, a railing, or a pad survive, but the outline swells by up to a
  block. The default, 0.125, drops parts thinner than about an eighth of a
  block and keeps the outline tight.
- **Which colour.** The most common slot of the block's exposed cells (those
  with an empty neighbour), so a solid's inside colour never shows on the
  surface; the lowest index wins a tie.
- **Reply.** `lod` holds `factor`, `fill`, the level's `cells` and the full
  model's `fullCells`, and `silhouette`: for the top (looking down Z), front
  (Y), and side (X), the area both outlines cover over the area either
  covers, with the level's cells scaled back up. 1 is the same outline.
  `triangles` and `bytes` are the file's.
- **Strands and skin** are baked into the cells they cover first, as MCP
  `bake_strands` would (the document keeps them), and the full outline the
  level is compared with counts them too. Thin blades thin out fast: a
  model that is only strands and a small base can vanish at 1/8, and the
  export then fails with nothing to export.
- **Rigs.** Each part is put on the coarse grid on its own, and the joints
  and clip translations are divided by the factor with it; the scaled root
  puts the joints back where the full model has them, so the level's clips
  play as the full model's do.
- **Limits.** Not with `bake`, `bevel`, or `gameView`; export those at
  full detail. Links and modifier stacks are
  exported as their cells.

## Measurements, 2026-12-17

Every bundled library model, exported merged with the palette texture
(`cargo test --bin froxel -- --ignored lod_table --nocapture`;
`FROXEL_LOD_FILL` sets the fill). The summary is over the fifteen models
that have every level at both fills, measured before rigs took a level
(not the Frog, and not Sedge Tuft and Picket Fence, which vanish at 1/8):
silhouette is the mean of top, front, and side, and triangles and bytes
are their sums.

| Level | lodFill | Mean silhouette | Triangles | glb bytes |
| --- | ---: | ---: | ---: | ---: |
| full | — | 1 | 104,986 | 5,838,660 |
| 1/2 | 0 | 0.871 | 32,198 | 1,798,128 |
| 1/2 | 0.125 | 0.871 | 32,198 | 1,798,128 |
| 1/4 | 0 | 0.688 | 10,892 | 620,376 |
| 1/4 | 0.125 | 0.740 | 9,322 | 538,768 |
| 1/8 | 0 | 0.500 | 4,462 | 254,676 |
| 1/8 | 0.125 | 0.609 | 2,510 | 166,720 |

The fill was chosen from these runs: 0.125 has the best mean silhouette at
1/4 and 1/8 of 0, 0.125, 0.25, and 0.5 (over the first eleven models, 0.25
gave 0.745 and 0.511 and 0.5 gave 0.581 and 0.323), and at 1/2 every fill up to 0.125 is the same (one cell of
eight). Memory is the file size here: positions, normals, UVs, and indices
grow with the triangles, and the palette texture is the same at every
level.

Per model, at the default fill:

| Model | Level | Cells | Triangles | glb bytes | Top | Front | Side |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Frog | 1/1 | 2122 | 2116 | 194088 | 1 | 1 | 1 |
| Frog | 1/2 | 348 | 1082 | 102000 | 0.852 | 0.854 | 0.783 |
| Frog | 1/4 | 58 | 390 | 45780 | 0.642 | 0.747 | 0.624 |
| Frog | 1/8 | 8 | 64 | 12440 | 0.642 | 0.743 | 0.540 |
| Alpine | 1/1 | 1910 | 2578 | 139472 | 1 | 1 | 1 |
| Alpine | 1/2 | 332 | 754 | 41592 | 0.910 | 0.836 | 0.838 |
| Alpine | 1/4 | 59 | 224 | 13880 | 0.808 | 0.638 | 0.649 |
| Alpine | 1/8 | 9 | 40 | 3824 | 0.788 | 0.535 | 0.541 |
| Porcini | 1/1 | 3112 | 2768 | 152280 | 1 | 1 | 1 |
| Porcini | 1/2 | 513 | 772 | 43476 | 0.890 | 0.863 | 0.855 |
| Porcini | 1/4 | 73 | 234 | 14868 | 0.755 | 0.760 | 0.763 |
| Porcini | 1/8 | 16 | 44 | 4672 | 0.571 | 0.518 | 0.521 |
| Lily Pad | 1/1 | 354 | 804 | 41984 | 1 | 1 | 1 |
| Lily Pad | 1/2 | 51 | 270 | 15656 | 0.868 | 0.944 | 0.944 |
| Lily Pad | 1/4 | 13 | 84 | 6508 | 0.766 | 0.485 | 0.485 |
| Lily Pad | 1/8 | 3 | 28 | 3268 | 0.647 | 0.246 | 0.246 |
| Hollow Log | 1/1 | 3649 | 6250 | 335464 | 1 | 1 | 1 |
| Hollow Log | 1/2 | 1024 | 2250 | 119956 | 0.944 | 0.737 | 0.695 |
| Hollow Log | 1/4 | 219 | 564 | 32068 | 0.894 | 0.557 | 0.498 |
| Hollow Log | 1/8 | 33 | 106 | 6820 | 0.753 | 0.302 | 0.282 |
| Clustered Tree | 1/1 | 9111 | 9608 | 691124 | 1 | 1 | 1 |
| Clustered Tree | 1/2 | 1481 | 2368 | 175200 | 0.907 | 0.880 | 0.889 |
| Clustered Tree | 1/4 | 217 | 574 | 45100 | 0.851 | 0.751 | 0.756 |
| Clustered Tree | 1/8 | 30 | 144 | 13132 | 0.752 | 0.686 | 0.655 |
| Faceted Boulder | 1/1 | 5532 | 5432 | 327456 | 1 | 1 | 1 |
| Faceted Boulder | 1/2 | 879 | 1414 | 86192 | 0.887 | 0.878 | 0.896 |
| Faceted Boulder | 1/4 | 128 | 338 | 21080 | 0.800 | 0.785 | 0.807 |
| Faceted Boulder | 1/8 | 20 | 104 | 7292 | 0.618 | 0.703 | 0.667 |
| Gabled Cottage | 1/1 | 1863 | 2044 | 105640 | 1 | 1 | 1 |
| Gabled Cottage | 1/2 | 441 | 832 | 44808 | 0.864 | 0.890 | 0.864 |
| Gabled Cottage | 1/4 | 82 | 242 | 14644 | 0.791 | 0.799 | 0.807 |
| Gabled Cottage | 1/8 | 10 | 64 | 5464 | 0.658 | 0.679 | 0.705 |
| Plank Dock | 1/1 | 5677 | 8154 | 401316 | 1 | 1 | 1 |
| Plank Dock | 1/2 | 1352 | 2000 | 100952 | 1.000 | 0.833 | 0.853 |
| Plank Dock | 1/4 | 208 | 804 | 45604 | 1.000 | 0.750 | 0.604 |
| Plank Dock | 1/8 | 42 | 244 | 16956 | 1.000 | 0.469 | 0.604 |
| Pine Grove | 1/1 | 7763 | 21160 | 1157828 | 1 | 1 | 1 |
| Pine Grove | 1/2 | 1842 | 6558 | 376696 | 0.876 | 0.758 | 0.739 |
| Pine Grove | 1/4 | 306 | 1326 | 76272 | 0.781 | 0.641 | 0.594 |
| Pine Grove | 1/8 | 55 | 332 | 19500 | 0.733 | 0.560 | 0.497 |
| Sedge Tuft | 1/1 | 79 | 2324 | 176144 | 1 | 1 | 1 |
| Sedge Tuft | 1/2 | 30 | 166 | 11492 | 0.712 | 0.519 | 0.483 |
| Sedge Tuft | 1/4 | 4 | 12 | 2432 | 0.578 | 0.439 | 0.419 |
| Sedge Tuft | 1/8 | Nothing to export. |
| Fallen Tree | 1/1 | 14926 | 11714 | 650952 | 1 | 1 | 1 |
| Fallen Tree | 1/2 | 3000 | 3598 | 203716 | 0.961 | 0.799 | 0.769 |
| Fallen Tree | 1/4 | 596 | 1052 | 59492 | 0.961 | 0.632 | 0.612 |
| Fallen Tree | 1/8 | 106 | 308 | 18296 | 0.799 | 0.469 | 0.456 |
| Speckled Pebble | 1/1 | 4312 | 3622 | 207972 | 1 | 1 | 1 |
| Speckled Pebble | 1/2 | 678 | 1008 | 58348 | 0.905 | 0.907 | 0.873 |
| Speckled Pebble | 1/4 | 97 | 308 | 19888 | 0.869 | 0.750 | 0.758 |
| Speckled Pebble | 1/8 | 17 | 88 | 6940 | 0.723 | 0.659 | 0.609 |
| Island Hamlet | 1/1 | 73111 | 26622 | 1385708 | 1 | 1 | 1 |
| Island Hamlet | 1/2 | 10660 | 8950 | 447388 | 1.000 | 0.913 | 0.912 |
| Island Hamlet | 1/4 | 1606 | 3092 | 156664 | 1.000 | 0.849 | 0.847 |
| Island Hamlet | 1/8 | 205 | 900 | 48308 | 1.000 | 0.770 | 0.803 |
| Stone Well | 1/1 | 867 | 790 | 43152 | 1 | 1 | 1 |
| Stone Well | 1/2 | 192 | 502 | 28860 | 0.851 | 0.691 | 0.640 |
| Stone Well | 1/4 | 23 | 116 | 8956 | 0.852 | 0.654 | 0.530 |
| Stone Well | 1/8 | 5 | 36 | 3988 | 0.558 | 0.430 | 0.314 |
| Oak Barrel | 1/1 | 834 | 2344 | 142776 | 1 | 1 | 1 |
| Oak Barrel | 1/2 | 198 | 682 | 41920 | 0.818 | 0.904 | 0.904 |
| Oak Barrel | 1/4 | 38 | 172 | 12812 | 0.622 | 0.734 | 0.734 |
| Oak Barrel | 1/8 | 8 | 12 | 2432 | 0.473 | 0.734 | 0.734 |
| Picket Fence | 1/1 | 212 | 1068 | 58208 | 1 | 1 | 1 |
| Picket Fence | 1/2 | 90 | 200 | 13980 | 0.562 | 0.565 | 0.650 |
| Picket Fence | 1/4 | 16 | 92 | 7368 | 0.352 | 0.544 | 0.706 |
| Picket Fence | 1/8 | Nothing to export. |
| Fluted Column | 1/1 | 4540 | 1096 | 55536 | 1 | 1 | 1 |
| Fluted Column | 1/2 | 672 | 240 | 13368 | 1.000 | 1.000 | 1.000 |
| Fluted Column | 1/4 | 112 | 192 | 10932 | 0.562 | 0.886 | 0.886 |
| Fluted Column | 1/8 | 14 | 60 | 5828 | 0.381 | 0.775 | 0.775 |

Reading the table: a level of 1/2 keeps 0.87 of the outline for under a
third of the triangles; 1/4 keeps three quarters for a eleventh; 1/8 keeps
0.6 for a fortieth and fits only far, small props. A whole location keeps
its outline best (Island Hamlet: 0.77 to 0.80 at 1/8 from the side, its
top always 1). Flat and thin models (Lily Pad, Picket Fence, Sedge Tuft,
Hollow Log from the side, Fluted Column from the top) lose the most, and
the fill can be lowered for them.
