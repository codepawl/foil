const HEADER_BYTES = 20;

// The indices match unwrap_pack_v3_f32. The first item keeps the v2 behavior.
const PRESETS = ["balanced", "fewer-islands", "low-stretch", "compact"];
const SYMMETRY_AXES = ["off", "x", "y", "z"];
const FRONT_DIRECTIONS = ["auto", "x", "-x", "y", "-y", "z", "-z"];

function optionIndex(name, choices, value) {
  const index = choices.indexOf(value);
  if (index < 0) throw new RangeError(`Choose a value for ${name} from ${choices.join(", ")}`);
  return index;
}

function indexArray(values, name) {
  if (values instanceof Uint32Array) return values;
  for (const value of values) {
    if (!Number.isInteger(value) || value < 0 || value > 0xffffffff) {
      throw new RangeError(`${name} must contain unsigned 32-bit integers`);
    }
  }
  return new Uint32Array(values);
}

function geometryArrays(positions, faces) {
  const coordinates = positions instanceof Float32Array ? positions : new Float32Array(positions);
  const indices = indexArray(faces, "faces");
  if (coordinates.length === 0 || coordinates.length % 3 !== 0) {
    throw new Error("positions length must be a positive multiple of 3");
  }
  if (indices.length === 0 || indices.length % 3 !== 0) {
    throw new Error("faces length must be a positive multiple of 3");
  }
  return [coordinates, indices];
}

function checkPacking(marginPx, resolution) {
  if (!Number.isInteger(marginPx) || marginPx < 0 || marginPx > 0xffffffff) {
    throw new RangeError("Pass a nonnegative 32-bit integer for marginPx");
  }
  if (!Number.isInteger(resolution) || resolution < 1 || resolution > 0xffffffff) {
    throw new RangeError("Pass a positive 32-bit integer for resolution");
  }
}

function mask(values, name, count) {
  if (values === undefined) return null;
  if ((!Array.isArray(values) && !(values instanceof Uint8Array)) || values.length !== count) {
    throw new RangeError(`Pass ${count} entries for ${name}`);
  }
  const result = values instanceof Uint8Array ? values : new Uint8Array(count);
  for (let index = 0; index < count; index++) {
    const value = values[index];
    if (value !== 0 && value !== 1) throw new RangeError(`Use only 0 or 1 in ${name}`);
    if (result !== values) result[index] = value;
  }
  return result;
}

function sourceUvs(cornerUvs, cornerCount) {
  if (cornerUvs?.length !== 2 * cornerCount) {
    throw new Error("Pass one cornerUvs pair per triangle corner in face order");
  }
  const pairs = cornerUvs instanceof Float32Array ? cornerUvs : new Float32Array(cornerUvs);
  if (!pairs.every(Number.isFinite)) throw new Error("Pass finite coordinates in cornerUvs");
  return pairs;
}

function unwrapOptions({
  forcedSeams, faceGroups, sdLimit = 4.2, raysPerEdge = 0, fast = false,
  preset = "balanced", symmetry = "off", front = "auto",
}, faceCount, marginPx, resolution) {
  // The legacy unwrap ABI uses zero and small resolutions as default sentinels.
  if (marginPx === 0 || resolution < 64) {
    throw new RangeError("For unwrapAndPack, pass marginPx of at least 1 and resolution of at least 64");
  }
  if (!Number.isInteger(raysPerEdge) || raysPerEdge < 0 || raysPerEdge > 65535) {
    throw new RangeError("Pass an integer from 0 to 65535 for raysPerEdge");
  }
  if (!Number.isFinite(sdLimit) || sdLimit <= 1) {
    throw new RangeError("Pass a finite sdLimit greater than 1");
  }
  const seams = forcedSeams?.length ? indexArray(forcedSeams, "forcedSeams") : null;
  const groups = faceGroups?.length ? indexArray(faceGroups, "faceGroups") : null;
  if (seams && seams.length % 2 !== 0) {
    throw new Error("forcedSeams length must be a multiple of 2");
  }
  if (groups && groups.length !== faceCount) {
    throw new Error("Pass one faceGroups entry per triangle");
  }
  const artistOptions = [
    optionIndex("preset", PRESETS, preset),
    optionIndex("symmetry", SYMMETRY_AXES, symmetry),
    optionIndex("front", FRONT_DIRECTIONS, front),
  ];
  return { seams, groups, sdLimit, raysPerEdge, fast, artistOptions };
}

