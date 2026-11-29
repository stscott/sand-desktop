//! Saving and restoring the sand (and the ant colony) across restarts, in
//! `~/.local/state/sand-desktop/`. The grid is stored raw (one u32 per cell) with a small
//! header; it is only restored when the output name and grid size match.

use std::io::{Read, Write};
use std::path::PathBuf;

use crate::colony::Colony;
use crate::config::VisitorStyle;

const MAGIC: &[u8; 8] = b"SANDGRD1";

fn dir() -> PathBuf {
    crate::config::home().join(".local/state/sand-desktop")
}

fn grid_path(name: &str, gw: u32, gh: u32) -> PathBuf {
    dir().join(format!("{name}-{gw}x{gh}.grid"))
}

fn colony_path(name: &str, gw: u32, gh: u32) -> PathBuf {
    dir().join(format!("{name}-{gw}x{gh}.colony.json"))
}

/// Write atomically (temp file + rename) so a crash never leaves a torn file.
fn write_atomic(path: &PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir())?;
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(tmp, path)
}

/// The `ctl ants on|off` switch, kept across restarts (None: never set, use the config).
pub fn load_ants_on() -> Option<bool> {
    match std::fs::read_to_string(dir().join("ants")).ok()?.trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

pub fn save_ants_on(on: bool) {
    if let Err(e) = write_atomic(&dir().join("ants"), if on { b"on\n" } else { b"off\n" }) {
        eprintln!("sand-desktop: saving the ants switch: {e}");
    }
}

/// The `ctl visitors <style>` style, kept across restarts (None: never set, use the config).
pub fn load_visitor_style() -> Option<VisitorStyle> {
    VisitorStyle::parse(std::fs::read_to_string(dir().join("visitor-style")).ok()?.trim())
}

pub fn save_visitor_style(style: VisitorStyle) {
    if let Err(e) = write_atomic(&dir().join("visitor-style"), format!("{}\n", style.name()).as_bytes()) {
        eprintln!("sand-desktop: saving the visitor style: {e}");
    }
}

pub fn save(name: &str, gw: u32, gh: u32, cells: &[u32], colony: Option<&Colony>) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(16 + cells.len() * 4);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&gw.to_le_bytes());
    bytes.extend_from_slice(&gh.to_le_bytes());
    bytes.extend_from_slice(bytemuck::cast_slice(cells));
    write_atomic(&grid_path(name, gw, gh), &bytes)?;
    let cp = colony_path(name, gw, gh);
    match colony {
        Some(c) => write_atomic(&cp, &serde_json::to_vec(c).map_err(std::io::Error::other)?)?,
        None => {
            let _ = std::fs::remove_file(cp);
        }
    }
    Ok(())
}

pub fn load(name: &str, gw: u32, gh: u32) -> Option<(Vec<u32>, Option<Colony>)> {
    let mut f = std::fs::File::open(grid_path(name, gw, gh)).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    if bytes.len() != 16 + (gw * gh * 4) as usize || &bytes[..8] != MAGIC {
        return None;
    }
    let w = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let h = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    if w != gw || h != gh {
        return None;
    }
    let cells: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes[16..]);
    let colony = std::fs::read(colony_path(name, gw, gh)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    Some((cells, colony))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut rng = crate::grid::Rng::new(7);
        let colony = Colony::found(50, 60, 40, 200, 100, 10, &mut rng);
        let cells: Vec<u32> = (0..200u32 * 100).map(|i| i.wrapping_mul(2654435761) & 0x8fff_ffff).collect();
        save("test-roundtrip", 200, 100, &cells, Some(&colony)).unwrap();
        let (back, col) = load("test-roundtrip", 200, 100).unwrap();
        assert_eq!(back, cells);
        let col = col.expect("colony restored");
        assert_eq!(col.entrance, colony.entrance);
        assert_eq!(col.ants.len(), colony.ants.len());
        assert!(load("test-roundtrip", 201, 100).is_none());
        let _ = std::fs::remove_file(grid_path("test-roundtrip", 200, 100));
        let _ = std::fs::remove_file(colony_path("test-roundtrip", 200, 100));
    }
}

// --- sand style ---
/// The `ctl sand <style>` style, kept across restarts (None: never set, use the config).
pub fn load_sand_style() -> Option<crate::config::SandStyle> {
    crate::config::SandStyle::parse(std::fs::read_to_string(dir().join("sand-style")).ok()?.trim())
}

pub fn save_sand_style(style: crate::config::SandStyle) {
    if let Err(e) = write_atomic(&dir().join("sand-style"), format!("{}\n", style.name()).as_bytes()) {
        eprintln!("sand-desktop: saving the sand style: {e}");
    }
}
// --- end sand style ---
