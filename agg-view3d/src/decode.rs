//! Triangle readers shared by the archive and local file previews. Preserve
//! open surfaces and repeated vertices. Coordinates are normalized by TriangleMesh.
use crate::TriangleMesh;
use std::path::Path;

type Point = [f32; 3];

/// Extension matching is case-insensitive on every platform.
pub fn mesh_extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    ["stl", "obj", "off", "ply"]
        .into_iter()
        .find(|e| e.eq_ignore_ascii_case(ext))
}

/// Avoid taking over unrelated text (and compiler .obj files) on the strength
/// of the extension alone. Decoding later validates the complete mesh.
pub fn model_format(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    let format = mesh_extension(path)?;
    let start = bytes
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(bytes)
        .trim_ascii_start();
    let matches = match format {
        "stl" => start.starts_with(b"solid") || (bytes.len() >= 84 && bytes[..84].contains(&0)),
        "off" => start
            .split(|&b| b == b'\n')
            .map(|line| line.trim_ascii_start())
            .find(|line| !line.is_empty() && !line.starts_with(b"#"))
            .is_some_and(|line| line.starts_with(b"OFF")),
        "ply" => start.starts_with(b"ply"),
        "obj" => {
            !bytes.contains(&0)
                && start
                    .split(|&b| b == b'\n')
                    .any(|line| matches!(line.trim_ascii_start(), [b'v' | b'f', b' ' | b'\t', ..]))
        }
        _ => false,
    };
    matches.then_some(format)
}

/// Decode XYZ geometry for display. Materials and textures are not imported.
pub fn decode_mesh(format: &str, bytes: &[u8]) -> Result<TriangleMesh, String> {
    if bytes.len() > 256 * 1024 * 1024 {
        return Err("Mesh is too large".into());
    }
    let lower = format.to_ascii_lowercase();
    let format = lower.as_str();
    let vertices = match format {
        "stl" => stl(bytes),
        "obj" | "off" => indexed(format, bytes),
        "ply" => ply(bytes
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(bytes)
            .trim_ascii_start()),
        _ => None,
    }
    .ok_or_else(|| format!("Invalid {format} data"))?;
    TriangleMesh::new(vertices).map_err(str::to_owned)
}

fn point(bytes: &[u8; 12]) -> Point {
    std::array::from_fn(|i| f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()))
}

fn xyz<'a>(mut it: impl Iterator<Item = &'a str>) -> Option<Point> {
    Some([
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ])
}

fn stl(bytes: &[u8]) -> Option<Vec<Point>> {
    if bytes.len() >= 84 {
        let declared = u32::from_le_bytes(bytes[80..84].try_into().ok()?) as usize;
        let complete = (bytes.len() - 84) / 50;
        // Some binary STLs start with "solid", or lack the last declared record.
        if complete > 0
            && (declared.abs_diff(complete) <= 1
                || (bytes[..84].contains(&0) && !bytes.trim_ascii_start().starts_with(b"solid")))
        {
            let mut points = Vec::with_capacity(complete * 3);
            for face in bytes[84..].as_chunks::<50>().0 {
                for p in face[12..48].as_chunks::<12>().0 {
                    points.push(point(p));
                }
            }
            return Some(points);
        }
    }
    std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .filter_map(|line| {
            let mut it = line.split_ascii_whitespace();
            (it.next()? == "vertex").then(|| xyz(it))
        })
        .collect()
}

fn fan(
    points: &[Point],
    indices: impl Iterator<Item = Option<usize>>,
    out: &mut Vec<Point>,
) -> Option<()> {
    let mut verts = indices.map(|i| points.get(i?).copied());
    let first = verts.next()??;
    let mut prev = verts.next()??;
    let before = out.len();
    for next in verts {
        let p = next?;
        // Keep indexed file expansion bounded on wasm and desktop.
        if out.len() >= 12_000_000 {
            return None;
        }
        out.extend([first, prev, p]);
        prev = p;
    }
    (out.len() > before).then_some(())
}

fn counted_faces<'a>(
    mut lines: impl Iterator<Item = &'a str>,
    n: usize,
    f: usize,
) -> Option<Vec<Point>> {
    let mut points = Vec::new();
    let mut out = Vec::new();
    for _ in 0..n {
        points.push(xyz(lines.next()?.split_ascii_whitespace())?);
    }
    for _ in 0..f {
        let mut it = lines.next()?.split_ascii_whitespace();
        let count = it.next()?.parse::<usize>().ok()?;
        if count < 3 {
            return None;
        }
        fan(
            &points,
            (0..count).map(|_| it.next()?.parse().ok()),
            &mut out,
        )?;
    }
    Some(out)
}

fn indexed(format: &str, bytes: &[u8]) -> Option<Vec<Point>> {
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));
    let mut lines = text
        .lines()
        .map(|s| s.split('#').next().unwrap().trim())
        .filter(|s| !s.is_empty());
    let mut points = Vec::new();
    let mut out = Vec::new();
    if format == "off" {
        let header = lines.next()?.strip_prefix("OFF")?.trim();
        let counts = if header.is_empty() {
            lines.next()?
        } else {
            header
        };
        let mut counts = counts.split_ascii_whitespace();
        let n: usize = counts.next()?.parse().ok()?;
        let f: usize = counts.next()?.parse().ok()?;
        return counted_faces(lines, n, f);
    } else {
        for line in lines {
            let mut it = line.split_ascii_whitespace();
            match it.next()? {
                "v" => points.push(xyz(it)?),
                "f" => fan(
                    &points,
                    it.map(|s| {
                        let i: isize = s.split('/').next()?.parse().ok()?;
                        if i < 0 {
                            points.len().checked_add_signed(i)
                        } else {
                            (i as usize).checked_sub(1)
                        }
                    }),
                    &mut out,
                )?,
                _ => {}
            }
        }
    }
    Some(out)
}

