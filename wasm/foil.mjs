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

function bindFoilInstance(instance) {
  const exports = instance.exports;
  const textDecoder = new TextDecoder("utf-8");

  function invoke(operation) {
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

      const uvs = new Float32Array(
        exports.memory.buffer.slice(uvsOffset, uvsOffset + uvsByteLen),
      );
      const faceUvs = new Uint32Array(
        exports.memory.buffer.slice(faceUvsOffset, faceUvsOffset + faceUvsByteLen),
      );
      const statsBytes = memoryBytes.subarray(statsOffset, statsOffset + statsJsonLen);
      const stats = JSON.parse(textDecoder.decode(statsBytes));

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

  function unwrapAndPack({
    positions,
    faces,
    forcedSeams = null,
    faceGroups = null,
    marginPx = 4,
    resolution = 1024,
    sdLimit = 4.2,
    raysPerEdge = 0,
    fast = false,
    preset = "balanced",
    symmetry = "off",
    front = "auto",
  }) {
    const [coordinates, indices] = geometryArrays(positions, faces);
    checkPacking(marginPx, resolution);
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
    if (groups && groups.length !== indices.length / 3) {
      throw new Error("Pass one faceGroups entry per triangle");
    }
    const artistOptions = [
      optionIndex("preset", PRESETS, preset),
      optionIndex("symmetry", SYMMETRY_AXES, symmetry),
      optionIndex("front", FRONT_DIRECTIONS, front),
    ];
    const useArtistOptions = artistOptions.some(index => index !== 0);
    const operation = useArtistOptions ? exports.unwrap_pack_v3_f32 : exports.unwrap_pack_v2_f32;
    if (!operation) {
      throw new Error("Load a foil WASM build that supports preset, symmetry and front");
    }
    return invoke((copyInput) =>
      operation(
        copyInput(coordinates),
        coordinates.length / 3,
        copyInput(indices),
        indices.length / 3,
        copyInput(seams),
        seams ? seams.length / 2 : 0,
        copyInput(groups),
        groups?.length ?? 0,
        marginPx >>> 0,
        resolution >>> 0,
        sdLimit,
        raysPerEdge >>> 0,
        fast ? 1 : 0,
        ...(useArtistOptions ? artistOptions : []),
      ),
    );
  }

  function existingUvs(operation, { positions, faces, cornerUvs, marginPx = 4, resolution = 1024 }) {
    const [coordinates, indices] = geometryArrays(positions, faces);
    if (cornerUvs?.length !== 2 * indices.length) {
      throw new Error("Pass one cornerUvs pair per triangle corner in face order");
    }
    const pairs = cornerUvs instanceof Float32Array ? cornerUvs : new Float32Array(cornerUvs);
    if (!pairs.every(Number.isFinite)) {
      throw new Error("Pass finite coordinates in cornerUvs");
    }
    checkPacking(marginPx, resolution);
    if (!operation) {
      throw new Error("Load a foil WASM build with support for existing UVs");
    }
    return invoke((copyInput) =>
      operation(
        copyInput(coordinates),
        coordinates.length / 3,
        copyInput(indices),
        indices.length / 3,
        copyInput(pairs),
        indices.length,
        marginPx,
        resolution,
      ),
    );
  }

  return {
    unwrapAndPack,
    packUvs: (input) => existingUvs(exports.pack_uvs_f32, input),
    optimizeUvs: (input) => existingUvs(exports.optimize_uvs_f32, input),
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