function prepareMesh(input, unwrap) {
  const { positions, faces, cornerUvs, materialIds } = input;
  const [coordinates, indices] = geometryArrays(positions, faces);
  const faceCount = indices.length / 3;
  const pinned = mask(input.pinnedCorners, "pinnedCorners", indices.length);
  const selected = mask(input.selectedFaces, "selectedFaces", faceCount);
  const materials = materialIds == null ? null : indexArray(materialIds, "materialIds");
  if (materials && materials.length !== faceCount) {
    throw new RangeError("Pass one materialIds entry per triangle");
  }
  const partial = pinned?.includes(1) || selected?.includes(0);
  const pairs = !unwrap || partial || cornerUvs !== undefined ? sourceUvs(cornerUvs, indices.length) : null;
  return { coordinates, indices, faceCount, pinned, selected, materials, partial, pairs };
}

function rows(values, width) {
  if (!values) return undefined;
  const output = new Array(values.length / width);
  for (let index = 0; index < output.length; index++) {
    const start = index * width;
    output[index] = width === 2 ? [values[start], values[start + 1]]
      : [values[start], values[start + 1], values[start + 2]];
  }
  return output;
}

function edgePairs(values, name, cornerCount) {
  if (values == null) return undefined;
  if (!Number.isInteger(values.length) || values.length % 2 || values.length > 2 * cornerCount) {
    throw new RangeError(`Pass ${name} as vertex pairs, at most one pair per triangle corner`);
  }
  return rows(indexArray(values, name), 2);
}

function checkAtlasOptions({ density, tileStart, tileCount }) {
  if (density !== undefined || tileStart !== undefined || tileCount !== undefined) {
    throw new Error("Use packAtlas for density and UDIM tiles");
  }
}

function toolMesh(input, operation) {
  if (operation === "pack") checkAtlasOptions(input);
  const { coordinates, indices, faceCount, pinned, selected, materials, pairs } =
    prepareMesh(input, operation === "unwrap");
  if (!coordinates.every(Number.isFinite)) throw new RangeError("Pass finite positions");
  const { faceGroups, forcedSeams, preferredEdges, protectedEdges } = input;
  if (faceGroups?.length && faceGroups.length !== faceCount) {
    throw new RangeError("Pass one faceGroups entry per triangle");
  }
  if (operation === "straighten" && !faceGroups?.length) {
    throw new RangeError("Pass faceGroups to identify the quads in a strip");
  }
  return {
    positions: rows(coordinates, 3),
    faces: rows(indices, 3),
    corner_uvs: rows(pairs, 2),
    pinned_corners: pinned ? Array.from(pinned) : undefined,
    selected_faces: selected ? Array.from(selected) : undefined,
    materials: materials ? Array.from(materials) : undefined,
    face_groups: faceGroups?.length ? Array.from(indexArray(faceGroups, "faceGroups")) : undefined,
    forced_seams: edgePairs(forcedSeams, "forcedSeams", indices.length),
    preferred_edges: edgePairs(preferredEdges, "preferredEdges", indices.length),
    protected_edges: edgePairs(protectedEdges, "protectedEdges", indices.length),
  };
}

