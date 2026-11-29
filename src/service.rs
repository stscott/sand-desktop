//! `sand-desktop on|off|toggle`: start or stop the systemd user service and keep
//! it that way across logins (enable --now / disable --now).

use std::process::{Command, Stdio};

const UNIT: &str = "sand-desktop.service";

fn active() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", UNIT])
        .status()
        .is_ok_and(|s| s.success())
}

pub fn main(cmd: &str) -> i32 {
    let on = match cmd {
        "on" => true,
        "off" => false,
        _ => !active(),
    };
    let verb = if on { "enable" } else { "disable" };
    let ok = Command::new("systemctl")
        .args(["--user", verb, "--now", "--quiet", UNIT])
        .status()
        .is_ok_and(|s| s.success());
    // Let the Omarchy bar widget, if installed, show the new state; harmless elsewhere.
    let _ = Command::new("omarchy-shell")
        .args(["stscott.sand-desktop", "refresh"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !ok {
        eprintln!("sand-desktop: systemctl --user {verb} {UNIT} failed (is the service installed? run ./install.sh)");
        return 1;
    }
    println!("sand-desktop {}", if on { "on" } else { "off" });
    0
}
