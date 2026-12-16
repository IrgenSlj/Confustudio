//! Crate layers (docs/PLATFORM.md#crate-layers): a crate depends only on its
//! own layer or lower ones. Each crate states its layer in its Cargo.toml,
//! under `[package.metadata.agora]`, which is also what the ecosystem map reads.

use crate::json::{self, Fields};
use crate::{Result, output, root};
use std::collections::BTreeMap;

struct Package {
    name: String,
    layer: Option<u8>,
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
            let name = p.text("name")?;
            let layer = match p.field("metadata")?.get("agora") {
                Some(agora) => Some(
                    u8::try_from(agora.count("layer")?)
                        .map_err(|_| format!("{name}: the layer is out of range"))?,
                ),
                None => None,
            };
            Ok(Package {
                name,
                layer,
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

/// A crate without a layer, or a dependency that points up.
fn problems(packages: &[Package]) -> Vec<String> {
    let layer: BTreeMap<&str, u8> = packages
        .iter()
        .filter_map(|p| Some((p.name.as_str(), p.layer?)))
        .collect();
    let mut problems = Vec::new();
    for pkg in packages {
        let Some(own) = pkg.layer else {
            problems.push(format!(
                "{} has no `layer` under [package.metadata.agora]",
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
    problems
}

/// Fails on a crate without a layer or a dependency that points up.
pub fn check() -> Result {
    let problems = problems(&packages()?);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("layers:\n  {}", problems.join("\n  ")))
    }
}

/// Workspace crates below the hosts (layers 0–5): they must build for
/// wasm32 as well as natively (portable core).
pub fn portable() -> Result<Vec<String>> {
    Ok(packages()?
        .into_iter()
        .filter(|p| p.layer.is_some_and(|l| l <= 5))
        .map(|p| p.name)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, layer: Option<u8>, deps: &[(&str, Option<&str>)]) -> Package {
        Package {
            name: name.into(),
            layer,
            dependencies: deps
                .iter()
                .map(|&(name, kind)| Dependency {
                    name: name.into(),
                    kind: kind.map(Into::into),
                })
                .collect(),
        }
    }

    #[test]
    fn a_crate_needs_a_layer_and_depends_only_down() {
        let packages = [
            package("low", Some(0), &[("high", Some("dev"))]),
            package("high", Some(5), &[("low", None)]),
            package("up", Some(1), &[("high", None)]),
            package("bare", None, &[]),
        ];
        assert_eq!(
            problems(&packages),
            [
                "up (layer 1) depends on high (layer 5)",
                "bare has no `layer` under [package.metadata.agora]",
            ]
        );
    }
}
