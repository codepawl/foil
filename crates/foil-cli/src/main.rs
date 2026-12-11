use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use foil_core::mesh::{format_uv_obj, parse_obj_str};
use foil_core::{unwrap_and_pack, UnwrapConfig};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut input_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut stats_path: Option<PathBuf> = None;
    let mut config = UnwrapConfig::default();

    let mut index = 1usize;
    while index < args.len() {
        match args[index].as_str() {
            "--input" => {
                index += 1;
                input_path = args.get(index).map(PathBuf::from);
            }
            "--output" => {
                index += 1;
                output_path = args.get(index).map(PathBuf::from);
            }
            "--stats" => {
                index += 1;
                stats_path = args.get(index).map(PathBuf::from);
            }
            "--margin-px" => {
                index += 1;
                if let Some(val) = args.get(index) {
                    config.margin_px = val.parse().unwrap_or(config.margin_px);
                }
            }
            "--res" => {
                index += 1;
                if let Some(val) = args.get(index) {
                    config.resolution = val.parse().unwrap_or(config.resolution);
                }
            }
            "--sd-limit" => {
                index += 1;
                if let Some(val) = args.get(index) {
                    config.sd_limit = val.parse().unwrap_or(config.sd_limit);
                }
            }
            "--no-weld" => {
                config.weld_positions = false;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                std::process::exit(2);
            }
        }
        index += 1;
    }

    let in_path = input_path.unwrap_or_else(|| {
        eprintln!("Missing --input <obj>");
        std::process::exit(2);
    });
    let out_path = output_path.unwrap_or_else(|| {
        eprintln!("Missing --output <obj>");
        std::process::exit(2);
    });

    let obj_text = fs::read_to_string(&in_path).unwrap_or_else(|err| {
        eprintln!("Failed to read {}: {err}", in_path.display());
        std::process::exit(1);
    });
    let mesh_input = parse_obj_str(&obj_text).unwrap_or_else(|err| {
        eprintln!("Failed to parse {}: {err}", in_path.display());
        std::process::exit(1);
    });

    let start = Instant::now();
    let (uv_output, mut stats) = unwrap_and_pack(&mesh_input, &config).unwrap_or_else(|err| {
        eprintln!("Unwrap failed on {}: {err}", in_path.display());
        std::process::exit(1);
    });
    stats.runtime_ms = start.elapsed().as_secs_f64() * 1000.0;

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out_path, format_uv_obj(&uv_output)).unwrap_or_else(|err| {
        eprintln!("Failed to write {}: {err}", out_path.display());
        std::process::exit(1);
    });

    if let Some(s_path) = stats_path {
        if let Some(parent) = s_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json_text = serde_json::to_string_pretty(&stats).unwrap();
        let _ = fs::write(&s_path, json_text);
    }
}
