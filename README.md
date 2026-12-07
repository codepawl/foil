# seam-uv

`seam-uv` is a pure-Rust MIT library, CLI, and WebAssembly module for visibility-aware auto-seam placement and atlas packing.

By [CodePawl](https://codepawl.com).

## Overview

`seam-uv` unwraps triangle meshes, quad meshes, and non-manifold triangle soups into non-overlapping `[0, 1]^2` UV atlases.

The pipeline runs in five steps:

1. Manifold sanitization splits pinch vertices and pairs only opposite-wound faces per edge.
2. A 24-ray BVH visibility pass scores edge occlusion and combines visibility with signed dihedral angle.
3. Bilateral normal smoothing on interior manifold faces prepares clean regions for a dual Maximum Spanning Tree cut-locus.
4. Free-boundary SLIM with PCG Tutte initialization flattens each disk and bisects self-intersecting or stretched charts across polygon groups.
5. A `1024x1024` bitwise occupancy packer nests rotated islands into concavities and enforces exact pixel gutters.

All core geometry code in `crates/seam-uv-core` uses `#![forbid(unsafe_code)]`.

## 12-mesh benchmark against `xatlas 0.0.11`

We measured `seam-uv` against `xatlas 0.0.11` on a frozen 12-mesh benchmark suite. The suite covers organic meshes (`spot`, `suzanne`, `homer`, `ogre`), CAD parts (`fandisk`, `rocker_arm`, `cad_enclosure`), game assets (`robot_expressive`, `fishing_boat`, `sample_model`), and dirty AI soups (`spot_ai_soup`, `fandisk_noisy_soup`).

| Method | Charts | Seam Length | Visibility Seam | Crease Align | SD Mean (p95) | Pack Efficiency | Overlap | Flips | Mean Time |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `xatlas 0.0.11` | 599.58 | 44.486 | 0.679 | 79.3% | 2.015 (2.101) | 55.4% | 0.02% | 0 | 604.1 ms |
| **`seam-uv v0.6`** | **610.17** | **45.838** | **0.681** | 73.9% | **2.051 (2.298)** | **61.6%** | **0.00%** | **0** | **466.0 ms** |

Key per-mesh measurements:

- `spot`: `seam-uv` drops chart count from `87` to `13` (`65.4%` pack efficiency, `100.0%` crease, `0` flips).
- `fandisk`: `seam-uv` reaches `12` charts against `16` (`67.6%` vs `56.8%` pack efficiency, `100.0%` crease).
- `rocker_arm`: `seam-uv` packs at `72.7%` vs `53.8%` (`20` vs `47` charts, `1.02 s` vs `3.00 s`).
- `cad_enclosure`: `seam-uv` packs at `86.7%` vs `76.8%`.
- `ogre`: `seam-uv` cleans `2,279` non-manifold edges with `0` flips and `2.022` mean Symmetric Dirichlet.
- Heavy WASM test: a `50,000`-triangle torus runs in `2.62 s` with `23` charts and `0` flips (`fast: true`).

## Visual comparisons

![Spot seam and UV comparison](docs/qa/spot_compare.png)

![Fandisk seam and UV comparison](docs/qa/fandisk_compare.png)

![Rocker arm seam and UV comparison](docs/qa/rocker_arm_compare.png)

## Quick start

### Run the native CLI

1. Install Rust with the `wasm32-unknown-unknown` target: `rustup target add wasm32-unknown-unknown`.
2. Build the release workspace: `cargo build --release`.
3. Unwrap an OBJ mesh: `./target/release/seam-uv --input mesh.obj --output out.obj`.

The CLI writes `out.obj` with packed texture coordinates and zero flipped triangles.

### Build and run the WebAssembly module

The WebAssembly binary `seam_uv_wasm.wasm` compiles to `332 KB` with zero JavaScript dependencies.

1. Build the release `.wasm` module: `cargo build --release -p seam-uv-wasm --target wasm32-unknown-unknown`.
2. Run the Node smoke tests: `node --test wasm/test_wasm.mjs`.

The test script outputs `pass 3`, including the `50,000`-triangle stress test.

```js
import { readFile } from "node:fs/promises";
import { loadSeamUvWasm } from "./wasm/seam-uv.mjs";

const wasmBytes = await readFile("target/wasm32-unknown-unknown/release/seam_uv_wasm.wasm");
const { unwrapAndPack } = await loadSeamUvWasm(wasmBytes);

const result = unwrapAndPack({
  positions,
  faces,
  forcedSeams: null,
  faceGroups: null,
  marginPx: 4,
  resolution: 1024,
  fast: false,
});
```

Pass `forcedSeams` as flat vertex-index pairs to lock user seams. Pass `faceGroups` (one polygon ID per triangle) to keep quad and n-gon diagonals intact.

### Run the 12-mesh benchmark suite

1. Sync Python test dependencies: `uv sync`.
2. Fetch the public test meshes: `uv run python bench/fetch_benchmark.py`.
3. Run the evaluator against `seam-uv`: `uv run python bench/run_bench.py --method seam-uv --tag seam_uv_v06`.

The benchmark prints per-mesh metrics and writes JSON results to `results/seam_uv_v06.json`.

## Repository layout

- `crates/seam-uv-core`: core mesh prep, BVH visibility, SLIM solver, and `1024x1024` bitset packer (`#![forbid(unsafe_code)]`).
- `crates/seam-uv-cli`: native CLI binary with `--stats` JSON stage telemetry.
- `crates/seam-uv-wasm`: `cdylib` linear-memory bindings (`alloc_bytes`, `free_bytes`, `unwrap_pack_f32`, `unwrap_pack_v2_f32`).
- `wasm/seam-uv.mjs`: browser and Node ESM wrapper with async and sync loaders.
- `bench/`: frozen `metrics.py` evaluator with C++ BVH helper, benchmark runner, and QA renderer.
- `results/`: saved JSON reports from the `xatlas` baseline and every `seam-uv` version.
- `decisions.tsv`: append-only experiment log for every optimization kept or reverted.

## License

MIT. See [LICENSE](LICENSE).
