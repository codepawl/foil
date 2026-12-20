import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { loadFoilWasm, loadFoilWasmSync } from "./foil.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const WASM_PATH = resolve(ROOT, "target/wasm32-unknown-unknown/release/foil_wasm.wasm");

function parseObj(objText) {
  const rawPositions = [];
  const rawFaces = [];
  for (const line of objText.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith("v ")) {
      const parts = trimmed.split(/\s+/);
      rawPositions.push(Number(parts[1]), Number(parts[2]), Number(parts[3]));
    } else if (trimmed.startsWith("f ")) {
      const tokens = trimmed
        .slice(2)
        .trim()
        .split(/\s+/)
        .map((token) => Number.parseInt(token.split("/")[0], 10) - 1);
      for (let corner = 1; corner + 1 < tokens.length; corner++) {
        rawFaces.push(tokens[0], tokens[corner], tokens[corner + 1]);
      }
    }
  }
  return {
    positions: new Float32Array(rawPositions),
    faces: new Uint32Array(rawFaces),
  };
}

function triangleArea3d(positions, vertexA, vertexB, vertexC) {
  const ax = positions[vertexA * 3];
  const ay = positions[vertexA * 3 + 1];
  const az = positions[vertexA * 3 + 2];
  const abx = positions[vertexB * 3] - ax;
  const aby = positions[vertexB * 3 + 1] - ay;
  const abz = positions[vertexB * 3 + 2] - az;
  const acx = positions[vertexC * 3] - ax;
  const acy = positions[vertexC * 3 + 1] - ay;
  const acz = positions[vertexC * 3 + 2] - az;
  const crossX = aby * acz - abz * acy;
  const crossY = abz * acx - abx * acz;
  const crossZ = abx * acy - aby * acx;
  return 0.5 * Math.hypot(crossX, crossY, crossZ);
}

function assertValidUvResult(positions, faces, result, label) {
  assert.equal(result.faceUvs.length, faces.length);
  assert.ok(result.uvs.length >= 6);
  for (let uvCoordIndex = 0; uvCoordIndex < result.uvs.length; uvCoordIndex++) {
    const value = result.uvs[uvCoordIndex];
    assert.ok(Number.isFinite(value), `${label}: Non-finite UV coordinate at index ${uvCoordIndex}`);
    assert.ok(value >= -1e-5 && value <= 1.00001, `${label}: UV coordinate out of [0,1]: ${value}`);
  }

  let flipped = 0;
  const faceCount = faces.length / 3;
  for (let faceIndex = 0; faceIndex < faceCount; faceIndex++) {
    const posA = faces[faceIndex * 3];
    const posB = faces[faceIndex * 3 + 1];
    const posC = faces[faceIndex * 3 + 2];
    if (triangleArea3d(positions, posA, posB, posC) <= 1e-12) {
      continue;
    }
    const uvA = result.faceUvs[faceIndex * 3];
    const uvB = result.faceUvs[faceIndex * 3 + 1];
    const uvC = result.faceUvs[faceIndex * 3 + 2];
    const u0 = result.uvs[uvA * 2];
    const v0 = result.uvs[uvA * 2 + 1];
    const u1 = result.uvs[uvB * 2];
    const v1 = result.uvs[uvB * 2 + 1];
    const u2 = result.uvs[uvC * 2];
    const v2 = result.uvs[uvC * 2 + 1];
    const signedDoubleArea = (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0);
    if (signedDoubleArea <= 0.0) {
      flipped += 1;
    }
  }
  assert.equal(flipped, 0, `${label} produced ${flipped} flipped triangles in WASM`);
}

function makeSubdividedTorus(majorSteps, minorSteps) {
  const majorRadius = 1.0;
  const minorRadius = 0.35;
  const positions = new Float32Array(majorSteps * minorSteps * 3);
  const faces = new Uint32Array(majorSteps * minorSteps * 2 * 3);

  let posOffset = 0;
  for (let majorIndex = 0; majorIndex < majorSteps; majorIndex++) {
    const theta = (2.0 * Math.PI * majorIndex) / majorSteps;
    for (let minorIndex = 0; minorIndex < minorSteps; minorIndex++) {
      const phi = (2.0 * Math.PI * minorIndex) / minorSteps;
      const radial = majorRadius + minorRadius * Math.cos(phi);
      positions[posOffset++] = radial * Math.cos(theta);
      positions[posOffset++] = radial * Math.sin(theta);
      positions[posOffset++] = minorRadius * Math.sin(phi);
    }
  }

  let faceOffset = 0;
  for (let majorIndex = 0; majorIndex < majorSteps; majorIndex++) {
    const nextMajor = (majorIndex + 1) % majorSteps;
    for (let minorIndex = 0; minorIndex < minorSteps; minorIndex++) {
      const nextMinor = (minorIndex + 1) % minorSteps;
      const vert00 = majorIndex * minorSteps + minorIndex;
      const vert10 = nextMajor * minorSteps + minorIndex;
      const vert11 = nextMajor * minorSteps + nextMinor;
      const vert01 = majorIndex * minorSteps + nextMinor;
      faces[faceOffset++] = vert00;
      faces[faceOffset++] = vert10;
      faces[faceOffset++] = vert11;
      faces[faceOffset++] = vert00;
      faces[faceOffset++] = vert11;
      faces[faceOffset++] = vert01;
    }
  }
  return { positions, faces };
}

