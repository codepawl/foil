# foil

`foil` unwraps a 3D mesh into a UV atlas. You give it triangles. It chooses the seams, flattens each piece and packs the pieces into one square texture.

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
| `--stats` | none | Path of a JSON file for the chart count and the time of each stage. |

## Use the WebAssembly module

1. Add the target: `rustup target add wasm32-unknown-unknown`.
2. Build the module: `cargo build --release -p foil-wasm --target wasm32-unknown-unknown`.
3. Download the test meshes: `uv run python bench/fetch_benchmark.py`.
4. Run the tests: `node --test wasm/test_wasm.mjs`. The summary prints `pass 6`.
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

The module always joins vertices that sit at exactly the same place. The result keeps your vertex indices.

If a position is `NaN` or infinite, or an index points outside the mesh, `unwrapAndPack` throws an error that names the element.

## Results against xatlas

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

## License

The Rust libraries, CLI and npm package use the [MIT license](LICENSE).
The [Blender add-on](blender/extension/) uses [GPL version 3 or later](blender/extension/COPYING).
