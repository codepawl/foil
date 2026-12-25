# foil

`foil` unwraps a 3D mesh into a UV atlas. You give it triangles. It chooses the seams, flattens each piece and packs the pieces into one square texture by default.

`foil` runs in Blender, Three.js, Rust and the command line. The WebAssembly core has no JavaScript dependencies. [CodePawl](https://codepawl.com) makes it.

[Install for Blender](#use-blender) | [Use with Three.js](#use-threejs) | [Use typed arrays](wasm/README.md#typed-arrays) | [Build the CLI](#use-the-command-line-tool)

![Seams and UV layout on the spot mesh, xatlas against foil](docs/qa/spot_compare.png)

## What it does

- It hides seams. `foil` puts cuts in creases and in places that a viewer rarely sees.
- It packs the atlas tightly. Small islands go into the holes of large islands.
- It accepts broken meshes. Triangle soups, non-manifold edges and pinched vertices all unwrap.
- It keeps your quads whole when you pass one polygon ID for each triangle.
- It keeps the seams that you force.
- It gives the same charts for a small mesh and a large mesh. `foil` scales each mesh to one size before it unwraps.
- It joins vertices that sit at exactly the same place. A mesh that an exporter split at each face still unwraps into whole islands.

On the 12 test meshes, no triangle flips and each island stays inside the `0` to `1` square.

## Choose an operation

| Operation | Rust | Typed arrays | Three.js |
| --- | --- | --- | --- |
| Create a packed atlas | `unwrap_and_pack` | `unwrapAndPack` | `unwrap` |
| Resize and place existing islands together | `pack_uvs` | `packUvs` | `pack` |
| Reduce area distortion inside existing outlines | `optimize_uvs` | `optimizeUvs` | `optimize` |

Packing and optimization use existing UVs. Two faces share an island across an edge when both endpoint UVs match exactly.
Packing preserves relative sizes and shapes. It does not repair overlaps inside a single island.
Optimization keeps island boundaries and tile offsets fixed. Both operations reject UV triangles with zero area.

## Check and edit UVs

Install [foil for Blender](blender/README.md#install) or the [npm package](wasm/README.md#install) at version `0.2.0` or later.
In the UV Editor, press **N** and open **foil**. The 3D Viewport menus still work.

| Goal | Blender | Three.js |
| --- | --- | --- |
| Select overlapping, flipped or stretched faces | [Check UVs](blender/README.md#find-problem-faces) | [`diagnose`](wasm/README.md#inspect-stretch-and-overlap) |
| See distortion | Stretch heatmap | Color triangles by `face.stretch` |
| Join small islands on an existing map | Clean up islands | [`cleanup`](wasm/README.md#paint-seams-and-repair-islands) |
| Align an open row of quads | Straighten quad strips | `straighten` with `faceGroups` |
| Guide cuts or protect edges | [Seam weights](blender/README.md#paint-where-foil-can-cut) | `unwrap` with `preferredEdges` or `protectedEdges` |
| Share a texture across meshes | Pack selected meshes | [`packMany`](wasm/README.md#pack-separate-meshes-together) |
| Set pixels per meter or use UDIM tiles | Density, First UDIM and Tile count | `density`, `tileStart` and `tileCount` |

A positive density fixes the scale of each movable island. If the requested tiles cannot hold it, packing stops.
Leave density at zero to fit the islands together at their current relative sizes.

In Rust, use `foil_core::tools::run_tools` with a `ToolRequest`. Pass positions in meters and one UV per triangle corner.

## Choose how to unwrap

Start with `balanced`. It checks whether joining small islands improves the [finished layout](#automatic-cleanup).

| Preset | When to use it | Tradeoff |
| --- | --- | --- |
| `balanced` | Start with the usual foil settings. | Small islands can remain. |
| `fewer-islands` | Join small pieces before painting across seams. | Some areas can stretch more. |
| `low-stretch` | Keep checker squares closer to their original shape. | Extra cuts and less uniform texel density are possible. |
| `compact` | Try a second packing order for long, thin islands. | Packing takes longer. |

Set `front` to the local direction facing the viewer. This makes cuts on that side more expensive.
The default `auto` uses visibility and creases without favoring an axis. Mark seams yourself to require specific cuts.

Set `symmetry` to the axis perpendicular to the mirror plane. The packer places each pair side by side with matching mirrored edges.
Each side gets its own texture space. Keeping pairs together can leave more space unused.
The plane runs through the center of the bounding box. Split polygons along that plane first.

Matching halves need the same polygon outlines. Pass polygon IDs when the two sides use different quad diagonals.
Turn symmetry off to allow islands to cross the center.

For a model facing negative Y, try these settings.

```js
const atlas = await unwrap(geometry, { preset: "fewer-islands", front: "-y", symmetry: "x" });
```

In Blender, press **F9** after **Unwrap with foil** to set **Preset**, **Front** and **Symmetry**.
In Rust, pass `&ArtistOptions::from_names("fewer-islands", "x", "-y")?` as the third argument to `unwrap_with_options`.

## Edit part of a UV map

Choose the map you want to edit before you start.

| Goal | [Blender](blender/README.md#edit-uvs) | [Three.js](wasm/README.md#edit-part-of-a-uv-map) |
| --- | --- | --- |
| Keep a copy | Choose **New map** and enter a name | Read `sourceChannel` and write a different `channel` |
| Reuse a map | Choose **Update active** | Set `overwrite: true` to replace a channel in the returned geometry |
| Keep the rest in place | Select faces in Edit Mode and choose **UV > foil** | Pass `selectedFaces` in triangle order |
| Keep pins | Leave **Respect pins** on | Pass `pinnedCorners` in triangle corner order |
| Keep island orientation during packing | Enable **Lock rotation** | Set `lockRotation: true` |
| Cut along material slots | Enable **Material boundaries** | Set `splitByMaterial: true` or pass `materialIds` |

Unwrap keeps the polygon containing a pin in place. Pack keeps its entire island within the selection fixed.
Optimize keeps the pinned UV vertex fixed. When fixed faces leave too little room for packing, foil reports an error.

In Rust, pass `EditOptions` and a `UvOperation` to [`edit_uvs`](crates/foil-core/src/edit.rs).
The returned atlas contains every face. Statistics refer to the faces sent to the solver.

## Use Blender

1. Download the [extension ZIP for your platform](blender/README.md#install). Keep it zipped.
2. In Blender 4.2 or later, open **Edit > Preferences > Get Extensions**.
3. Choose **Install from Disk** from the top right menu and select the ZIP.
4. Enable **foil** and select one mesh in Object Mode.
5. In the 3D Viewport, choose **Object > foil > Unwrap with foil**.
6. In the **UV Editing** workspace, enter Edit Mode and press **A** in the viewport to see the islands.

The new map appears under **Object Data Properties > UV Maps**. Your original render map stays active.
To work on an existing map, select it there first. [Pack or optimize it](blender/README.md#use-foil) to keep its seams.

## Use Three.js

Install [foil](https://www.npmjs.com/package/@codepawlhq/foil) and Three.js in your project. The package includes WebAssembly and TypeScript declarations.

```sh
npm install @codepawlhq/foil three
```

Run this example in an ES module to add a second UV map to a cube.

```js
import { BoxGeometry, Mesh } from "three";
import { unwrap } from "@codepawlhq/foil/three";

const mesh = new Mesh(new BoxGeometry());
mesh.geometry = await unwrap(mesh.geometry, { resolution: 2048, marginPx: 4 });
console.log(mesh.geometry.hasAttribute("uv1")); // true
```

The adapter returns a new geometry. It keeps `uv` for your original texture and writes the atlas to `uv1`.
The [package guide](wasm/README.md) covers workers, other UV channels and existing islands.

## Use the command line tool

1. Build the workspace: `cargo build --release`.
2. Unwrap a mesh: `./target/release/foil --input mesh.obj --output out.obj`.

The tool writes `out.obj` with packed texture coordinates.

| Flag | Default | Effect |
| --- | ---: | --- |
| `--margin-px` | `4` | Gap between islands, in pixels of the texture size. The largest gap is 16 pixels at `1024`. |
| `--res` | `1024` | Texture size that you bake at. `foil` scales the gap to match it. |
| `--sd-limit` | `4.2` | Stretch limit. `foil` splits an island that stretches more than this value. |
| `--no-weld` | off | Keep vertices at the same place apart. `foil` then cuts between them. |
| `--preset` | `balanced` | Choose a [preset](#choose-how-to-unwrap). |
| `--front` | `auto` | Favor cuts away from `x`, `-x`, `y`, `-y`, `z` or `-z`. |
| `--symmetry` | `off` | Mirror matching triangle meshes along `x`, `y` or `z`. |
| `--stats` | none | Path of a JSON file for the chart count and the time of each stage. |

## Use the WebAssembly module

1. Add the target: `rustup target add wasm32-unknown-unknown`.
2. Build the module: `cargo build --release -p foil-wasm --target wasm32-unknown-unknown`.
3. Download the test meshes: `uv run python bench/fetch_benchmark.py`.
4. Run `node --test wasm/test_wasm.mjs`.
5. Run `npm --prefix wasm test` to install and check the package in a temporary project.

The build writes `target/wasm32-unknown-unknown/release/foil_wasm.wasm`.

```js
import { readFile } from "node:fs/promises";
import { loadFoilWasm } from "./wasm/foil.mjs";

const wasmBytes = await readFile("target/wasm32-unknown-unknown/release/foil_wasm.wasm");
const { unwrapAndPack } = await loadFoilWasm(wasmBytes);

const result = unwrapAndPack({
  positions, // Float32Array, three numbers for each vertex
  faces, // Uint32Array, three vertex indices for each triangle
  marginPx: 4,
  resolution: 1024,
});
```

| Option | Default | Effect |
| --- | ---: | --- |
| `marginPx` | `4` | Gap between islands, in pixels of `resolution`. The largest gap is 16 pixels at `1024`. |
| `resolution` | `1024` | Texture size that you bake at. |
| `sdLimit` | `4.2` | Stretch limit before `foil` splits an island. |
| `raysPerEdge` | `0` | Use 0 for the default of 24 rays. The maximum is 65535. |
| `fast` | `false` | Preview mode. It casts fewer rays and tries fewer positions for each island. |
| `forcedSeams` | `null` | Pairs of vertex indices. `foil` cuts along each pair. |
| `faceGroups` | `null` | One polygon ID for each triangle. `foil` does not cut inside a polygon. |
| `preset`, `front`, `symmetry` | `balanced`, `auto`, `off` | Use the same [artist controls](#choose-how-to-unwrap) as the CLI. |

The module always joins vertices that sit at exactly the same place. The result keeps your vertex indices.

If a position is `NaN` or infinite, or an index points outside the mesh, `unwrapAndPack` throws an error that names the element.

## Artist preset results

### Automatic cleanup

Balanced and Compact try joining islands with up to four triangles covering at most 1% of the surface.
The solver compares the packed layouts and keeps the original if coverage drops or average stretch or area error rises.
It also checks for flipped and overlapping triangles after conversion to 32 bit UVs.
Fast mode, painted cuts and Low stretch skip this step. Fewer islands uses a wider tolerance.

We compared Balanced with [the previous build](https://github.com/codepawl/foil/commit/5c6ea1088b1e3f84b336088d03600423f6215cee) on [the same 12 meshes](results/automatic_cleanup.csv).
Six meshes needed fewer islands. The other six kept their island counts.

| Balanced | Total islands | Area error | Stretch ratio | Atlas in use |
| --- | ---: | ---: | ---: | ---: |
| Before cleanup | 5,612 | 5.64% | 1.168 | 58.58% |
| With cleanup | 4,590 | 5.60% | 1.167 | 58.79% |

Neither run had flipped surface triangles or triangle pairs sharing more than `1e-12` square UV units.

### Earlier preset comparison

Before automatic cleanup, we ran the [12 benchmark meshes](data/meshes/manifest.json) through the Rust API with a four pixel margin at 1024.
Each run used 24 rays per edge, automatic front direction and symmetry off.
The table sums island counts and averages the other columns across meshes.

| Preset | Total islands | Area error | Stretch ratio | Atlas in use |
| --- | ---: | ---: | ---: | ---: |
| 0.1.0 | 5,622 | 5.64% | 1.168 | 58.58% |
| Balanced | 5,612 | 5.64% | 1.168 | 58.58% |
| Fewer islands | 4,247 | 5.62% | 1.167 | 58.42% |
| Low stretch | 5,721 | 3.78% | 1.073 | 59.50% |
| Compact | 5,612 | 5.64% | 1.168 | 61.06% |

The stretch ratio compares the largest and smallest local scale factors, weighted by surface area.
A ratio of 1 means uniform scaling in all directions. Results vary by mesh.
For example, `fewer-islands` cut Suzanne from 54 islands to 40 and kept all 12 islands on fandisk.
The new strip overlap check also changes the default layout on two meshes.

[Per mesh results](results/artist_presets.csv) include one timing sample per run.
We counted pairs of triangles with more than `1e-12` square UV units in common.
The benchmark script below uses a pixel grid for overlap and reads rounded OBJ coordinates.

### How much space does a rotation lock cost?

With **Lock rotation** on, Balanced used 53.09% of the tile on average, down from 58.58%.
The island count and area error stayed the same. [Compare the 12 layouts](results/rotation_lock.csv).
With the new constraints off, all four presets reproduced the same atlas coordinates and indices as commit `8d39b12`.

### How tightly do mirrored pairs fit?

With symmetry on, foil tries extra placements to fill gaps around wide pairs. It keeps the earlier layout unless every pair fits at a larger scale.
The extra search takes time. Fast mode skips it.

On Suzanne with 12,500 polygons, Fewer Islands with front negative Y and symmetry X used 54.76% of the tile, up from 53.15%.
All 21 pairs stayed aligned and area error held at 4.675%. Packing the halves independently used 59.34% but left 12 pairs misaligned by over five degrees.

The 12 original meshes include asymmetric shapes. To test the packer, we paired each model with a reflected copy and ran Balanced with symmetry X.
We removed duplicate and degenerate triangles from these copies before both runs. The originals stayed unchanged.

Compared with `484c0d4`, [mean tile use](results/mirrored_pairs.csv) rose from 51.04% to 52.64%. Seven layouts improved and five stayed the same.
With symmetry off, all 12 original meshes produced identical coordinates and indices.

## Earlier results against xatlas

We ran `foil` and `xatlas 0.0.11` on the same 12 meshes. The set has organic models, CAD parts, game assets and two noisy triangle soups.

| Mean of 12 meshes | `xatlas 0.0.11` | `foil` |
| --- | ---: | ---: |
| Atlas area in use | 55.4% | 59.9% |
| Overlapping area | 0.02% | 0.00% |
| Flipped triangles | 0 | 0 |
| Charts | 477.83 | 472.00 |
| Seam length | 29.550 | 29.060 |
| Seam visibility (lower is better) | 0.682 | 0.674 |
| Seams on creases | 75.6% | 64.1% |
| Stretch, mean (95th percentile) | 2.015 (2.101) | 2.071 (2.370) |
| Time for each mesh | 533.7 ms | 255.0 ms |

`foil` uses more of the atlas, runs faster and has less overlap. Chart count and seam length are close. `xatlas` puts more seams on creases and stretches a little less.

The benchmark counts vertices at exactly the same place as one vertex, for both tools.

Four meshes show the largest differences:

- `spot`: `foil` makes 5 charts and `xatlas` makes 50.
- `robot_expressive`: `foil` makes 433 charts and `xatlas` makes 664.
- `rocker_arm`: `foil` fills 70.4% of the atlas with 20 charts. `xatlas` fills 53.8% with 47 charts.
- `cad_enclosure`: `foil` fills 87.0% of the atlas and `xatlas` fills 76.8%.

![Seams and UV layout on the fandisk mesh](docs/qa/fandisk_compare.png)

![Seams and UV layout on the rocker arm mesh](docs/qa/rocker_arm_compare.png)

### Run the benchmark

1. Install the Python dependencies: `uv sync`.
2. Download the test meshes: `uv run python bench/fetch_benchmark.py`.
3. Run the benchmark: `uv run python bench/run_bench.py --method foil --tag my_run`.

Add `--preset fewer-islands`, `--preset low-stretch` or `--preset compact` to compare a different preset.

The run prints one row for each mesh and writes `results/my_run.json`. The `areaErr` column
shows how evenly the mesh gets texture space. It sums the absolute differences between
each triangle's share of UV area and its share of surface area. A uniform scale gives 0%.

## How it works

1. Clean the mesh. `foil` scales the mesh to a radius of 1 and joins vertices at the same place. Then it splits pinched vertices and joins only the faces that agree on direction.
2. Score each edge. `foil` casts 24 rays from the edge and counts how many escape. A hidden edge or a sharp crease is a cheap place to cut. Locked polygon diagonals have a fixed cost, so they need no rays.
3. Cut the mesh into charts along the cheap edges.
4. Flatten each chart with SLIM, which keeps stretch low. If a chart overlaps itself or stretches too much, `foil` splits it and flattens the halves.
5. Pack the charts. `foil` tries up to 8 rotations for each chart on a 1024 by 1024 grid. It keeps the tightest fit.
6. Adjust UVs inside each chart while keeping its outline fixed. This reduces area distortion but can stretch triangles in one direction. `foil` limits the increase in each chart's mean symmetric Dirichlet energy to 1%. Fast mode skips this step.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/foil-core` | The library. It has no `unsafe` code. |
| `crates/foil-cli` | The `foil` command line tool. |
| `crates/foil-wasm` | The WebAssembly bindings. |
| `wasm/` | The npm package with Three.js bindings and TypeScript declarations. |
| `blender/` | The Blender extension, native module and installation check. |
| `bench/` | The benchmark runner, the metrics and the picture renderer. |
| `results/` | One JSON report for each release and for the `xatlas` baseline. |
| `decisions.tsv` | A log of each optimization that we kept or reverted. |

<!-- CODEPAWL-SPONSORS:START -->
## Sponsors

CodePawl open-source tools and datasets stay free under permissive licenses. Sponsors fund GPU compute, hardware testing, and engineering time across GitHub, Hugging Face, and web.

<p align="center">
  <a href="https://codepawl.com/sponsorship-deck.pdf">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/codepawl/.github/main/sponsors/ecosystem-sponsors-dark.svg">
      <img alt="CodePawl Ecosystem Sponsors" src="https://raw.githubusercontent.com/codepawl/.github/main/sponsors/ecosystem-sponsors.svg" width="840">
    </picture>
  </a>
</p>

Company sponsorships start at $100/month across all active CodePawl repos and 30 Hugging Face datasets. [View the sponsorship deck (PDF)](https://codepawl.com/sponsorship-deck.pdf) or [sponsor on GitHub](https://github.com/sponsors/codepawl).
<!-- CODEPAWL-SPONSORS:END -->

## License

The Rust libraries, CLI and npm package use the [MIT license](LICENSE).
The [Blender add-on](blender/extension/) uses [GPL version 3 or later](blender/extension/COPYING).
