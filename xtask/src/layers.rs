//! Crate layers (docs/PLATFORM.md#crate-layers): a crate depends only on its
//! own layer or lower ones. Every workspace crate must be listed here.

use crate::json::{self, Fields};
use crate::{Result, output, root};
use std::collections::BTreeMap;

const LAYERS: &[(&str, u8)] = &[
    ("confu-assets", 0),
    ("confu-dsp", 0),
    ("confu-json", 0),
    ("confu-rt", 0),
    ("confu-sdk", 1),
    ("confu-graph", 1),
    ("confu-modules", 2),
    ("confu-media", 2),
    ("confu-engine", 3),
    ("confu-song", 4),
    ("confu-session", 4),
    ("confu-legacy", 4),
    ("confu-control", 5),
    ("confu-surface", 5),
    ("confu-render", 5),
    ("confu-web", 6),
    ("confu-cli", 6),
    ("confu-host-native", 6),
    ("confu-plugin", 6),
    ("confu-widgets", 7),
    ("confu-app", 7),
];

struct Package {
    name: String,
    dependencies: Vec<Dependency>,
}

struct Dependency {
    name: String,
    kind: Option<String>,
}

/// The workspace's packages, from `cargo metadata --no-deps`.
fn packages() -> Result<Vec<Package>> {
    let json = output(
        &root(),
        "cargo",
        &["metadata", "--format-version", "1", "--no-deps", "--locked"],
    )?;
    json::parse(&json)?
        .list("packages")?
        .iter()
        .map(|p| {
            Ok(Package {
                name: p.text("name")?,
                dependencies: p
                    .list("dependencies")?
                    .iter()
                    .map(|d| {
                        Ok(Dependency {
                            name: d.text("name")?,
                            kind: d.maybe_text("kind")?,
                        })
                    })
                    .collect::<Result<_>>()?,
            })
        })
        .collect()
}

/// Fails on an unlisted crate or a dependency that points up.
pub fn check() -> Result {
    let packages = packages()?;
    let layer: BTreeMap<&str, u8> = LAYERS.iter().copied().collect();
    let mut problems = Vec::new();
    for pkg in packages.iter().filter(|p| p.name != "xtask") {
        let Some(&own) = layer.get(pkg.name.as_str()) else {
            problems.push(format!(
                "{} is not in the layer table (xtask/src/layers.rs)",
                pkg.name
            ));
            continue;
        };
        for dep in pkg
            .dependencies
            .iter()
            .filter(|d| d.kind.as_deref() != Some("dev"))
        {
            if let Some(&theirs) = layer.get(dep.name.as_str())
                && theirs > own
            {
                problems.push(format!(
                    "{} (layer {own}) depends on {} (layer {theirs})",
                    pkg.name, dep.name
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("layers:\n  {}", problems.join("\n  ")))
    }
}

/// Workspace crates below the hosts (layers 0–5): they must build for
/// wasm32 as well as natively (portable core).
pub fn portable() -> Result<Vec<String>> {
    let layer: BTreeMap<&str, u8> = LAYERS.iter().copied().collect();
    Ok(packages()?
        .into_iter()
        .filter(|p| layer.get(p.name.as_str()).is_some_and(|&l| l <= 5))
        .map(|p| p.name)
        .collect())
}