function toolRequest(operation, input) {
  const { resolution = 1024, marginPx = 4, lockRotation = false } = input;
  checkPacking(marginPx, resolution);
  if (typeof lockRotation !== "boolean") throw new TypeError("Pass a boolean lockRotation");
  const sources = operation === "pack" ? input.meshes : [input];
  if (!Array.isArray(sources) || !sources.length || sources.length > 1024) {
    throw new RangeError("Pass between 1 and 1024 meshes");
  }
  let vertices = 0;
  let triangles = 0;
  for (const source of sources) {
    vertices += source.positions.length / 3;
    triangles += source.faces.length / 3;
    if (vertices > 6_000_000 || triangles > 2_000_000) {
      throw new RangeError("Process at most 6 million vertices and 2 million triangles at once");
    }
  }
  const request = { operation, resolution, margin_px: marginPx, lock_rotation: lockRotation };
  if (operation !== "pack") checkAtlasOptions(input);
  for (const name of ["density", "tileStart", "tileCount", "tinyPx", "stretchLimit", "maxFaces"]) {
    if (input[name] !== undefined && !Number.isFinite(input[name])) {
      throw new RangeError(`Pass a finite number for ${name}`);
    }
  }
  if (operation === "unwrap") {
    if (input.fast || input.raysPerEdge || input.sdLimit !== undefined) {
      throw new Error("Omit fast, raysPerEdge and sdLimit when painting seams");
    }
    if (marginPx < 1 || resolution < 64) {
      throw new RangeError("For unwrapPainted, pass marginPx of at least 1 and resolution of at least 64");
    }
    request.preset = input.preset;
    request.front = input.front;
    request.symmetry = input.symmetry;
  } else if (operation === "pack") {
    request.density = input.density;
    request.tile_start = input.tileStart;
    request.tile_count = input.tileCount;
  } else if (operation === "diagnose") {
    request.tiny_px = input.tinyPx;
    request.stretch_limit = input.stretchLimit;
  } else if (operation === "cleanup") {
    request.max_faces = input.maxFaces;
  }
  request.meshes = sources.map(source => toolMesh(source, operation));
  const json = JSON.stringify(request);
  if (json.length > 64 * 1024 * 1024) {
    throw new RangeError("UV request exceeds 64 MiB. Process fewer triangles at once.");
  }
  return new TextEncoder().encode(json);
}

function layout({ uvs, face_uvs }) {
  return { uvs: new Float32Array(uvs.flat()), faceUvs: new Uint32Array(face_uvs.flat()) };
}

