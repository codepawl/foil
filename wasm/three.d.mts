import type { BufferGeometry } from "three";
import type { EditSettings, PackSettings, UnwrapSettings } from "./index.mjs";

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

export function unwrap(geometry: BufferGeometry, options?: ExistingUvs & UnwrapSettings): Promise<BufferGeometry>;
export function pack(geometry: BufferGeometry, options?: ExistingUvs & PackSettings): Promise<BufferGeometry>;
export function optimize(geometry: BufferGeometry, options?: ExistingUvs): Promise<BufferGeometry>;
