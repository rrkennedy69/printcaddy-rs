//! A Tinkercad bookmark capture (`tinkercad-evaluated-world-v1`) becomes bodies.
//! World triangles are already placed. Y in the capture is depth, Z is up.

use serde_json::Value;

use glam::Vec3;

use crate::color::DEFAULT_MODEL_COLOR;
use crate::document::Document;
use crate::mesh::{face_normal, Mesh};

pub fn import_capture(doc: &mut Document, bytes: &[u8]) -> Result<usize, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| "That file is not JSON.".to_string())?;
    let shapes = if value.is_array() {
        value.as_array().cloned().unwrap_or_default()
    } else {
        value
            .get("shapes")
            .and_then(|item| item.as_array())
            .cloned()
            .ok_or_else(|| "The selected file is not a Tinkercad export.".to_string())?
    };
    if let Some(format) = value.get("format").and_then(|item| item.as_str()) {
        if format != "tinkercad-evaluated-world-v1" {
            return Err("Unsupported capture format; export again with the current bookmark.".into());
        }
    }
    let meshes = value.get("meshes").cloned().unwrap_or(Value::Object(Default::default()));
    let mut count = 0;
    walk(doc, &shapes, &meshes, false, &mut count)?;
    if count == 0 {
        return Err("That capture has no shapes to import.".into());
    }
    Ok(count)
}

fn walk(doc: &mut Document, nodes: &[Value], meshes: &Value, parent_hole: bool, count: &mut usize) -> Result<(), String> {
    for node in nodes {
        if node.pointer("/tags/preview").is_some() {
            continue;
        }
        let id = node
            .get("versions_id")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        let hole = parent_hole || node.pointer("/tags/volumePolarity").and_then(|item| item.as_i64()) == Some(-1);
        let name = node
            .pointer("/tags/label")
            .and_then(|item| item.as_str())
            .filter(|label| !label.is_empty())
            .unwrap_or("Shape");
        if let Some(mesh) = mesh_of(meshes, id)? {
            let object = doc.add_placed_mesh(name, DEFAULT_MODEL_COLOR, mesh);
            doc.set_hole(object, hole);
            *count += 1;
        }
        if let Some(children) = node.get("children").and_then(|item| item.as_array()) {
            walk(doc, children, meshes, hole, count)?;
        }
    }
    Ok(())
}

fn mesh_of(meshes: &Value, id: &str) -> Result<Option<Mesh>, String> {
    if id.is_empty() {
        return Ok(None);
    }
    let Some(mesh) = meshes.get(id) else {
        return Ok(None);
    };
    if mesh.get("space").and_then(|item| item.as_str()) != Some("world") {
        return Err(format!("{id}: expected finite complete world-space triangles"));
    }
    let Some(positions) = mesh.get("positions").and_then(|item| item.as_array()) else {
        return Err(format!("{id}: expected finite complete world-space triangles"));
    };
    if positions.is_empty() || positions.len() % 9 != 0 {
        return Err(format!("{id}: expected finite complete world-space triangles"));
    }
    let mut xyz = Vec::with_capacity(positions.len());
    for value in positions {
        let Some(number) = value.as_f64() else {
            return Err(format!("{id}: expected finite complete world-space triangles"));
        };
        if !number.is_finite() {
            return Err(format!("{id}: expected finite complete world-space triangles"));
        }
        xyz.push(number as f32);
    }
    let mut mesh_positions = Vec::with_capacity(xyz.len() / 3);
    for point in xyz.chunks_exact(3) {
        // Capture Y is depth and Z is up.
        mesh_positions.push([point[0], point[2], -point[1]]);
    }
    let mut normals = Vec::with_capacity(mesh_positions.len());
    for tri in mesh_positions.chunks_exact(3) {
        let n = face_normal(
            Vec3::from_array(tri[0]),
            Vec3::from_array(tri[1]),
            Vec3::from_array(tri[2]),
        );
        normals.push([n.x, n.y, n.z]);
        normals.push([n.x, n.y, n.z]);
        normals.push([n.x, n.y, n.z]);
    }
    let indices: Vec<u32> = (0..mesh_positions.len() as u32).collect();
    Ok(Some(Mesh {
        positions: mesh_positions,
        normals,
        indices,
    }))
}