test("foil-wasm unwraps spot and fandisk cleanly with 0 flips", async () => {
  const wasmBytes = await readFile(WASM_PATH);
  const { unwrapAndPack } = await loadFoilWasm(wasmBytes);

  for (const [meshName, maxCharts] of [
    ["spot", 40],
    ["fandisk", 25],
  ]) {
    const objText = await readFile(resolve(ROOT, `data/meshes/${meshName}.obj`), "utf8");
    const { positions, faces } = parseObj(objText);
    const startMs = performance.now();
    const result = unwrapAndPack({
      positions,
      faces,
      marginPx: 4,
      resolution: 1024,
      sdLimit: 4.2,
    });
    const elapsedMs = performance.now() - startMs;

    assertValidUvResult(positions, faces, result, meshName);
    assert.ok(
      result.stats.chart_count <= maxCharts,
      `${meshName} produced ${result.stats.chart_count} charts > ${maxCharts}`,
    );

    console.log(
      `[WASM] ${meshName}: charts=${result.stats.chart_count}, uvs=${result.uvs.length / 2}, flipped=0, time=${elapsedMs.toFixed(1)}ms`,
    );
  }
});

test("foil-wasm honors forcedSeams and synchronous loading", async () => {
  const wasmBytes = await readFile(WASM_PATH);
  const { unwrapAndPack } = loadFoilWasmSync(wasmBytes);

  const positions = new Float32Array([
    0, 0, 0,
    1, 0, 0,
    2, 0, 0,
    0, 1, 0,
    1, 1, 0,
    2, 1, 0,
    0, 2, 0,
    1, 2, 0,
    2, 2, 0,
  ]);
  const faces = new Uint32Array([
    0, 1, 4, 0, 4, 3,
    1, 2, 5, 1, 5, 4,
    3, 4, 7, 3, 7, 6,
    4, 5, 8, 4, 8, 7,
  ]);
  const forcedSeams = new Uint32Array([1, 4, 4, 7]);
  const result = unwrapAndPack({ positions, faces, forcedSeams });

  assertValidUvResult(positions, faces, result, "forced-plane");
  assert.ok(
    result.stats.chart_count >= 2,
    `Expected >= 2 charts from forced center seam, got ${result.stats.chart_count}`,
  );
});

test("artist settings preserve defaults and split symmetric halves into separate islands", async () => {
  const { unwrapAndPack } = loadFoilWasmSync(await readFile(WASM_PATH));
  const mesh = {
    positions: new Float32Array([-1,0,0, 0,-1,0, 0,1,0, 1,0,0]),
    faces: new Uint32Array([0,1,2, 3,2,1]),
  };
  const original = unwrapAndPack(mesh);
  assert.equal(original.stats.chart_count, 1);
  const balanced = unwrapAndPack({ ...mesh, preset: "balanced", front: "auto", symmetry: "off" });
  assert.deepEqual(balanced.uvs, original.uvs);
  assert.deepEqual(balanced.faceUvs, original.faceUvs);

  for (const preset of ["fewer-islands", "low-stretch", "compact"]) {
    const result = unwrapAndPack({ ...mesh, preset, front: "-z", symmetry: "x" });
    assertValidUvResult(mesh.positions, mesh.faces, result, preset);
    assert.equal(result.stats.chart_count, 2);
    assert.notEqual(result.faceUvs[1], result.faceUvs[5]);
    assert.notEqual(result.faceUvs[2], result.faceUvs[4]);
  }
});

