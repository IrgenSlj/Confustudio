//! `cargo xtask art <package> [face]`: the pictures of the pedals' and the
//! instruments' faces, or of one, from the designer's package into
//! `assets/prints/`.
//! The package's masters are large and stay outside the repository; what is
//! tracked is what ships. A piece is a print, its wear and what is printed
//! on it, made one: the app shows one opaque picture and paints the live
//! parts over it. A browser (`CONFU_BROWSER`) draws; `cwebp` encodes.

use crate::{Result, root};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

mod parts;
mod scene;

use scene::Scene;

/// Pixels a unit.
const SCALE: f64 = 2.0;
/// How many browsers draw at once.
const LANES: usize = 6;

pub fn build(package: &str, only: Option<&str>) -> Result {
    let package = std::fs::canonicalize(package).map_err(|e| format!("{package}: {e}"))?;
    let browser = std::env::var("CONFU_BROWSER")
        .map_err(|_| "set CONFU_BROWSER to a browser that can take headless screenshots")?;
    let mut scenes = scene::all(&package)?;
    scenes.push(parts::sheet());
    if let Some(face) = only {
        scenes.retain(|scene| scene.name.split('-').next() == Some(face));
        if scenes.is_empty() {
            return Err(format!("no face {face}"));
        }
    }
    let to = root().join("assets/prints");
    let work = root().join("target/art");
    let _ = std::fs::remove_dir_all(&work);
    if only.is_none() {
        let _ = std::fs::remove_dir_all(&to);
    }
    for dir in [&work, &to] {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::thread::scope(|s| {
        let lanes: Vec<_> = (0..LANES)
            .map(|lane| {
                let (scenes, browser, work, to) = (&scenes, &browser, &work, &to);
                s.spawn(move || {
                    (scenes.iter().skip(lane).step_by(LANES))
                        // A browser among many now and then draws nothing.
                        .try_for_each(|scene| {
                            draw(scene, browser, work, to)
                                .or_else(|_| draw(scene, browser, work, to))
                        })
                })
            })
            .collect();
        (lanes.into_iter()).try_for_each(|lane| lane.join().expect("an art lane panicked"))
    })?;
    std::fs::remove_dir_all(&work).map_err(|e| e.to_string())?;
    report(&scenes, &to);
    Ok(())
}

/// Draws one scene and encodes it.
fn draw(scene: &Scene, browser: &str, work: &Path, to: &Path) -> Result {
    let name = &scene.name;
    let [wide, tall] = scene.size.map(|side| (side * SCALE).round());
    let [w, h] = [wide / SCALE, tall / SCALE];
    let page = work.join(format!("{name}.html"));
    let html = format!(
        "<!doctype html><body style=\"margin:0;background:transparent\">\
         <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" \
         viewBox=\"0 0 {} {}\" preserveAspectRatio=\"none\" style=\"display:block\">{}</svg>",
        scene.size[0], scene.size[1], scene.svg
    );
    std::fs::write(&page, html).map_err(|e| format!("{}: {e}", page.display()))?;
    let png = work.join(format!("{name}.png"));
    let drawn = Command::new(browser)
        .args(["--headless", "--disable-gpu", "--hide-scrollbars"])
        .args(["--no-first-run", "--default-background-color=00000000"])
        .arg(format!("--force-device-scale-factor={SCALE}"))
        // Below about 400 px a window stalls the browser for 20 s.
        .arg(format!(
            "--window-size={},{}",
            w.ceil().max(400.0),
            h.ceil().max(400.0)
        ))
        // A profile each: a browser still closing holds its profile's lock,
        // and the next one waits on it.
        .arg(format!("--user-data-dir={}", work.join(name).display()))
        .arg(format!("--screenshot={}", png.display()))
        .arg(format!("file://{}", page.display()))
        // Not `output()`: a helper the browser leaves behind can hold its
        // pipes open after it exits.
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("{browser}: {e}"))?;
    if !drawn.success() || !png.is_file() {
        return Err(format!("{name}: no picture"));
    }
    let encoded = Command::new("cwebp")
        .args(["-quiet", "-m", "6", "-sharp_yuv"])
        .args(["-alpha_q", &scene.clear.to_string()])
        .args(["-crop", "0", "0", &wide.to_string(), &tall.to_string()])
        .args(["-q", &scene.quality.to_string()])
        .arg(&png)
        .arg("-o")
        .arg(to.join(format!("{name}.webp")))
        .status()
        .map_err(|e| format!("cwebp: {e} (install libwebp)"))?;
    if !encoded.success() {
        return Err(format!("{name}: cwebp failed"));
    }
    // The browser's profile is far larger than the picture.
    let _ = std::fs::remove_dir_all(work.join(name));
    Ok(())
}

/// What each kind of piece weighs, by the last part of its name.
fn report(scenes: &[Scene], at: &Path) {
    let mut kinds: BTreeMap<&str, (u32, u64, u64)> = BTreeMap::new();
    for scene in scenes {
        let file = at.join(format!("{}.webp", scene.name));
        let bytes = std::fs::metadata(file).map_or(0, |m| m.len());
        let kind = scene
            .name
            .split_once('-')
            .map_or("shared", |(_, kind)| kind);
        let sum = kinds.entry(kind).or_default();
        *sum = (sum.0 + 1, sum.1 + bytes, sum.2.max(bytes));
    }
    let all: u64 = kinds.values().map(|k| k.1).sum();
    for (kind, (pieces, bytes, most)) in kinds {
        println!("art: {kind:<12} {pieces:>3} pieces {bytes:>9} bytes, at most {most}");
    }
    println!("art: {all} bytes in {}", at.display());
}
