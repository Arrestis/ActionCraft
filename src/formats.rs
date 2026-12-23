//! Native Rust readers for .glb / .gltf and .3mf (no Blender, no Python), at full resolution: every
//! vertex and triangle in the file is kept. STL and OBJ readers live in mesh.rs. Each mesh / object
//! becomes its own part, so multi-part kits arrive as separate pieces.

use crate::mesh::*;
use std::io::Read;
use std::path::Path;

/// Open any model file ActionCraft can read natively.
pub fn load_any(path: &Path) -> Result<Model, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "stl" => load_stl(path),
        "obj" => load_obj(path),
        "glb" | "gltf" => load_gltf(path),
        "3mf" => load_3mf(path),
        _ => Err(format!(".{ext} files need Blender to open (STL, OBJ, GLB, GLTF and 3MF open natively).")),
    }
}

/// File types opened natively (everything else goes through Blender).
pub fn is_native(ext: &str) -> bool {
    matches!(ext, "stl" | "obj" | "glb" | "gltf" | "3mf")
}

// ---------------------------------------------------------------- glTF 2.0

type Mat4 = [f32; 16]; // column-major

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for row in 0..4 {
            r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
        }
    }
    r
}

const IDENT: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn node_matrix(n: &serde_json::Value) -> Mat4 {
    if let Some(m) = n.get("matrix").and_then(|m| m.as_array()) {
        if m.len() == 16 {
            let mut r = [0.0; 16];
            for (i, v) in m.iter().enumerate() {
                r[i] = v.as_f64().unwrap_or(0.0) as f32;
            }
            return r;
        }
    }
    let f = |key: &str, d: &[f32]| -> Vec<f32> {
        n.get(key).and_then(|a| a.as_array()).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_else(|| d.to_vec())
    };
    let t = f("translation", &[0.0, 0.0, 0.0]);
    let q = f("rotation", &[0.0, 0.0, 0.0, 1.0]);
    let s = f("scale", &[1.0, 1.0, 1.0]);
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let r = [
        1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w), 0.0,
        2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w), 0.0,
        2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y), 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let mut m = r;
    for c in 0..3 {
        for row in 0..3 {
            m[c * 4 + row] *= s[c];
        }
    }
    m[12] = t[0];
    m[13] = t[1];
    m[14] = t[2];
    m
}