test("foil-wasm handles 50,000-triangle torus in fast mode with 0 flips", async () => {
  const wasmBytes = await readFile(WASM_PATH);
  const { unwrapAndPack } = await loadFoilWasm(wasmBytes);
  // 250 * 100 * 2 = 50,000 triangles, 25,000 vertices.
  const { positions, faces } = makeSubdividedTorus(250, 100);
  assert.equal(faces.length / 3, 50000);

  const startMs = performance.now();
  const result = unwrapAndPack({
    positions,
    faces,
    marginPx: 4,
    resolution: 1024,
    sdLimit: 4.2,
    raysPerEdge: 12,
    fast: true,
  });
  const elapsedMs = performance.now() - startMs;

  assertValidUvResult(positions, faces, result, "torus-50k");
  console.log(
    `[WASM 50k fast] tris=50000, charts=${result.stats.chart_count}, uvs=${result.uvs.length / 2}, flipped=0, time=${elapsedMs.toFixed(1)}ms`,
  );
});

test("packUvs moves two existing islands into the atlas without joining their seam", async () => {
  const { packUvs } = await loadFoilWasm(await readFile(WASM_PATH));
  const positions = new Float32Array([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0]);
  const faces = new Uint32Array([0, 1, 2, 0, 2, 3]);
  const cornerUvs = new Float32Array([2, 0, 3, 0, 3, 1, 4, 0, 5, 1, 4, 1]);
  const original = cornerUvs.slice();
  const result = packUvs({ positions, faces, cornerUvs, marginPx: 8, resolution: 512 });

  assert.deepEqual(cornerUvs, original);
  assertValidUvResult(positions, faces, result, "packed square");
  assert.equal(result.stats.chart_count, 2);
  assert.notEqual(result.faceUvs[0], result.faceUvs[3]);
  assert.notEqual(result.faceUvs[2], result.faceUvs[4]);
});

test("optimizeUvs moves the interior toward the center and preserves the UV tile", async () => {
  const { optimizeUvs } = loadFoilWasmSync(await readFile(WASM_PATH));
  const positions = [0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 0.5, 0.5, 0];
  const faces = [0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4];
  const points = [[2, 0], [3, 0], [3, 1], [2, 1], [2.65, 0.4]];
  const cornerUvs = Float32Array.from(faces.flatMap((vertex) => points[vertex]));
  const result = optimizeUvs({ positions, faces, cornerUvs });

  assert.equal(result.stats.chart_count, 1);
  assert.equal(result.faceUvs.length, faces.length);
  for (const [corner, vertex] of faces.entries()) {
    const offset = result.faceUvs[corner] * 2;
    const uv = result.uvs.subarray(offset, offset + 2);
    if (vertex === 4) {
      assert.ok(Math.hypot(uv[0] - 2.5, uv[1] - 0.5) < 0.01);
    } else {
      assert.deepEqual(Array.from(uv), points[vertex]);
    }
  }
});

test("packUvs and optimizeUvs reject malformed buffers and recover after Rust errors", async () => {
  const { packUvs, optimizeUvs, unwrapAndPack } = loadFoilWasmSync(await readFile(WASM_PATH));
  const mesh = {
    positions: [0, 0, 0, 1, 0, 0, 0, 1, 0],
    faces: [0, 1, 2],
    cornerUvs: [0, 0, 1, 0, 0, 1],
  };
  assert.throws(() => unwrapAndPack({ ...mesh, raysPerEdge: -1 }), /raysPerEdge/);
  assert.throws(() => unwrapAndPack({ ...mesh, marginPx: 0 }), /marginPx/);
  assert.throws(() => unwrapAndPack({ ...mesh, resolution: 32 }), /resolution/);
  assert.throws(() => unwrapAndPack({ ...mesh, sdLimit: NaN }), /sdLimit/);
  assert.throws(() => unwrapAndPack({ ...mesh, preset: "invalid" }), /preset/);
  assert.throws(() => unwrapAndPack({ ...mesh, front: "left" }), /front/);
  assert.throws(() => unwrapAndPack({ ...mesh, symmetry: true }), /symmetry/);
  assert.throws(() => unwrapAndPack({ ...mesh, faceGroups: [1, 2] }), /faceGroups/);
  for (const operation of [packUvs, optimizeUvs]) {
    assert.throws(() => operation({ ...mesh, cornerUvs: [0, 0] }), /cornerUvs/);
    assert.throws(() => operation({ ...mesh, cornerUvs: [0, 0, 1, 0, NaN, 1] }), /finite/);
    assert.throws(() => operation({ ...mesh, faces: [0, 1, 1.5] }), /integer/);
    assert.throws(() => operation({ ...mesh, faces: [0, 1, 3] }), /outside/);
    assert.throws(() => operation({ ...mesh, resolution: 0 }), /resolution/);
    assert.throws(() => operation({ ...mesh, marginPx: -1 }), /marginPx/);
    assert.throws(() => operation({ ...mesh, cornerUvs: [0, 0, 0, 0, 0, 0] }), /area/);
    assertValidUvResult(mesh.positions, mesh.faces, operation(mesh), "valid triangle");
  }
});
