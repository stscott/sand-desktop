//! Hyprland IPC: synchronous requests on .socket.sock and an event reader on .socket2.sock.

use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use crate::bus::{Bus, Msg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonState {
    pub rects: Vec<Rect>,
    pub fullscreen: bool,
}

fn sock_dir() -> Option<PathBuf> {
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    Some(PathBuf::from(rt).join("hypr").join(sig))
}

pub fn request(cmd: &str) -> std::io::Result<String> {
    let dir = sock_dir().ok_or_else(|| std::io::Error::other("no Hyprland instance"))?;
    let mut s = UnixStream::connect(dir.join(".socket.sock"))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.write_all(cmd.as_bytes())?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out)
}

/// Visible window rects (monitor-relative, logical px) and fullscreen state per monitor name.
pub fn query() -> std::io::Result<HashMap<String, MonState>> {
    let mons: Value = serde_json::from_str(&request("j/monitors")?).map_err(std::io::Error::other)?;
    let clients: Value =
        serde_json::from_str(&request("j/clients")?).map_err(std::io::Error::other)?;
    let empty = Vec::new();
    let clients = clients.as_array().unwrap_or(&empty);
    let mut out = HashMap::new();
    for m in mons.as_array().unwrap_or(&empty) {
        let name = m["name"].as_str().unwrap_or_default().to_string();
        let mid = m["id"].as_i64().unwrap_or(-1);
        let mx = m["x"].as_i64().unwrap_or(0) as i32;
        let my = m["y"].as_i64().unwrap_or(0) as i32;
        let ws = m["activeWorkspace"]["id"].as_i64().unwrap_or(i64::MIN);
        let special = m["specialWorkspace"]["name"].as_str().unwrap_or_default();
        let mut st = MonState::default();
        for c in clients {
            if c["monitor"].as_i64() != Some(mid)
                || c["mapped"].as_bool() == Some(false)
                || c["hidden"].as_bool() == Some(true)
            {
                continue;
            }
            let on_active = c["workspace"]["id"].as_i64() == Some(ws);
            let on_special =
                !special.is_empty() && c["workspace"]["name"].as_str() == Some(special);
            if !on_active && !on_special {
                continue;
            }
            if on_active && c["fullscreen"].as_i64().unwrap_or(0) >= 1 {
                st.fullscreen = true;
            }
            let at = &c["at"];
            let sz = &c["size"];
            let r = Rect {
                x: at[0].as_i64().unwrap_or(0) as i32 - mx,
                y: at[1].as_i64().unwrap_or(0) as i32 - my,
                w: sz[0].as_i64().unwrap_or(0) as i32,
                h: sz[1].as_i64().unwrap_or(0) as i32,
            };
            if r.w > 0 && r.h > 0 {
                st.rects.push(r);
            }
        }
        out.insert(name, st);
    }
    Ok(out)
}

const EVENTS: &[&str] = &[
    "openwindow",
    "closewindow",
    "movewindow",
    "movewindowv2",
    "changefloatingmode",
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
    "fullscreen",
    "activewindowv2",
    "activespecial",
    "activespecialv2",
    "monitoradded",
    "monitoraddedv2",
    "monitorremoved",
    "monitorremovedv2",
    "minimized",
    "pin",
];

pub fn spawn_events(bus: Bus) {
    std::thread::spawn(move || {
        loop {
            if let Some(dir) = sock_dir() {
                if let Ok(s) = UnixStream::connect(dir.join(".socket2.sock")) {
                    for line in BufReader::new(s).lines() {
                        let Ok(line) = line else { break };
                        let ev = line.split(">>").next().unwrap_or_default();
                        if EVENTS.contains(&ev) {
                            bus.send(Msg::Hypr);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}