fn apply(m: &Mat4, p: V3) -> V3 {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let Some(v) = val(c) else { continue };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

pub fn load_gltf(path: &Path) -> Result<Model, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let (json, glb_bin): (serde_json::Value, Option<Vec<u8>>) = if data.len() >= 12 && &data[0..4] == b"glTF" {
        // binary container: header, JSON chunk, optional BIN chunk
        let mut o = 12;
        let mut json = None;
        let mut bin = None;
        while o + 8 <= data.len() {
            let len = u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as usize;
            let kind = &data[o + 4..o + 8];
            let body = data.get(o + 8..o + 8 + len).ok_or("GLB chunk runs past the end of the file")?;
            if kind == b"JSON" {
                json = Some(serde_json::from_slice(body).map_err(|e| format!("GLB JSON: {e}"))?);
            } else if kind == b"BIN\0" {
                bin = Some(body.to_vec());
            }
            o += 8 + len;
        }
        (json.ok_or("GLB has no JSON chunk")?, bin)
    } else {
        (serde_json::from_slice(&data).map_err(|e| format!("glTF JSON: {e}"))?, None)
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let buffers: Vec<Vec<u8>> = json
        .get("buffers")
        .and_then(|b| b.as_array())
        .map(|arr| {
            arr.iter()
                .map(|b| match b.get("uri").and_then(|u| u.as_str()) {
                    None => Ok(glb_bin.clone().unwrap_or_default()),
                    Some(u) if u.starts_with("data:") => b64_decode(u.split(',').nth(1).unwrap_or("")),
                    Some(u) => std::fs::read(dir.join(u.replace("%20", " "))).map_err(|e| format!("glTF buffer {u}: {e}")),
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .transpose()?
        .unwrap_or_default();
    let views = json.get("bufferViews").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let accessors = json.get("accessors").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let meshes = json.get("meshes").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let nodes = json.get("nodes").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let u = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as usize;

    // read accessor `i` as a list of components (floats), with its element size
    let read = |i: usize| -> Result<(Vec<f64>, usize), String> {
        let a = accessors.get(i).ok_or("glTF accessor out of range")?;
        let count = u(a, "count");
        let ncomp = match a.get("type").and_then(|t| t.as_str()).unwrap_or("SCALAR") {
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => 1,
        };
        let ctype = u(a, "componentType");
        let csize = match ctype {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let mut out = vec![0.0f64; count * ncomp];
        let Some(vi) = a.get("bufferView").and_then(|x| x.as_u64()) else { return Ok((out, ncomp)) };
        let v = views.get(vi as usize).ok_or("glTF bufferView out of range")?;
        let buf = buffers.get(u(v, "buffer")).ok_or("glTF buffer out of range")?;
        let base = u(v, "byteOffset") + u(a, "byteOffset");
        let stride = v.get("byteStride").and_then(|x| x.as_u64()).map(|x| x as usize).unwrap_or(ncomp * csize);
        for e in 0..count {
            for c in 0..ncomp {
                let o = base + e * stride + c * csize;
                let b = buf.get(o..o + csize).ok_or("glTF data runs past its buffer")?;
                out[e * ncomp + c] = match ctype {
                    5120 => b[0] as i8 as f64,
                    5121 => b[0] as f64,
                    5122 => i16::from_le_bytes([b[0], b[1]]) as f64,
                    5123 => u16::from_le_bytes([b[0], b[1]]) as f64,
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                    _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                };
            }
        }
        Ok((out, ncomp))
    };

    let mut parts: Vec<Part> = Vec::new();
    let add_mesh = |mi: usize, m: &Mat4, name: &str, parts: &mut Vec<Part>| -> Result<(), String> {
        let Some(mesh) = meshes.get(mi) else { return Ok(()) };
        let mut part = Part::new(name, [190, 190, 200]);
        for prim in mesh.get("primitives").and_then(|p| p.as_array()).cloned().unwrap_or_default() {
            let mode = prim.get("mode").and_then(|x| x.as_u64()).unwrap_or(4);
            if mode != 4 && mode != 5 && mode != 6 {
                continue; // points / lines
            }
            let Some(pi) = prim.get("attributes").and_then(|a| a.get("POSITION")).and_then(|x| x.as_u64()) else { continue };
            let (pos, _) = read(pi as usize)?;
            let base = part.positions.len() as u32;
            for c in pos.chunks(3) {
                part.positions.push(apply(m, [c[0] as f32, c[1] as f32, c[2] as f32]));
            }
            let n = (pos.len() / 3) as u32;
            let idx: Vec<u32> = match prim.get("indices").and_then(|x| x.as_u64()) {
                Some(ii) => read(ii as usize)?.0.into_iter().map(|x| x as u32).collect(),
                None => (0..n).collect(),
            };
            match mode {
                4 => {
                    for t in idx.chunks(3).filter(|t| t.len() == 3) {
                        part.tris.push([base + t[0], base + t[1], base + t[2]]);
                    }
                }
                5 => {
                    for k in 2..idx.len() {
                        let (a, b, c) = if k % 2 == 0 { (idx[k - 2], idx[k - 1], idx[k]) } else { (idx[k - 1], idx[k - 2], idx[k]) };
                        part.tris.push([base + a, base + b, base + c]);
                    }
                }
                _ => {
                    for k in 2..idx.len() {
                        part.tris.push([base + idx[0], base + idx[k - 1], base + idx[k]]);
                    }
                }
            }
        }
        // a mirrored node transform flips the winding: keep faces pointing outwards
        let det = m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2]);
        if det < 0.0 {
            for t in part.tris.iter_mut() {
                t.swap(1, 2);
            }
        }
        if !part.tris.is_empty() {
            parts.push(part);
        }
        Ok(())
    };

    // walk the scene graph (or every mesh once if there are no nodes)
    if nodes.is_empty() {
        for mi in 0..meshes.len() {
            add_mesh(mi, &IDENT, &format!("Mesh {}", mi + 1), &mut parts)?;
        }
    } else {
        let scene = json.get("scene").and_then(|s| s.as_u64()).unwrap_or(0) as usize;
        let roots: Vec<usize> = json
            .get("scenes")
            .and_then(|s| s.as_array())
            .and_then(|s| s.get(scene))
            .and_then(|s| s.get("nodes"))
            .and_then(|n| n.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as usize).collect())
            .unwrap_or_else(|| {
                // no scene: every node that is nobody's child
                let kids: std::collections::HashSet<usize> = nodes.iter().flat_map(|n| n.get("children").and_then(|c| c.as_array()).cloned().unwrap_or_default()).filter_map(|x| x.as_u64()).map(|x| x as usize).collect();
                (0..nodes.len()).filter(|i| !kids.contains(i)).collect()
            });
        let mut stack: Vec<(usize, Mat4, usize)> = roots.into_iter().map(|r| (r, IDENT, 0)).collect();
        while let Some((ni, parent, depth)) = stack.pop() {
            let Some(n) = nodes.get(ni) else { continue };
            if depth > 64 {
                continue;
            }
            let m = mat_mul(&parent, &node_matrix(n));
            if let Some(mi) = n.get("mesh").and_then(|x| x.as_u64()) {
                let name = n.get("name").and_then(|x| x.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("Part {}", parts.len() + 1));
                add_mesh(mi as usize, &m, &name, &mut parts)?;
            }
            for c in n.get("children").and_then(|c| c.as_array()).cloned().unwrap_or_default() {
                if let Some(c) = c.as_u64() {
                    stack.push((c as usize, m, depth + 1));
                }
            }
        }
    }
    finish(parts, path, "glTF")
}

// ---------------------------------------------------------------- 3MF

pub fn load_3mf(path: &Path) -> Result<Model, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("3MF isn't a valid zip: {e}"))?;
    let mut docs = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        if file.name().to_lowercase().ends_with(".model") {
            let mut s = String::new();
            file.read_to_string(&mut s).map_err(|e| e.to_string())?;
            docs.push(s);
        }
    }
    if docs.is_empty() {
        return Err("No 3D model inside the 3MF file".into());
    }
    let mut parts = Vec::new();
    for doc in &docs {
        let unit = attr(doc.split("<model").nth(1).unwrap_or(""), "unit").unwrap_or_else(|| "millimeter".into());
        let k = match unit.as_str() {
            "micron" => 0.001,
            "centimeter" => 10.0,
            "inch" => 25.4,
            "foot" => 304.8,
            "meter" => 1000.0,
            _ => 1.0,
        };
        // every <object> with a <mesh> becomes a part (3MF is Z-up, like STL)
        for obj in doc.split("<object").skip(1) {
            let Some(mesh) = obj.split("</mesh>").next().filter(|m| m.contains("<mesh")) else { continue };
            let name = attr(obj, "name").unwrap_or_else(|| format!("Object {}", attr(obj, "id").unwrap_or_default()));
            let mut part = Part::new(&name, [190, 190, 200]);
            for v in mesh.split("<vertex ").skip(1) {
                let g = |a: &str| attr(v, a).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0) * k;
                part.positions.push([g("x"), g("z"), -g("y")]);
            }
            let n = part.positions.len() as u32;
            for t in mesh.split("<triangle ").skip(1) {
                let g = |a: &str| attr(t, a).and_then(|s| s.parse::<u32>().ok());
                if let (Some(a), Some(b), Some(c)) = (g("v1"), g("v2"), g("v3")) {
                    if a < n && b < n && c < n {
                        part.tris.push([a, b, c]);
                    }
                }
            }
            if !part.tris.is_empty() {
                parts.push(part);
            }
        }
    }
    finish(parts, path, "3MF")
}

