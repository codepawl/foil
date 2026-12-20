export interface Mesh {
  positions: Float32Array | readonly number[];
  faces: Uint32Array | Uint16Array | readonly number[];
}

export interface EditSettings {
  pinnedCorners?: Uint8Array | readonly number[];
  selectedFaces?: Uint8Array | readonly number[];
  materialIds?: Uint32Array | Uint16Array | readonly number[];
}

export interface PackSettings extends EditSettings {
  lockRotation?: boolean;
  marginPx?: number;
  resolution?: number;
}

export interface UnwrapSettings extends PackSettings {
  preset?: "balanced" | "fewer-islands" | "low-stretch" | "compact";
  symmetry?: "off" | "x" | "y" | "z";
  front?: "auto" | "x" | "-x" | "y" | "-y" | "z" | "-z";
  forcedSeams?: Uint32Array | readonly number[] | null;
  faceGroups?: Uint32Array | readonly number[] | null;
  sdLimit?: number;
  raysPerEdge?: number;
  fast?: boolean;
}

export interface MeshWithUvs extends Mesh {
  cornerUvs: Float32Array | readonly number[];
}

export interface UvResult {
  uvs: Float32Array;
  faceUvs: Uint32Array;
  stats: {
    chart_count: number;
    pack_scale: number;
    runtime_ms: number;
    edge_count: number;
    split_count: number;
    prep_ms: number;
    visibility_ms: number;
    segment_ms: number;
    parameterize_ms: number;
    pack_ms: number;
  };
}

export interface Foil {
  unwrapAndPack(input: Mesh & UnwrapSettings & { cornerUvs?: MeshWithUvs["cornerUvs"] }): UvResult;
  packUvs(input: MeshWithUvs & PackSettings): UvResult;
  optimizeUvs(input: MeshWithUvs & EditSettings): UvResult;
}

type WasmSource = Uint8Array | ArrayBuffer | WebAssembly.Module;

export function loadFoil(): Promise<Foil>;
export function loadFoilWasm(source: WasmSource): Promise<Foil>;
export function loadFoilWasmSync(source: WasmSource): Foil;
