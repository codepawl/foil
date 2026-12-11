# foil

`foil` unwraps a 3D mesh into a UV atlas. You give it triangles. It chooses the seams, flattens each piece and packs the pieces into one square texture.

`foil` is written in Rust. It runs as a library, a command line tool and a WebAssembly module with no JavaScript dependencies. [CodePawl](https://codepawl.com) makes it.

![Seams and UV layout on the spot mesh, xatlas against foil](docs/qa/spot_compare.png)

## What it does

- It hides seams. `foil` puts cuts in creases and in places that a viewer rarely sees.
- It packs the atlas tightly. Small islands go into the holes of large islands.
- It accepts broken meshes. Triangle soups, non-manifold edges and pinched vertices all unwrap.
- It keeps your quads whole when you pass one polygon ID for each triangle.
- It keeps the seams that you force.

On the 12 test meshes, no triangle flips and each island stays inside the `0` to `1` square.

## Use the command line tool

1. Build the workspace: `cargo build --release`.
2. Unwrap a mesh: `./target/release/foil --input mesh.obj --output out.obj`.

The tool writes `out.obj` with packed texture coordinates.

| Flag | Default | Effect |
| --- | ---: | --- |
| `--margin-px` | `4` | Gap between islands, in pixels of the texture size. The largest gap is 16 pixels at `1024`. |
| `--res` | `1024` | Texture size that you bake at. `foil` scales the gap to match it. |
| `--sd-limit` | `4.2` | Stretch limit. `foil` splits an island that stretches more than this value. |
| `--stats` | none | Path of a JSON file for the chart count and the time of each stage. |

## Use the WebAssembly module

1. Add the target: `rustup target add wasm32-unknown-unknown`.
2. Build the module: `cargo build --release -p foil-wasm --target wasm32-unknown-unknown`.
3. Download the test meshes: `uv run python bench/fetch_benchmark.py`.
4. Run the tests: `node --test wasm/test_wasm.mjs`. The summary prints `pass 3`.

The build writes `target/wasm32-unknown-unknown/release/foil_wasm.wasm`, a file of 329 KB.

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
| `fast` | `false` | Preview mode. It casts fewer rays and tries fewer positions for each island. |
| `forcedSeams` | `null` | Pairs of vertex indices. `foil` cuts along each pair. |
| `faceGroups` | `null` | One polygon ID for each triangle. `foil` does not cut inside a polygon. |

If a position is `NaN` or infinite, or an index points outside the mesh, `unwrapAndPack` throws an error that names the element.

## Results against xatlas

We ran `foil` and `xatlas 0.0.11` on the same 12 meshes. The set has organic models, CAD parts, game assets and two noisy triangle soups.

| Mean of 12 meshes | `xatlas 0.0.11` | `foil` |
| --- | ---: | ---: |
| Atlas area in use | 55.4% | 61.6% |
| Overlapping area | 0.02% | 0.00% |
| Flipped triangles | 0 | 0 |
| Charts | 599.58 | 610.17 |
| Seam length | 44.486 | 45.838 |
| Seam visibility (lower is better) | 0.679 | 0.681 |
| Seams on creases | 79.3% | 73.9% |
| Stretch, mean (95th percentile) | 2.015 (2.101) | 2.051 (2.298) |
| Time for each mesh | 604.1 ms | 466.0 ms |

`foil` uses more of the atlas and has less overlap. `xatlas` puts more seams on creases and stretches a little less.

Three meshes show the largest differences:

- `spot`: `foil` makes 13 charts and `xatlas` makes 87.
- `rocker_arm`: `foil` fills 72.7% of the atlas with 20 charts. `xatlas` fills 53.8% with 47 charts.
- `cad_enclosure`: `foil` fills 86.7% of the atlas and `xatlas` fills 76.8%.

![Seams and UV layout on the fandisk mesh](docs/qa/fandisk_compare.png)

![Seams and UV layout on the rocker arm mesh](docs/qa/rocker_arm_compare.png)

### Run the benchmark

1. Install the Python dependencies: `uv sync`.
2. Download the test meshes: `uv run python bench/fetch_benchmark.py`.
3. Run the benchmark: `uv run python bench/run_bench.py --method foil --tag my_run`.

The run prints one row for each mesh and writes `results/my_run.json`.

## How it works

1. Clean the mesh. `foil` splits pinched vertices and joins only the faces that agree on direction.
2. Score each edge. `foil` casts 24 rays from the edge and counts how many escape. A hidden edge or a sharp crease is a cheap place to cut.
3. Cut the mesh into charts along the cheap edges.
4. Flatten each chart with SLIM, which keeps stretch low. If a chart overlaps itself or stretches too much, `foil` splits it and flattens the halves.
5. Pack the charts. `foil` tries up to 8 rotations for each chart on a 1024 by 1024 grid. It keeps the tightest fit.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/foil-core` | The library. It has no `unsafe` code. |
| `crates/foil-cli` | The `foil` command line tool. |
| `crates/foil-wasm` | The WebAssembly bindings. |
| `wasm/foil.mjs` | The JavaScript loader for browsers and Node. |
| `bench/` | The benchmark runner, the metrics and the picture renderer. |
| `results/` | One JSON report for each release and for the `xatlas` baseline. |
| `decisions.tsv` | A log of each optimization that we kept or reverted. |

## License

MIT. See [LICENSE](LICENSE).
