//! "Quiet" detection: no spontaneous activity (pug visits, the automatic elephant, ants
//! waking) while a video game or a GPU-heavy process runs. Checks run on a worker thread, only
//! when asked (before a spawn or a wake, and about every 30 s while ants are scheduled), so the
//! main loop never blocks and an idle desktop stays idle.
//!
//! Rules: a game process (Proton/Wine `*.exe` that isn't a known launcher or Wine service, a
//! native Steam game, gamescope, or a configured pattern); a GPU above `gpu_busy_pct` for two
//! samples 1 s apart (only measured while we are idle ourselves); or another process using more
//! than `gpu_busy_mem_mb` of VRAM for compute (local LLMs, image generation).

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::bus::{Bus, Msg};

/// Windows processes that are launchers, helpers or Wine services, never games.
const NOT_GAMES: &[&str] = &[
    "battle.net",
    "blizzard",
    "agent.exe",
    "epicgameslauncher",
    "epicwebhelper",
    "steamwebhelper",
    "steam.exe",
    "steamservice",
    "services.exe",
    "winedevice.exe",
    "plugplay.exe",
    "svchost.exe",
    "explorer.exe",
    "rpcss",
    "wineserver",
    "start.exe",
    "conhost.exe",
    "rundll32",
    "winemenubuilder",
    "wineboot",
    "tabtip",
    "crashpad",
    "crashhandler",
    "crashreport",
    "qtwebengineprocess",
    "ubisoftconnect",
    "upc.exe",
    "eadesktop",
    "galaxyclient",
    "iexplore",
    "mscorsvw",
    "cmd.exe",
    "msiexec",
    "regsvr32",
    "dxsetup",
    "vc_redist",
    "uninstall",
    "setup.exe",
    "installer",
];

/// Native helper processes that carry a SteamAppId but are not the game.
const NOT_NATIVE_GAMES: &[&str] = &[
    "steam", "steamwebhelper", "reaper", "pressure-vessel", "pv-bwrap", "srt-bwrap", "bwrap", "sh", "bash", "python", "python3",
    "wine", "wine64", "wineserver", "wine-preloader", "wine64-preloader", "umu-run", "umu", "proton", "steam-runtime", "fossilize_repla",
    "gamemoded", "mangohud", "zenity", "steam-runtime-l",
];

#[derive(Clone, Debug, Default)]
pub struct QuietState {
    /// Why we must keep quiet, or None.
    pub reason: Option<String>,
    pub checked: Option<Instant>,
}

#[derive(Clone)]
pub struct QuietChecker {
    state: Arc<Mutex<QuietState>>,
    tx: Sender<bool>,
}

pub struct Rules {
    pub patterns: Vec<String>,
    pub busy_pct: u32,
    pub busy_mem_mb: u64,
}

impl QuietChecker {
    pub fn spawn(rules: Rules, bus: Bus) -> QuietChecker {
        let state = Arc::new(Mutex::new(QuietState::default()));
        let (tx, rx) = channel::<bool>();
        let st = state.clone();
        std::thread::Builder::new()
            .name("quiet".into())
            .spawn(move || {
                let nvml = match nvml_wrapper::Nvml::init() {
                    Ok(n) => Some(n),
                    Err(e) => {
                        eprintln!("sand-desktop: NVML unavailable ({e}); game detection by process only");
                        None
                    }
                };
                let me = std::process::id();
                while let Ok(mut self_active) = rx.recv() {
                    // Coalesce queued requests.
                    while let Ok(a) = rx.try_recv() {
                        self_active |= a;
                    }
                    let prev = st.lock().unwrap().reason.clone();
                    let reason = game_process(&rules.patterns)
                        .map(|g| format!("game {g}"))
                        .or_else(|| nvml.as_ref().and_then(|n| gpu_busy(n, &rules, me, self_active, prev.as_deref())));
                    {
                        let mut s = st.lock().unwrap();
                        if s.reason != reason {
                            eprintln!("sand-desktop: quiet: {}", reason.as_deref().unwrap_or("no"));
                        }
                        s.reason = reason;
                        s.checked = Some(Instant::now());
                    }
                    bus.send(Msg::Quiet);
                }
            })
            .expect("quiet thread");
        QuietChecker { state, tx }
    }

