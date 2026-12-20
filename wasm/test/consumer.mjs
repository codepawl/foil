import assert from "node:assert/strict";
import test from "node:test";
import * as THREE from "three";
import { loadFoil } from "@codepawlhq/foil";
import { unwrap, pack, optimize } from "@codepawlhq/foil/three";

function compareCorners(source, output) {
  assert.ok(output.index);
  assert.deepEqual(output.groups, source.groups);
  assert.deepEqual(output.drawRange, source.drawRange);
  assert.equal(output.morphTargetsRelative, source.morphTargetsRelative);
  assert.equal(output.index.count, source.index?.count ?? source.attributes.position.count);
  assert.ok(output.attributes.uv1.array.every(value => Number.isFinite(value) && value >= 0 && value <= 1));
  const channels = geometry => [
    ...Object.values(geometry.attributes).filter(attribute => attribute !== geometry.attributes.uv1),
    ...Object.values(geometry.morphAttributes).flat(),
  ];
  const attributes = channels(output);
  for (const [channel, original] of channels(source).entries()) {
    const remapped = attributes[channel];
    assert.equal(remapped.normalized, original.normalized);
    assert.equal(remapped.array.constructor, original.array.constructor);
    for (let corner = 0; corner < output.index.count; corner++) {
      const vertex = source.index ? source.index.getX(corner) : corner;
      const target = output.index.getX(corner);
      for (let axis = 0; axis < original.itemSize; axis++) {
        assert.equal(remapped.getComponent(target, axis), original.getComponent(vertex, axis));
      }
    }
  }
}

test("unwrap splits a forced seam, keeps attributes and transfers no source buffers", async () => {
  const source = new THREE.PlaneGeometry();
  source.setAttribute("color", new THREE.Uint8BufferAttribute(Array.from({ length: 12 }, (_, i) => i), 3, true));
  source.setAttribute("skinIndex", new THREE.Uint16BufferAttribute(Array.from({ length: 16 }, (_, i) => i), 4));
  source.setAttribute("skinWeight", new THREE.Float32BufferAttribute(Array(16).fill(0.25), 4));
  source.morphTargetsRelative = true;
  source.morphAttributes.position = [source.attributes.normal.clone()];
  const options = { forcedSeams: new Uint32Array([1, 2]) };
  const direct = await unwrap(source, options);
  const threaded = await unwrap(source, { ...options, worker: true });
  assert.equal(source.hasAttribute("uv1"), false);
  assert.equal(source.attributes.position.count, 4);
  assert.equal(source.attributes.position.array.length, 12);
  assert.equal(options.forcedSeams.length, 2);
  assert.equal(direct.attributes.position.count, 6);
  compareCorners(source, threaded);
  assert.deepEqual(threaded.attributes.uv1.array, direct.attributes.uv1.array);
  assert.deepEqual(threaded.index.array, direct.index.array);
});

test("direct and worker unwrap both apply symmetry and validate artist settings", async () => {
  const source = new THREE.BufferGeometry();
  source.setAttribute("position", new THREE.Float32BufferAttribute([
    -1,0,0, 0,-1,0, 0,1,0, 1,0,0,
  ], 3));
  source.setIndex([0,1,2, 3,2,1]);
  const options = { preset: "fewer-islands", symmetry: "x", front: "z" };
  const direct = await unwrap(source, options);
  const threaded = await unwrap(source, { ...options, worker: true });
  assert.equal(direct.attributes.position.count, 6);
  compareCorners(source, threaded);
  assert.deepEqual(threaded.attributes.uv1.array, direct.attributes.uv1.array);
  assert.deepEqual(threaded.index.array, direct.index.array);
  await assert.rejects(unwrap(source, { worker: true, preset: "unknown" }), /preset/);
});

test("unwrap preserves material groups on indexed and nonindexed meshes", async () => {
  const box = new THREE.BoxGeometry();
  for (const source of [box, box.toNonIndexed()]) {
    source.setDrawRange(0, 6);
    compareCorners(source, await unwrap(source));
  }
});

test("unwrap supports interleaved positions and UVs", async () => {
  const mesh = new THREE.BufferGeometry();
  const buffer = new THREE.InterleavedBuffer(new Float32Array([
    0,0,0, 0,0,  1,0,0, 1,0,  0,1,0, 0,1,
  ]), 5);
  mesh.setAttribute("position", new THREE.InterleavedBufferAttribute(buffer, 3, 0));
  mesh.setAttribute("uv", new THREE.InterleavedBufferAttribute(buffer, 2, 3));
  const output = await unwrap(mesh);
  assert.deepEqual([...output.attributes.position.array], [0,0,0, 1,0,0, 0,1,0]);
  assert.deepEqual([...output.attributes.uv.array], [0,0, 1,0, 0,1]);
});

test("validate channels and preserve previous UV layers by default", async () => {
  const source = new THREE.PlaneGeometry();
  await assert.rejects(unwrap(source, { channel: "uv" }), /overwrite/);
  await assert.rejects(unwrap(source, { channel: "normal" }), /channel/);
  await assert.rejects(pack(source, { sourceChannel: "uv3" }), /sourceChannel/);
  const original = source.attributes.uv.array.slice();
  const replaced = await unwrap(source, { channel: "uv", overwrite: true });
  assert.notDeepEqual(replaced.attributes.uv.array, original);
  assert.deepEqual(source.attributes.uv.array, original);
});

test("pack and optimize use the requested channel on the installed wasm binary", async () => {
  const source = new THREE.PlaneGeometry();
  source.setAttribute("uv2", new THREE.Float32BufferAttribute([3,3, 4,3, 3,2, 4,2], 2));
  const settings = { sourceChannel: "uv2" };
  const packed = await pack(source, { ...settings, worker: true });
  compareCorners(source, packed);
  const optimized = await optimize(source, { ...settings, channel: "uv3" });
  assert.deepEqual(optimized.attributes.uv3.array, optimized.attributes.uv2.array);
  assert.equal(source.hasAttribute("uv3"), false);
  const foil = await loadFoil();
  assert.equal(typeof foil.packUvs, "function");
  assert.equal(typeof foil.optimizeUvs, "function");
});
