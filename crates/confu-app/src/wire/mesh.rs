//! A frame's meshes on the wire: all their vertices, all their indices, and
//! the draws that say which of them each texture and clip takes.

use egui::ClippedPrimitive;
use egui::epaint::Primitive;

use super::{output, record, texture};

/// A vertex's bytes: its place, its place in the texture, its colour.
const VERTEX: usize = 20;

/// Makes `out` `len` bytes longer and returns them.
fn grown(out: &mut Vec<u8>, len: usize) -> &mut [u8] {
    let at = out.len();
    out.resize(at + len, 0);
    &mut out[at..]
}

/// Writes the three records of the meshes, in paint order.
pub(super) fn write(primitives: &[ClippedPrimitive], out: &mut Vec<u8>) {
    let meshes = || {
        (primitives.iter()).filter_map(|clipped| match &clipped.primitive {
            Primitive::Mesh(mesh) if !mesh.indices.is_empty() => Some(mesh),
            _ => None,
        })
    };
    // Most of a frame's bytes: each is written once, into room made for all.
    let count = meshes().map(|mesh| mesh.vertices.len()).sum::<usize>();
    record(out, output::VERTICES, |b| {
        let mut room = grown(b, count * VERTEX);
        for mesh in meshes() {
            let (to, rest) = room.split_at_mut(mesh.vertices.len() * VERTEX);
            for (to, v) in to.chunks_exact_mut(VERTEX).zip(&mesh.vertices) {
                to[..4].copy_from_slice(&v.pos.x.to_le_bytes());
                to[4..8].copy_from_slice(&v.pos.y.to_le_bytes());
                to[8..12].copy_from_slice(&v.uv.x.to_le_bytes());
                to[12..16].copy_from_slice(&v.uv.y.to_le_bytes());
                to[16..].copy_from_slice(&v.color.to_array());
            }
            room = rest;
        }
    });
    let count = meshes().map(|mesh| mesh.indices.len()).sum::<usize>();
    record(out, output::INDICES, |b| {
        let (mut room, mut base) = (grown(b, count * 4), 0);
        for mesh in meshes() {
            let (to, rest) = room.split_at_mut(mesh.indices.len() * 4);
            for (to, i) in to.chunks_exact_mut(4).zip(&mesh.indices) {
                to.copy_from_slice(&(base + i).to_le_bytes());
            }
            base += mesh.vertices.len() as u32;
            room = rest;
        }
    });
    record(out, output::DRAWS, |b| {
        let mut first = 0;
        for clipped in primitives {
            let (clear, c, texture, count) = match &clipped.primitive {
                Primitive::Mesh(mesh) if !mesh.indices.is_empty() => {
                    let count = mesh.indices.len() as u32;
                    (false, clipped.clip_rect, texture(mesh.texture_id), count)
                }
                Primitive::Clear(rect) => (true, clipped.clip_rect.intersect(*rect), 0, 0),
                _ => continue,
            };
            b.extend_from_slice(&u32::from(clear).to_le_bytes());
            for v in [c.min.x, c.min.y, c.max.x, c.max.y] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            for n in [texture, if clear { 0 } else { first }, count] {
                b.extend_from_slice(&n.to_le_bytes());
            }
            first += count;
        }
    });
}