    /// Ask for a fresh check. `self_active`: we are animating, so GPU utilisation includes our
    /// own load and is not sampled (the previous verdict on it stands).
    pub fn request(&self, self_active: bool) {
        let _ = self.tx.send(self_active);
    }

    pub fn state(&self) -> QuietState {
        self.state.lock().unwrap().clone()
    }

    /// The last verdict if it is younger than `max_age`.
    pub fn fresh(&self, max_age: Duration) -> Option<QuietState> {
        let s = self.state();
        s.checked.filter(|t| t.elapsed() < max_age).map(|_| s)
    }
}

fn read(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// A running game, by name.
fn game_process(patterns: &[String]) -> Option<String> {
    let me = std::process::id();
    let dir = std::fs::read_dir("/proc").ok()?;
    for e in dir.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == me {
            continue;
        }
        let Some(comm) = read(&format!("/proc/{pid}/comm")) else { continue };
        let comm = String::from_utf8_lossy(&comm).trim().to_string();
        let cmdline = read(&format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let argv0 = cmdline.split(|&b| b == 0).next().map(|a| String::from_utf8_lossy(a).to_string()).unwrap_or_default();
        // Windows paths: take the part after the last / or \.
        let base = argv0.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let lc = comm.to_lowercase();
        let lb = base.to_lowercase();
        if patterns.iter().any(|p| !p.is_empty() && (comm.contains(p.as_str()) || base.contains(p.as_str()))) {
            return Some(if base.is_empty() { comm } else { base });
        }
        if lc.starts_with("gamescope") {
            return Some(comm);
        }
        let exe = if lb.ends_with(".exe") { Some(&base) } else if lc.ends_with(".exe") { Some(&comm) } else { None };
        if let Some(exe) = exe {
            let l = exe.to_lowercase();
            if !NOT_GAMES.iter().any(|n| l.contains(n)) {
                return Some(exe.clone());
            }
            continue;
        }
        // A native Steam game: SteamAppId set to a real id in its environment.
        if NOT_NATIVE_GAMES.iter().any(|n| lc == *n || lc.starts_with(n)) || lc.contains(".exe") {
            continue;
        }
        if cmdline.windows(10).any(|w| w == b"steam_app_") && !lc.starts_with("steam") {
            return Some(comm);
        }
        if let Some(env) = read(&format!("/proc/{pid}/environ")) {
            for kv in env.split(|&b| b == 0) {
                let id = kv.strip_prefix(b"SteamAppId=").or_else(|| kv.strip_prefix(b"STEAM_COMPAT_APP_ID="));
                if let Some(id) = id {
                    let id = String::from_utf8_lossy(id);
                    if id.parse::<u64>().is_ok_and(|n| n > 0) {
                        return Some(comm);
                    }
                }
            }
        }
    }
    None
}

/// A busy GPU: high utilisation (two samples 1 s apart) or a big compute process.
fn gpu_busy(nvml: &nvml_wrapper::Nvml, rules: &Rules, me: u32, self_active: bool, prev: Option<&str>) -> Option<String> {
    let n = nvml.device_count().ok()?;
    for i in 0..n {
        let Ok(d) = nvml.device_by_index(i) else { continue };
        if let Ok(procs) = d.running_compute_processes() {
            for p in procs {
                if p.pid == me {
                    continue;
                }
                let bytes = match p.used_gpu_memory {
                    nvml_wrapper::enums::device::UsedGpuMemory::Used(b) => b,
                    _ => 0,
                };
                if bytes / (1024 * 1024) > rules.busy_mem_mb {
                    return Some(format!("compute pid {} {:.1}GB", p.pid, bytes as f64 / 1e9));
                }
            }
        }
    }
    if self_active {
        // Our own frames would count; keep the last utilisation verdict.
        return prev.filter(|r| r.starts_with("gpu ")).map(str::to_string);
    }
    let sample = || -> Vec<u32> { (0..n).map(|i| nvml.device_by_index(i).and_then(|d| d.utilization_rates()).map_or(0, |u| u.gpu)).collect() };
    let a = sample();
    if !a.iter().any(|&u| u > rules.busy_pct) {
        return None;
    }
    std::thread::sleep(Duration::from_secs(1));
    let b = sample();
    (0..n as usize).find(|&i| a[i] > rules.busy_pct && b[i] > rules.busy_pct).map(|i| format!("gpu {i} at {}%", b[i]))
}
