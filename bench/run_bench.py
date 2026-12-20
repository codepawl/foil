from __future__ import annotations

import argparse
import json
import subprocess
import time
from pathlib import Path

import numpy as np
import xatlas

from metrics import evaluate_uv, parse_uv_obj

ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = ROOT / "data" / "meshes" / "manifest.json"
OUT_DIR = ROOT / "out"
RESULTS_DIR = ROOT / "results"


def write_uv_obj(
    path: Path,
    verts: np.ndarray,
    faces_v: np.ndarray,
    uvs: np.ndarray,
    faces_vt: np.ndarray,
) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = []
    for v in verts:
        lines.append(f"v {v[0]:.6f} {v[1]:.6f} {v[2]:.6f}\n")
    for vt in uvs:
        lines.append(f"vt {vt[0]:.6f} {vt[1]:.6f}\n")
    for fv, ft in zip(faces_v, faces_vt):
        lines.append(
            f"f {fv[0] + 1}/{ft[0] + 1} {fv[1] + 1}/{ft[1] + 1} {fv[2] + 1}/{ft[2] + 1}\n"
        )
    path.write_text("".join(lines), encoding="utf-8")


def run_xatlas(input_obj: Path, output_obj: Path) -> float:
    verts, faces_v, _, _ = parse_uv_obj(input_obj)
    t0 = time.perf_counter()
    atlas = xatlas.Atlas()
    atlas.add_mesh(verts.astype(np.float32), faces_v.astype(np.uint32))
    chart_opts = xatlas.ChartOptions()
    pack_opts = xatlas.PackOptions()
    pack_opts.resolution = 1024
    pack_opts.padding = 4
    atlas.generate(chart_options=chart_opts, pack_options=pack_opts)
    vmapping, indices, uvs = atlas[0]
    elapsed_ms = (time.perf_counter() - t0) * 1000.0

    # xatlas splits vertices: remap vertex indices back to original input vertex IDs
    # while using xatlas vertices as UV indices so seam evaluation matches input topology!
    orig_faces_v = vmapping[indices]
    write_uv_obj(output_obj, verts, orig_faces_v, uvs, indices)
    return elapsed_ms


def run_foil(input_obj: Path, output_obj: Path, binary: Path, preset: str | None = None) -> float:
    stats_json = output_obj.with_suffix(".stats.json")
    t0 = time.perf_counter()
    proc = subprocess.run(
        [
            str(binary),
            "--input",
            str(input_obj),
            "--output",
            str(output_obj),
            "--stats",
            str(stats_json),
            "--margin-px",
            "4",
            "--res",
            "1024",
            "--sd-limit",
            "4.2",
            *(["--preset", preset] if preset else []),
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    if stats_json.exists():
        info = json.loads(stats_json.read_text(encoding="utf-8"))
        return float(info.get("runtime_ms", elapsed_ms))
    _ = proc
    return elapsed_ms


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--method", choices=["xatlas", "foil"], required=True)
    parser.add_argument("--tag", default=None)
    parser.add_argument("--preset", choices=["balanced", "fewer-islands", "low-stretch", "compact"])
    parser.add_argument(
        "--binary",
        default=str(ROOT / "target" / "release" / "foil"),
    )
    args = parser.parse_args()
    if args.preset and args.method != "foil":
        parser.error("--preset requires --method foil")

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    default_tag = "xatlas_baseline" if args.method == "xatlas" else "foil_v06"
    if args.preset:
        default_tag = f"foil_{args.preset}"
    tag = args.tag or default_tag
    out_mesh_dir = OUT_DIR / args.method
    out_mesh_dir.mkdir(parents=True, exist_ok=True)
    RESULTS_DIR.mkdir(parents=True, exist_ok=True)

    rows = []
    for name, info in manifest.items():
        in_obj = ROOT / info["path"]
        out_obj = out_mesh_dir / f"{name}.obj"
        if args.method == "xatlas":
            rt_ms = run_xatlas(in_obj, out_obj)
        else:
            rt_ms = run_foil(in_obj, out_obj, Path(args.binary), args.preset)
        metrics = evaluate_uv(name, in_obj, out_obj, rt_ms)
        metrics["category"] = info["category"]
        rows.append(metrics)
        print(
            f"{name:<20} charts={metrics['chart_count']:>4} "
            f"seamL={metrics['seam_length_norm']:>5.2f} "
            f"vis={metrics['vis_weighted_seam']:>5.3f} "
            f"crease={metrics['crease_aligned_pct']:>5.1f}% "
            f"SD={metrics['sym_dirichlet_mean']:>5.3f} "
            f"areaErr={metrics['area_distortion_pct']:.2f}% "
            f"pack={metrics['pack_efficiency']*100:>5.1f}% "
            f"ovlp={metrics['overlap_pct']:>4.2f}% "
            f"flip={metrics['flipped_tris']:>3} "
            f"t={metrics['runtime_ms']:>6.1f}ms"
        )

    out_json = RESULTS_DIR / f"{tag}.json"
    summary = {
        "method": args.method,
        "tag": tag,
        "meshes": rows,
        "mean": {
            "chart_count": float(np.mean([r["chart_count"] for r in rows])),
            "seam_length_norm": float(np.mean([r["seam_length_norm"] for r in rows])),
            "vis_weighted_seam": float(np.mean([r["vis_weighted_seam"] for r in rows])),
            "crease_aligned_pct": float(np.mean([r["crease_aligned_pct"] for r in rows])),
            "sym_dirichlet_mean": float(np.mean([r["sym_dirichlet_mean"] for r in rows])),
            "sym_dirichlet_p95": float(np.mean([r["sym_dirichlet_p95"] for r in rows])),
            "texel_density_cv": float(np.mean([r["texel_density_cv"] for r in rows])),
            "pack_efficiency": float(np.mean([r["pack_efficiency"] for r in rows])),
            "area_distortion_pct": float(np.mean([r["area_distortion_pct"] for r in rows])),
            "overlap_pct": float(np.mean([r["overlap_pct"] for r in rows])),
            "flipped_tris": float(np.sum([r["flipped_tris"] for r in rows])),
            "runtime_ms": float(np.mean([r["runtime_ms"] for r in rows])),
        },
    }
    if args.preset:
        summary["preset"] = args.preset
    out_json.write_text(json.dumps(summary, indent=2), encoding="utf-8")
    mean_metrics = summary["mean"]
    print("\nMean across 12 meshes:")
    print(
        f"charts={mean_metrics['chart_count']:.2f} | seamL={mean_metrics['seam_length_norm']:.3f} | "
        f"visSeam={mean_metrics['vis_weighted_seam']:.3f} | crease={mean_metrics['crease_aligned_pct']:.1f}% | "
        f"SD={mean_metrics['sym_dirichlet_mean']:.3f} (p95={mean_metrics['sym_dirichlet_p95']:.3f}) | "
        f"areaErr={mean_metrics['area_distortion_pct']:.2f}% | "
        f"pack={mean_metrics['pack_efficiency']*100:.1f}% | ovlp={mean_metrics['overlap_pct']:.2f}% | "
        f"totalFlips={int(mean_metrics['flipped_tris'])} | time={mean_metrics['runtime_ms']:.1f}ms"
    )


if __name__ == "__main__":
    main()
