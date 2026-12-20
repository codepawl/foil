# @codepawlhq/foil

`foil` unwraps a mesh into a square texture atlas. You can also repack existing islands or reduce area distortion inside them.
The package includes WebAssembly and TypeScript declarations. You do not need a Rust toolchain.

## Install

For Three.js projects, install both packages. The adapter supports Three.js versions from `0.180.0` up to, but excluding, `1.0.0`.

```sh
npm install @codepawlhq/foil three
```

For TypeScript, install the matching version of `@types/three` as a development dependency.
For [typed arrays](#typed-arrays) alone, omit `three` from the command.

### Build the package locally

The published 0.1.0 package predates the UV Editor tools. Run these commands from the repository root to create a local package.

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --release -p foil-wasm --target wasm32-unknown-unknown
npm pack ./wasm
```

Install the resulting `.tgz` file in the consuming project with `npm install /path/to/package.tgz three`.

## Three.js

The adapter returns a new indexed `BufferGeometry`. It keeps the original `uv` channel and writes to `uv1` by default.

```js
import { BoxGeometry, Mesh } from "three";
import { unwrap, pack, optimize } from "@codepawlhq/foil/three";

const mesh = new Mesh(new BoxGeometry());
mesh.geometry = await unwrap(mesh.geometry, { resolution: 2048, marginPx: 4 });
console.log(mesh.geometry.hasAttribute("uv1")); // true

// Keep a copy of each step in a separate channel.
mesh.geometry = await optimize(mesh.geometry, { sourceChannel: "uv1", channel: "uv2" });
mesh.geometry = await pack(mesh.geometry, { sourceChannel: "uv2", channel: "uv3" });
```

You can call each operation independently. By default, `pack` and `optimize` read `uv`.

- `unwrap` chooses seams and packs the result. Pass `forcedSeams` as vertex index pairs or `faceGroups` as one polygon ID per triangle.
- `pack` fits existing islands into one texture. It keeps their shapes.
- `optimize` adjusts UVs inside each island. It keeps the boundary fixed.

For unwrapping, use a margin of at least one pixel and a resolution of at least 64.
Packing rounds the gutter to an even number of cells on a 1024 grid, between 2 and 16 cells.

The adapter processes all triangles, including triangles outside the draw range. It copies vertex attributes, morph targets, material groups and the draw range. It splits vertices at new UV seams. It accepts indexed and nonindexed geometry with Float32 positions, including interleaved attributes. Convert half floats to Float32 before use. Instancing and indirect draws need a regular geometry first.

Choose `uv`, `uv1`, `uv2` or `uv3` for either channel. If the output channel already exists, select another channel or set `overwrite: true`. Overwriting `uv` in the result can invalidate existing tangents. Recompute them before normal mapping.

`worker: true` runs the solver in a separate worker for each call. Leave the input unchanged until the promise resolves. The default runs the solver on the calling thread. Browser builds need a bundler that handles module workers and `new URL` assets.

## Choose seams for painting

Build from source to use these settings. The 0.1.0 package predates the artist controls.
Both `unwrap` and `unwrapAndPack` accept them. This example favors fewer islands and discourages cuts on the side facing positive Z.

```js
const atlas = await unwrap(geometry, {
  preset: "fewer-islands",
  front: "z",
  worker: true,
});
```

| Preset | Goal |
| --- | --- |
| `balanced` (default) | Keep the original foil settings. |
| `fewer-islands` | Join small islands when the surface allows it. |
| `low-stretch` | Reduce stretching where a texture follows a curved surface. |
| `compact` | Use more of the texture square. |

`front` points toward the viewer in local coordinates. It accepts `"x"`, `"-x"`, `"y"`, `"-y"`, `"z"` or `"-z"`. The default `"auto"` gives no axis priority.

For matching halves, `symmetry: "x"` mirrors the layout across a plane through the center of the bounding box, perpendicular to X.
The packer places matching islands side by side with their edges mirrored. Each half gets its own texture space. The mesh needs matching sides with edges along the plane.
The other choices are `"y"`, `"z"` and `"off"` (default).

## Edit part of a UV map

Build from source for these options. To keep a painted area in place, select only the triangles you want to change. This example repacks the second triangle of a plane into the space left by the first.

```js
import { PlaneGeometry } from "three";
import { pack } from "@codepawlhq/foil/three";

const plane = new PlaneGeometry();
plane.getAttribute("uv").array.set([0,0.4, 0.4,0.4, 0,0, 0.4,0]);
const edited = await pack(plane, {
  sourceChannel: "uv",
  channel: "uv1",
  selectedFaces: new Uint8Array([0, 1]),
  lockRotation: true,
  worker: true,
});
```

- `selectedFaces` takes one 0 or 1 per triangle. Use 1 to edit a triangle and 0 to copy its UVs. Select at least one triangle. If you use `faceGroups`, select whole polygons.
- `pinnedCorners` takes one 0 or 1 per triangle corner in index order. A 1 keeps that UV fixed. During unwrap it fixes the whole triangle or polygon. During packing it fixes the whole island in the selection. During optimization it fixes that UV vertex.
- `lockRotation: true` keeps the orientation of each island during packing. On unwrap, foil still computes the initial orientation.
- `splitByMaterial: true` cuts islands where adjacent triangles have different `materialIndex` values. If you supply geometry groups, cover every triangle exactly once. For custom assignments, omit this flag and pass `materialIds` with one unsigned integer per triangle. Give each polygon a single material.

For pins or a partial selection, `unwrap` reads `sourceChannel` just like `pack`. The source defaults to `uv`. The packer leaves room for fixed triangles and reports an error if the remaining islands cannot fit.

## Inspect stretch and overlap

Build from source for these tools. `diagnose` reads a UV channel without changing the geometry. Its `faces` array follows the triangle order.
This preview colors uniform triangles blue, stretched triangles red and degenerate triangles yellow.

```js
import * as THREE from "three";
import { diagnose } from "@codepawlhq/foil/three";

const source = new THREE.PlaneGeometry(2, 1);
const report = await diagnose(source, { resolution: 1024, worker: true });
const display = source.index ? source.toNonIndexed() : source.clone();
const colors = [];
for (const { flags, stretch } of report.faces) {
  const red = Math.min(1, stretch - 1);
  const rgb = flags & 2 ? [1, 1, 0] : [red, 0, 1 - red];
  for (let corner = 0; corner < 3; corner++) colors.push(...rgb);
}
display.setAttribute("color", new THREE.Float32BufferAttribute(colors, 3));
const preview = new THREE.Mesh(display, new THREE.MeshBasicMaterial({ vertexColors: true }));
const scene = new THREE.Scene();
scene.add(preview);
```

`stretch` divides the largest local scale by the smallest. A ratio of 1 means uniform scale. Degenerate triangles report 0.
Each face also reports its `island` index, `density` in pixels per meter and a bit mask named `flags`.

| Bit value | Meaning |
| --- | --- |
| 1 | Negative UV winding |
| 2 | Degenerate triangle in 3D or UV space |
| 4 | Overlap |
| 8 | Island area below `tinyPx` (default 16 square pixels) |
| 16 | Gap between islands below `marginPx` |
| 32 | Stretch above `stretchLimit` (default 1.5) |

The report includes `islandCount`, overall `density` and counts of triangle pairs that overlap (`overlapPairs`) or lack space (`closePairs`).

## Paint seams and repair islands

Balanced and Compact try joining tiny islands when you unwrap without painted cuts or fast mode. To guide its cuts, pass flat pairs of vertex indices.
`preferredEdges` makes cuts more likely. `protectedEdges` keeps shared edges connected. A conflict with a forced seam or material boundary stops the operation.
For painted seams, leave symmetry off and omit `fast`, `sdLimit` and `raysPerEdge`.

```js
import { PlaneGeometry } from "three";
import { cleanup, straighten, unwrap } from "@codepawlhq/foil/three";

const strip = new PlaneGeometry(2, 1, 2, 1);
const painted = await unwrap(strip, { preferredEdges: [1, 4], protectedEdges: [1, 3] });
const cleaned = await cleanup(painted, { sourceChannel: "uv1", channel: "uv2", maxFaces: 8 });
const straight = await straighten(strip, { faceGroups: [0, 0, 1, 1] });
```

`cleanup` tries to join neighboring islands on an existing UV map. Set `maxFaces` from 1 to 128 triangles. Pass `forcedSeams` to keep specific cuts.

`straighten` aligns an open strip of quads. Give both triangles of each quad the same polygon ID in `faceGroups`. Select complete quads.
Both tools respect pins and selection.

## Pack separate meshes together

`packMany` returns one new geometry per input in the same order. It packs all movable islands into a shared atlas.
For density in pixels per meter, use positions in meters. The solver reads local positions and ignores object transforms.

```js
import { PlaneGeometry } from "three";
import { packMany } from "@codepawlhq/foil/three";

const [first, second] = await packMany([new PlaneGeometry(), new PlaneGeometry()], {
  resolution: 1024, density: 768, tileStart: 1001, tileCount: 2, worker: true,
});
```

Shared atlases and UDIM layouts support margins up to 1/16 of the texture width.
`density: 0` fits the islands while keeping their relative sizes. A positive value sets the target density.
If the islands cannot fit at that density, packing fails. Increase `tileCount` or reduce `density`.

Choose up to 100 consecutive UDIM tiles from 1001 to 1999. The default uses only 1001. UVs outside the unit square need a material that handles UDIM tiles.

For masks or material IDs, pass one object per geometry in `edits`, such as `edits: [{ selectedFaces: [1, 0] }, {}]`.
For a single mesh, `pack` accepts the same density and tile settings. Pass masks directly to `pack`.

## Typed arrays

The core entry point works without Three.js.

```js
import { loadFoil } from "@codepawlhq/foil";

const foil = await loadFoil();
const mesh = {
  positions: new Float32Array([0,0,0, 1,0,0, 0,1,0]),
  faces: new Uint32Array([0,1,2]),
};
const { uvs, faceUvs, stats } = foil.unwrapAndPack(mesh);
const cornerUvs = new Float32Array([0,0, 1,0, 0,1]);
const packed = foil.packUvs({ ...mesh, cornerUvs });
const relaxed = foil.optimizeUvs({ ...mesh, cornerUvs });
```

Each `faceUvs` entry indexes one pair in `uvs`. The entries follow the same corner order as `faces`. Each input corner needs two numbers in `cornerUvs`. For partial unwraps or pins, supply `cornerUvs` to `unwrapAndPack` as well. The masks, `materialIds` and `lockRotation` work the same way as in Three.js.

For a custom loader, pass bytes or a compiled WebAssembly module to `loadFoilWasm` or `loadFoilWasmSync`.

`foil.diagnoseUvs({ ...mesh, cornerUvs })` returns the same report as `diagnose`.
`foil.cleanupUvs`, `foil.straightenUvs` and `foil.unwrapPainted` return `{ uvs, faceUvs }`.
`foil.packAtlas({ meshes: [{ ...mesh, cornerUvs }], density: 256 })` returns one such result per mesh.

These tools accept up to 1024 meshes with 2 million triangles and 6 million vertices in total.
The WebAssembly bridge limits JSON requests to 64 MiB and results to 128 MiB. Ordinary unwrap, pack and optimize calls still use binary buffers.
