use std::io::Read;

use confu_assets::{Key, MAX_PROJECT_BYTES, Sample, parse_key};
use confu_engine::{Patch, json};
use sha2::{Digest, Sha256};

pub const TAG: &[u8] = b"CFP-BND1";
const HEADER: usize = 12;
const MANIFEST: usize = 8 * 1024 * 1024;

pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    let limit = HEADER + MANIFEST + MAX_PROJECT_BYTES;
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {path}: {error}"))?;
    if bytes.len() > limit {
        return Err("Project exceeds the file size limit.".into());
    }
    Ok(bytes)
}

type Assets = Vec<(Key, Sample)>;

pub fn read_bundle(bytes: &[u8]) -> Result<(Patch, Assets), String> {
    if !bytes.starts_with(TAG) {
        return Err("Invalid project header.".into());
    }
    let size = bytes.get(8..HEADER).ok_or("Truncated project header.")?;
    let length = u32::from_le_bytes(size.try_into().unwrap()) as usize;
    if !(1..=MANIFEST).contains(&length) {
        return Err("Invalid project manifest size.".into());
    }
    let manifest = bytes
        .get(HEADER..HEADER + length)
        .ok_or("Truncated project manifest.")?;
    let root = json::parse(std::str::from_utf8(manifest).map_err(|_| "Manifest is not UTF-8.")?)?;
    let song = confu_doc::migrate(root.get("song").ok_or("Project has no song.")?)
        .map_err(|e| e.to_string())?;
    let mut compiled = confu_doc::compile(&song);
    let list = root
        .get("assets")
        .and_then(json::Value::as_array)
        .ok_or("Invalid project asset list.")?;
    let mut expected = std::mem::take(&mut compiled.assets);
    if list.len() != expected.len() {
        return Err("Project samples do not match its song.".into());
    }

    let mut assets = Vec::new();
    let mut offset = HEADER + length;
    for entry in list {
        let hash = entry
            .get("hash")
            .and_then(json::Value::as_str)
            .ok_or("Missing sample hash.")?;
        let key = parse_key(hash).ok_or("Invalid sample hash.")?;
        let size = expected
            .remove(hash)
            .ok_or("Unexpected or duplicate sample hash.")?;
        if entry.get("bytes").and_then(json::Value::as_f64) != Some(size as f64) {
            return Err("Project sample size disagrees with its song.".into());
        }
        let blob = bytes
            .get(offset..offset + size)
            .ok_or("Truncated project sample.")?;
        if <[u8; 32]>::from(Sha256::digest(blob)) != key {
            return Err("Project sample failed its content hash.".into());
        }
        assets.push((key, Sample::from_canonical(blob)?));
        offset += size;
    }
    if offset != bytes.len() {
        return Err("Unexpected data after project's samples.".into());
    }

    if !song.arrangement().is_empty() {
        for module in compiled
            .modules
            .iter_mut()
            .filter(|module| module.kind == "confu.seq")
        {
            module.params.insert("song".to_owned(), 1.0);
        }
    }
    Ok((Patch::from_json(&compiled.to_json())?, assets))
}
