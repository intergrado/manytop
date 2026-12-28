//! Test-only executable named ssh in a private PATH. Check the real SSH
//! client's option parsing without connecting, then serve a local process.
use std::env;
use std::process::{Command, Stdio};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let boundary = args
        .iter()
        .position(|v| v == "--")
        .expect("missing SSH option boundary");
    assert_eq!(
        &args[boundary + 1..],
        ["manytop-fixture.invalid", "manytop --collector --hardware"]
    );
    for required in [
        "StrictHostKeyChecking=yes",
        "BatchMode=yes",
        "ClearAllForwardings=yes",
    ] {
        assert!(args[..boundary].iter().any(|a| a == required));
    }

    if let Some(real) = env::var_os("RF_SSH_CLIENT") {
        // -G prints configuration and exits. -F none suppresses all personal
        // configuration, including Match exec and ProxyCommand.
        let result = Command::new(real)
            .args(["-G", "-F", "none"])
            .args(&args[..=boundary + 1])
            .stdout(Stdio::null())
            .status()
            .expect("client configuration");
        assert!(
            result.success(),
            "OpenSSH rejected ManyTop client options"
        );
    }
    std::fs::write(env::var_os("RF_SSH_MARKER").unwrap(), b"ready").unwrap();
    let mut serve = if let Some(runner) = env::var_os("RF_SSH_RUNNER") {
        let mut emulated = Command::new(runner);
        emulated
            .arg(env::var_os("RF_TEST_EXE").unwrap())
            .args(["--collector", "--hardware"]);
        emulated
    } else if cfg!(windows) {
        let mut shell = Command::new(env::var_os("COMSPEC").unwrap());
        shell.args(["/d", "/c", "manytop", "--collector", "--hardware"]);
        shell
    } else {
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", "manytop --collector --hardware"]);
        shell
    };
    let status = serve.status().expect("launch collector");
    assert!(status.success());
}