// PLY: check the layout before interpreting binary records. Common files
// put normals/colours after XYZ. These affect stride even when not displayed.
fn ply(bytes: &[u8]) -> Option<Vec<Point>> {
    let mut data = bytes;
    let mut line = || {
        let end = data.iter().position(|&b| b == b'\n')?;
        let s = std::str::from_utf8(&data[..end]).ok()?.trim();
        data = &data[end + 1..];
        Some(s)
    };
    if line()? != "ply" {
        return None;
    }
    let mut ascii = None;
    let (mut vertices, mut faces) = (None, None);
    let mut stride = 0usize;
    let mut has_indices = false;
    loop {
        let fields: Vec<_> = line()?.split_ascii_whitespace().take(6).collect();
        match fields.as_slice() {
            ["comment" | "obj_info", ..] | [] => (),
            ["format", "ascii", "1.0"] => ascii = Some(true),
            ["format", "binary_little_endian", "1.0"] => ascii = Some(false),
            ["element", "vertex", n] if vertices.is_none() => {
                vertices = Some(n.parse::<usize>().ok()?)
            }
            ["element", "face", n] if vertices.is_some() && faces.is_none() => {
                faces = Some(n.parse::<usize>().ok()?)
            }
            ["property", ty, name] if vertices.is_some() && faces.is_none() => {
                if stride < 12
                    && (*name != ["x", "y", "z"][stride / 4] || !matches!(*ty, "float" | "float32"))
                {
                    return None;
                }
                stride += match *ty {
                    "char" | "uchar" | "int8" | "uint8" => 1,
                    "short" | "ushort" | "int16" | "uint16" => 2,
                    "float" | "float32" | "int" | "uint" | "int32" | "uint32" => 4,
                    "double" | "float64" => 8,
                    _ => return None,
                };
            }
            ["property", "list", "uchar" | "uint8", "int" | "uint" | "int32" | "uint32", "vertex_indices" | "vertex_index"]
                if faces.is_some() && !has_indices =>
            {
                has_indices = true
            }
            ["end_header"] => break,
            _ => return None,
        }
    }
    if stride < 12 || !has_indices {
        return None;
    }
    let (n, f) = (vertices?, faces?);
    if ascii? {
        return counted_faces(std::str::from_utf8(data).ok()?.lines(), n, f);
    }
    let (coords, mut data) = data.split_at_checked(n.checked_mul(stride)?)?;
    let points: Vec<_> = coords
        .chunks_exact(stride)
        .map(|p| point(p.first_chunk().unwrap()))
        .collect();
    let mut out = Vec::new();
    for _ in 0..f {
        let (&n, tail) = data.split_first()?;
        let (face, next) = tail.split_at_checked(n as usize * 4)?;
        fan(
            &points,
            face.as_chunks::<4>()
                .0
                .iter()
                .map(|&b| Some(u32::from_le_bytes(b) as usize)),
            &mut out,
        )?;
        data = next;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::decode_mesh as mesh;

    #[test]
    fn ascii_binary_and_truncated_stl() {
        let ascii = b"solid sample\nvertex 0 0 0\nvertex 0 1 0\nvertex 1 0 0\nendsolid";
        assert_eq!(mesh("stl", ascii).unwrap().triangles(), 1);
        let mut bytes = vec![0; 134];
        bytes[..5].copy_from_slice(b"solid");
        bytes[80] = 2;
        bytes[108..112].copy_from_slice(&1f32.to_le_bytes());
        bytes[124..128].copy_from_slice(&1f32.to_le_bytes());
        assert_eq!(mesh("stl", &bytes).unwrap().triangles(), 1);
    }

    #[test]
    fn binary_ply_honors_vertex_stride() {
        let mut bytes=b"ply\r\nformat binary_little_endian 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nelement face 1\nproperty list uchar int vertex_indices\nend_header\r\n".to_vec();
        for point in [[0f32, 0., 0.], [1., 0., 0.], [0., 1., 0.]] {
            for x in point {
                bytes.extend(x.to_le_bytes());
            }
            bytes.push(255);
        }
        bytes.push(3);
        for i in 0..3u32 {
            bytes.extend(i.to_le_bytes());
        }
        assert_eq!(mesh("ply", &bytes).unwrap().triangles(), 1);
        bytes.pop();
        assert!(mesh("ply", &bytes).is_err());
    }

    #[test]
    fn indexed_faces() {
        let obj = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf -4/1 -3/2 -2/3 -1/4";
        assert_eq!(mesh("obj", obj).unwrap().triangles(), 2);
        assert!(mesh("obj", b"f 1 2 3").is_err());
        assert_eq!(
            mesh("off", b"OFF\n3 1 0\n0 0 0\n1 0 0\n1 1 0\n3 0 1 2")
                .unwrap()
                .triangles(),
            1
        );
    }

    #[test]
    fn ply_ascii_and_short_records() {
        let data=b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2";
        assert_eq!(mesh("PLY", data).unwrap().triangles(), 1);
        assert!(mesh("ply", &data[..data.len() - 1]).is_err());
        assert!(mesh("off", b"OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n4 0 1 2").is_err());
        assert!(mesh("stl", &[b'a'; 200]).is_err());
    }
}
