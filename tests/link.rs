use std::process::Command;

#[test]
#[ignore = "requires python3"]
fn external_adapters_preview_and_send() {
    for (args, expected) in [
        (vec![], "Nur Vorschau"),
        (vec!["--send", "wheel_rpm"], "60 → 60 (rückgelesen)"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_autoapi-link"))
            .args(args)
            .args([
                "python3",
                "examples/robot.py",
                "sensor",
                "--",
                "python3",
                "examples/robot.py",
                "simulator",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let log = String::from_utf8(out.stdout).unwrap();
        assert!(log.contains("wheel_rpm → motor_rpm (5/5)"));
        assert!(log.contains(expected));
    }
}
