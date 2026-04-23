use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;

fn data_dir() -> std::path::PathBuf {
    dirs::home_dir().unwrap().join(".ferment").join("batches")
}

fn cleanup(name: &str) {
    let _ = fs::remove_file(data_dir().join(format!("{}.json", name)));
}

#[test]
fn test_help() {
    let mut cmd = Command::cargo_bin("ferment").unwrap();
    cmd.arg("--help");
    cmd.assert().success().stdout(predicate::str::contains("Fermentation tracker"));
}

#[test]
fn test_summary_not_found() {
    let mut cmd = Command::cargo_bin("ferment").unwrap();
    cmd.args(["--summary", "nonexistent-batch-12345"]);
    cmd.assert().failure();
}

#[test]
fn test_create_batch_and_summary() {
    let dir = data_dir();
    fs::create_dir_all(&dir).unwrap();
    let name = "test-kimchi-001";
    cleanup(name);
    let batch = ferment::Batch {
        name: name.to_string(),
        batch_type: "kimchi".to_string(),
        start_date: chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
        logs: vec![ferment::LogEntry {
            date: chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap(),
            temperature: 22.0,
            ph: Some(4.5),
            taste_notes: "sour, crunchy".to_string(),
            appearance: "bright".to_string(),
            oxygen_exposed: false,
        }],
    };
    let path = dir.join(format!("{}.json", name));
    fs::write(&path, serde_json::to_string_pretty(&batch).unwrap()).unwrap();

    let mut cmd = Command::cargo_bin("ferment").unwrap();
    cmd.args(["--summary", name]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains(name))
        .stdout(predicate::str::contains("Peak prediction:"));

    cleanup(name);
}

#[test]
fn test_add_log_and_summary() {
    let dir = data_dir();
    fs::create_dir_all(&dir).unwrap();
    let name = "test-kefir-002";
    cleanup(name);
    let batch = ferment::Batch {
        name: name.to_string(),
        batch_type: "kefir".to_string(),
        start_date: chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
        logs: vec![],
    };
    let path = dir.join(format!("{}.json", name));
    fs::write(&path, serde_json::to_string_pretty(&batch).unwrap()).unwrap();

    let mut cmd = Command::cargo_bin("ferment").unwrap();
    cmd.args([
        "--add-log",
        name,
        "--temperature",
        "25",
        "--ph",
        "4.2",
        "--notes",
        "tangy, thick",
        "--appearance",
        "creamy",
        "--oxygen",
    ]);
    cmd.assert().success().stdout(predicate::str::contains("Log added"));

    let mut cmd2 = Command::cargo_bin("ferment").unwrap();
    cmd2.args(["--summary", name]);
    cmd2.assert()
        .success()
        .stdout(predicate::str::contains("tangy"));

    cleanup(name);
}
