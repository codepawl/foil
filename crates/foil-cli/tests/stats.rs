use std::{fs, process::Command};

#[test]
fn stats_write_failure_is_not_success() {
    let dir = std::env::temp_dir().join(format!(
        "foil-stats-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("mesh.obj"), "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();

    let run = |stats: &str| {
        Command::new(env!("CARGO_BIN_EXE_foil"))
            .current_dir(&dir)
            .args([
                "--input", "mesh.obj", "--output", "out.obj", "--stats", stats,
            ])
            .output()
            .unwrap()
    };

    let valid = run("stats.json");
    let stats_exists = dir.join("stats.json").is_file();
    let invalid = run(".");
    fs::remove_dir_all(dir).unwrap();

    assert!(valid.status.success());
    assert!(stats_exists);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Failed to write"));
}