/// The value of attribute `name` in the tag that `s` starts inside of.
fn attr(s: &str, name: &str) -> Option<String> {
    let head = &s[..s.find('>').unwrap_or(s.len())];
    let key = format!("{name}=\"");
    let mut from = 0;
    while let Some(i) = head[from..].find(&key) {
        let at = from + i;
        // a whole attribute name, not the end of a longer one
        if at == 0 || head.as_bytes()[at - 1].is_ascii_whitespace() {
            let rest = &head[at + key.len()..];
            return Some(rest[..rest.find('"')?].to_string());
        }
        from = at + key.len();
    }
    None
}

fn finish(parts: Vec<Part>, path: &Path, what: &str) -> Result<Model, String> {
    if parts.is_empty() {
        return Err(format!("No triangles found in the {what} file"));
    }
    let palette = [[190, 190, 200], [214, 170, 140], [70, 120, 200], [60, 66, 80], [120, 84, 60], [150, 110, 190]];
    let parts = parts
        .into_iter()
        .enumerate()
        .map(|(i, mut p)| {
            p.color = palette[i % palette.len()];
            p
        })
        .collect();
    Ok(Model { name: file_stem(path), parts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_glb_and_3mf_at_full_resolution() {
        let dir = std::env::temp_dir().join("ac_formats_test");
        std::fs::create_dir_all(&dir).unwrap();
        // a GLB with one indexed triangle pair (a square), node translated by +2 in X
        let pos: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
        let idx: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let mut bin: Vec<u8> = pos.iter().flat_map(|f| f.to_le_bytes()).collect();
        bin.extend(idx.iter().flat_map(|i| i.to_le_bytes()));
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let json = serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0, "name": "Square", "translation": [2.0, 0.0, 0.0]}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 48}, {"buffer": 0, "byteOffset": 48, "byteLength": 12}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"}, {"bufferView": 1, "componentType": 5123, "count": 6, "type": "SCALAR"}]
        });
        let mut js = serde_json::to_vec(&json).unwrap();
        while !js.len().is_multiple_of(4) {
            js.push(b' ');
        }
        let mut glb = Vec::new();
        glb.extend(b"glTF");
        glb.extend(2u32.to_le_bytes());
        glb.extend(((12 + 8 + js.len() + 8 + bin.len()) as u32).to_le_bytes());
        glb.extend((js.len() as u32).to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(&js);
        glb.extend((bin.len() as u32).to_le_bytes());
        glb.extend(b"BIN\0");
        glb.extend(&bin);
        let p = dir.join("square.glb");
        std::fs::write(&p, glb).unwrap();
        let m = load_any(&p).unwrap();
        assert_eq!(m.parts.len(), 1);
        assert_eq!(m.parts[0].name, "Square");
        assert_eq!(m.tri_count(), 2);
        assert!((m.parts[0].positions[0][0] - 2.0).abs() < 1e-6, "node transform applied");

        // a 3MF with two objects (a kit), in millimetres
        let model = r#"<?xml version="1.0"?><model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources>
<object id="1" name="Arm" type="model"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/><vertex x="0" y="0" z="10"/></vertices>
<triangles><triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/><triangle v1="0" v2="3" v3="2"/><triangle v1="1" v2="2" v3="3"/></triangles></mesh></object>
<object id="2" name="Leg" type="model"><mesh><vertices><vertex x="20" y="0" z="0"/><vertex x="30" y="0" z="0"/><vertex x="20" y="10" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
</resources><build><item objectid="1"/><item objectid="2"/></build></model>"#;
        let p3 = dir.join("kit.3mf");
        {
            let f = std::fs::File::create(&p3).unwrap();
            let mut z = zip::ZipWriter::new(f);
            z.start_file("3D/3dmodel.model", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, model.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let k = load_any(&p3).unwrap();
        assert_eq!(k.parts.len(), 2);
        assert_eq!(k.parts[0].name, "Arm");
        assert_eq!(k.tri_count(), 5);
        // Z-up file becomes Y-up: the 10 mm Z vertex is 10 mm tall
        assert!(k.parts[0].positions.iter().any(|p| (p[1] - 10.0).abs() < 1e-5));
    }
}

// ---------------------------------------------------------------- native writers (full resolution)

/// GLB (binary glTF 2.0): one mesh + node per part, every vertex and triangle as-is (metres, Y up).
pub fn save_glb(parts: &[&Part], path: &Path) -> Result<(), String> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let off = bin.len();
        for v in &p.positions {
            for k in 0..3 {
                let x = v[k] * 0.001;
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
                bin.extend(x.to_le_bytes());
            }
        }
        views.push(serde_json::json!({"buffer": 0, "byteOffset": off, "byteLength": bin.len() - off, "target": 34962}));
        accessors.push(serde_json::json!({"bufferView": views.len() - 1, "componentType": 5126, "count": p.positions.len(), "type": "VEC3", "min": lo, "max": hi}));
        let ioff = bin.len();
        for t in &p.tris {
            for i in t {
                bin.extend(i.to_le_bytes());
            }
        }
        views.push(serde_json::json!({"buffer": 0, "byteOffset": ioff, "byteLength": bin.len() - ioff, "target": 34963}));
        accessors.push(serde_json::json!({"bufferView": views.len() - 1, "componentType": 5125, "count": p.tris.len() * 3, "type": "SCALAR"}));
        meshes.push(serde_json::json!({"name": p.name, "primitives": [{"attributes": {"POSITION": accessors.len() - 2}, "indices": accessors.len() - 1}]}));
        nodes.push(serde_json::json!({"name": p.name, "mesh": i}));
    }
    let json = serde_json::json!({
        "asset": {"version": "2.0", "generator": "ActionCraft"},
        "scene": 0, "scenes": [{"nodes": (0..parts.len()).collect::<Vec<_>>()}],
        "nodes": nodes, "meshes": meshes, "accessors": accessors, "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    let mut js = serde_json::to_vec(&json).map_err(|e| e.to_string())?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut out = Vec::with_capacity(28 + js.len() + bin.len());
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(((12 + 8 + js.len() + 8 + bin.len()) as u32).to_le_bytes());
    out.extend((js.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&js);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&bin);
    std::fs::write(path, out).map_err(|e| e.to_string())
}

/// 3MF: one object per part, in millimetres, Z up (what slicers expect), every triangle as-is.
pub fn save_3mf(parts: &[&Part], path: &Path) -> Result<(), String> {
    use std::fmt::Write as _;
    use std::io::Write as _;
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n<resources>\n");
    for (i, p) in parts.iter().enumerate() {
        let name: String = p.name.chars().filter(|c| !matches!(c, '<' | '>' | '&' | '"')).collect();
        let _ = writeln!(x, "<object id=\"{}\" name=\"{name}\" type=\"model\"><mesh><vertices>", i + 1);
        for v in &p.positions {
            let _ = writeln!(x, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", v[0], -v[2], v[1]);
        }
        x.push_str("</vertices><triangles>\n");
        for t in &p.tris {
            let _ = writeln!(x, "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2]);
        }
        x.push_str("</triangles></mesh></object>\n");
    }
    x.push_str("</resources>\n<build>\n");
    for i in 0..parts.len() {
        let _ = writeln!(x, "<item objectid=\"{}\"/>", i + 1);
    }
    x.push_str("</build>\n</model>\n");
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let ct = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>";
    for (name, body) in [("[Content_Types].xml", ct), ("_rels/.rels", rels), ("3D/3dmodel.model", x.as_str())] {
        z.start_file(name, opt).map_err(|e| e.to_string())?;
        z.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Read a just-written file back and compare it with what went in: (vertices in, triangles in,
/// triangles in the file). Proves no triangle was dropped or simplified.
pub fn verify_written(parts: &[&Part], path: &Path) -> Result<(usize, usize, usize), String> {
    let v_in: usize = parts.iter().map(|p| p.positions.len()).sum();
    let t_in: usize = parts.iter().map(|p| p.tris.len()).sum();
    let back = load_any(path)?;
    Ok((v_in, t_in, back.tri_count()))
}

#[cfg(test)]
mod write_tests {
    use super::*;

    #[test]
    fn every_export_keeps_every_triangle() {
        let mut fig = test_figure();
        for p in fig.parts.iter_mut() {
            p.subdivide();
        }
        let parts: Vec<&Part> = fig.parts.iter().collect();
        let dir = std::env::temp_dir().join("ac_export_test");
        std::fs::create_dir_all(&dir).unwrap();
        let t_in: usize = parts.iter().map(|p| p.tris.len()).sum();
        save_glb(&parts, &dir.join("f.glb")).unwrap();
        save_3mf(&parts, &dir.join("f.3mf")).unwrap();
        save_stl(&parts, &dir.join("f.stl")).unwrap();
        save_obj(&fig, &dir.join("f.obj"), false).unwrap();
        for f in ["f.glb", "f.3mf", "f.stl", "f.obj"] {
            let (_, tin, tout) = verify_written(&parts, &dir.join(f)).unwrap();
            assert_eq!((tin, tout), (t_in, t_in), "{f}");
        }
        assert_eq!(load_any(&dir.join("f.3mf")).unwrap().parts.len(), fig.parts.len());
    }
}