function bindFoilInstance(instance) {
  const exports = instance.exports;
  const textDecoder = new TextDecoder("utf-8");

  function invoke(operation, jsonOnly = false) {
    const inputs = [];
    let outputPointer = 0;
    let totalByteLen = 0;

    function copyInput(array) {
      if (!array?.byteLength) return 0;
      const pointer = exports.alloc_bytes(array.byteLength) >>> 0;
      if (!pointer) throw new Error("foil-wasm could not allocate the input buffer");
      inputs.push([pointer, array.byteLength]);
      new Uint8Array(exports.memory.buffer, pointer, array.byteLength).set(
        new Uint8Array(array.buffer, array.byteOffset, array.byteLength),
      );
      return pointer;
    }

    try {
      outputPointer = operation(copyInput) >>> 0;
      if (!outputPointer) throw new Error("foil-wasm returned a null output pointer");
      const headerView = new DataView(exports.memory.buffer, outputPointer, HEADER_BYTES);
      totalByteLen = headerView.getUint32(0, true);
      const status = headerView.getUint32(4, true);
      const uvCount = headerView.getUint32(8, true);
      const outFaceCount = headerView.getUint32(12, true);
      const statsJsonLen = headerView.getUint32(16, true);

      const memoryBytes = new Uint8Array(exports.memory.buffer);
      if (status !== 0) {
        const errSlice = memoryBytes.subarray(
          outputPointer + HEADER_BYTES,
          outputPointer + HEADER_BYTES + statsJsonLen,
        );
        throw new Error(textDecoder.decode(errSlice));
      }

      const uvsOffset = outputPointer + HEADER_BYTES;
      const uvsByteLen = uvCount * 2 * 4;
      const faceUvsOffset = uvsOffset + uvsByteLen;
      const faceUvsByteLen = outFaceCount * 3 * 4;
      const statsOffset = faceUvsOffset + faceUvsByteLen;
      const statsBytes = memoryBytes.subarray(statsOffset, statsOffset + statsJsonLen);
      const stats = JSON.parse(textDecoder.decode(statsBytes));
      if (jsonOnly) return stats;

      const uvs = new Float32Array(
        exports.memory.buffer.slice(uvsOffset, uvsOffset + uvsByteLen),
      );
      const faceUvs = new Uint32Array(
        exports.memory.buffer.slice(faceUvsOffset, faceUvsOffset + faceUvsByteLen),
      );
      return { uvs, faceUvs, stats };
    } finally {
      for (const [pointer, length] of inputs) {
        exports.free_bytes(pointer, length);
      }
      if (outputPointer !== 0 && totalByteLen > 0) {
        exports.free_bytes(outputPointer, totalByteLen);
      }
    }
  }

  function run(method, input) {
    const { lockRotation = false, marginPx = 4, resolution = 1024 } = input;
    checkAtlasOptions(input);
    if (input.preferredEdges?.length || input.protectedEdges?.length) {
      throw new Error("Use unwrapPainted for preferredEdges and protectedEdges");
    }
    checkPacking(marginPx, resolution);
    const unwrap = method === "unwrapAndPack";
    const { coordinates, indices, faceCount, pinned, selected, materials, partial, pairs } = prepareMesh(input, unwrap);
    if (typeof lockRotation !== "boolean" || (lockRotation && method === "optimizeUvs")) {
      throw new TypeError("Pass a boolean lockRotation only when unwrapping or packing");
    }
    const options = unwrap ? unwrapOptions(input, faceCount, marginPx, resolution) : {};
    const edits = partial || materials || lockRotation;
    if (edits && !exports.edit_uvs_f32) {
      throw new Error("Load a foil WASM build with support for UV edit constraints");
    }
    return invoke(copyInput => {
      const mesh = [copyInput(coordinates), coordinates.length / 3, copyInput(indices), faceCount];
      if (!unwrap && !edits) {
        const operation = method === "packUvs" ? exports.pack_uvs_f32 : exports.optimize_uvs_f32;
        if (!operation) throw new Error("Load a foil WASM build with support for existing UVs");
        return operation(...mesh, copyInput(pairs), indices.length, marginPx, resolution);
      }
      const { seams, groups, sdLimit = 0, raysPerEdge = 0, fast, artistOptions = [0, 0, 0] } = options;
      const args = [
        ...mesh, copyInput(seams), seams ? seams.length / 2 : 0,
        copyInput(groups), groups?.length ?? 0, marginPx, resolution, sdLimit, raysPerEdge, fast ? 1 : 0,
      ];
      if (edits) {
        const operation = unwrap ? 0 : method === "packUvs" ? 1 : 2;
        return exports.edit_uvs_f32(
          ...args, ...artistOptions, operation, copyInput(pairs),
          copyInput(pinned), copyInput(selected), copyInput(materials), lockRotation ? 1 : 0,
        );
      }
      if (artistOptions.every(index => index === 0)) return exports.unwrap_pack_v2_f32(...args);
      if (!exports.unwrap_pack_v3_f32) {
        throw new Error("Load a foil WASM build that supports preset, symmetry and front");
      }
      return exports.unwrap_pack_v3_f32(...args, ...artistOptions);
    });
  }

  function tools(operation, input) {
    if (!exports.uv_tools_json) throw new Error("Load a foil WASM build with UV tools");
    const request = toolRequest(operation, input);
    const result = invoke(copy => exports.uv_tools_json(copy(request), request.length), true);
    if (operation === "pack") return result.meshes.map(layout);
    const [mesh] = result.meshes;
    if (operation !== "diagnose") return layout(mesh);
    const { faces, density, island_count, overlap_pairs, close_pairs } = mesh.diagnostics;
    return { faces, density, islandCount: island_count, overlapPairs: overlap_pairs, closePairs: close_pairs };
  }

  return {
    unwrapAndPack: input => run("unwrapAndPack", input),
    packUvs: input => run("packUvs", input),
    optimizeUvs: input => run("optimizeUvs", input),
    diagnoseUvs: input => tools("diagnose", input),
    cleanupUvs: input => tools("cleanup", input),
    straightenUvs: input => tools("straighten", input),
    unwrapPainted: input => tools("unwrap", input),
    packAtlas: input => tools("pack", input),
  };
}

/**
 * Loads foil WebAssembly asynchronously from bytes or a compiled WebAssembly.Module.
 */
export async function loadFoilWasm(wasmSource) {
  if (wasmSource instanceof WebAssembly.Module) {
    const instance = await WebAssembly.instantiate(wasmSource, {});
    return bindFoilInstance(instance);
  }
  const bytes = wasmSource instanceof Uint8Array ? wasmSource : new Uint8Array(wasmSource);
  const compiled = await WebAssembly.instantiate(bytes, {});
  return bindFoilInstance(compiled.instance);
}

/**
 * Loads foil WebAssembly synchronously from bytes or a compiled WebAssembly.Module.
 */
export function loadFoilWasmSync(wasmSource) {
  const module =
    wasmSource instanceof WebAssembly.Module
      ? wasmSource
      : new WebAssembly.Module(
          wasmSource instanceof Uint8Array ? wasmSource : new Uint8Array(wasmSource),
        );
  return bindFoilInstance(new WebAssembly.Instance(module, {}));
}
