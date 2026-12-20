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
The two halves occupy separate texture space. The mesh needs matching sides with edges along the plane.
The other choices are `"y"`, `"z"` and `"off"` (default).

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

Each `faceUvs` entry indexes one pair in `uvs`. The entries follow the same corner order as `faces`. Each input corner needs two numbers in `cornerUvs`. For a custom loader, pass bytes or a compiled WebAssembly module to `loadFoilWasm` or `loadFoilWasmSync`.
