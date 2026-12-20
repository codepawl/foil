import type { BufferGeometry } from "three";
import type {
  AtlasSettings, CleanupSettings, Diagnostics, DiagnosticSettings, EditSettings,
  PaintedSettings, StraightenSettings, UnwrapSettings,
} from "./index.mjs";

export type UvChannel = "uv" | "uv1" | "uv2" | "uv3";
export interface OutputOptions extends EditSettings {
  splitByMaterial?: boolean;
  channel?: UvChannel;
  overwrite?: boolean;
  worker?: boolean;
}
export interface ExistingUvs extends OutputOptions {
  sourceChannel?: UvChannel;
}

export interface AtlasOptions extends Omit<ExistingUvs, keyof EditSettings>, AtlasSettings {
  edits?: readonly EditSettings[];
}

export function unwrap(geometry: BufferGeometry, options?: ExistingUvs & (UnwrapSettings | PaintedSettings)): Promise<BufferGeometry>;
export function pack(geometry: BufferGeometry, options?: ExistingUvs & AtlasSettings): Promise<BufferGeometry>;
export function optimize(geometry: BufferGeometry, options?: ExistingUvs): Promise<BufferGeometry>;
export function packMany(geometries: readonly BufferGeometry[], options?: AtlasOptions): Promise<BufferGeometry[]>;
export function diagnose(geometry: BufferGeometry, options?: DiagnosticSettings & Pick<ExistingUvs, "sourceChannel" | "worker">): Promise<Diagnostics>;
export function cleanup(geometry: BufferGeometry, options?: ExistingUvs & CleanupSettings): Promise<BufferGeometry>;
export function straighten(geometry: BufferGeometry, options: ExistingUvs & StraightenSettings): Promise<BufferGeometry>;
