use std::process::Command;

#[test]
fn sandbox_sql_commands_never_report_production_success() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let file = dir.join("output.sql");
    for name in ["db:export", "db:backup", "db:import"] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nuvractl"));
        cmd.env("NUVRA_MODE", "sandbox")
            .env("NUVRA_DATA_DIR", &dir)
            .args([name, "--databaseName", "example"]);
        if name != "db:backup" {
            cmd.arg("--file").arg(&file);
        }
        let output = cmd.output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Linux production backend"));
        assert!(!file.exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}
