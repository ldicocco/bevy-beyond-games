//! An asset loader for Wavefront OBJ files and their MTL materials, over
//! `tobj`.

use std::time::Instant;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::geometry::{Triangles, merge_corners};
use crate::loader::{CadLoadError, ParsedPart, finish_model};
use crate::model::{CadModel, CadSettings};

// ANCHOR: options
/// Triangles with one index for all attributes, as a GPU wants them;
/// points and lines (`p`, `l`) are not geometry for a mesh.
const OPTIONS: tobj::LoadOptions = tobj::LoadOptions {
    single_index: true,
    triangulate: true,
    ignore_points: true,
    ignore_lines: true,
};
// ANCHOR_END: options

#[derive(Default, TypePath)]
pub struct ObjLoader;

impl AssetLoader for ObjLoader {
    type Asset = CadModel;
    type Settings = CadSettings;
    type Error = CadLoadError;

    // ANCHOR: load
    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &CadSettings,
        load_context: &mut LoadContext<'_>,
    ) -> Result<CadModel, CadLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;

        // `tobj` asks for material libraries by name, synchronously, while
        // it parses. Read them first, through the asset server, so that
        // they come from the same source and count as dependencies.
        let mut libraries: HashMap<String, Vec<u8>> = HashMap::default();
        for name in material_libraries(&bytes) {
            let path = load_context.path().resolve_embed_str(&name)?;
            match load_context.read_asset_bytes(&path).await {
                Ok(library) => _ = libraries.insert(name, library),
                Err(error) => {
                    warn!("{}: no materials from {path}: {error}", load_context.path())
                }
            }
        }

        let started = Instant::now();
        let (models, materials) =
            tobj::load_obj_buf(&mut bytes.as_slice(), &OPTIONS, |name| {
                let library = libraries.get(name.to_string_lossy().as_ref());
                match library {
                    Some(library) => tobj::load_mtl_buf(&mut library.as_slice()),
                    None => Err(tobj::LoadError::OpenFileFailed),
                }
            })?;
        let parse_ms = started.elapsed().as_secs_f64() * 1e3;

        // One labeled sub-asset per material, `Material/<name>`. `tobj`
        // reports an error only if no library gave it a material.
        let materials = materials.unwrap_or_else(|error| {
            if !libraries.is_empty() {
                warn!("{}: invalid material library: {error}", load_context.path());
            }
            Vec::new()
        });
        let handles: Vec<Handle<StandardMaterial>> = materials
            .iter()
            .map(|m| {
                load_context.add_labeled_asset(format!("Material/{}", m.name), pbr(m))
            })
            .collect();

        let parts = models
            .into_iter()
            .map(|model| part(model, &handles))
            .collect();
        let mut model = finish_model(parts, settings, load_context, "OBJ")?;
        model.stats.file_bytes = bytes.len();
        model.stats.parse_ms = parse_ms;
        Ok(model)
    }
    // ANCHOR_END: load

    fn extensions(&self) -> &[&str] {
        &["obj", "OBJ"]
    }
}

/// The names after `mtllib`, in order. A name may contain spaces.
fn material_libraries(obj: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(obj)
        .lines()
        .filter_map(|line| line.trim().strip_prefix("mtllib "))
        .map(|name| name.trim().to_owned())
        .collect()
}

// ANCHOR: part
/// One `tobj` model as a part. Normals from the file are used when every
/// vertex has one; otherwise the corners are merged and the normals built
/// like an STL file's.
fn part(model: tobj::Model, materials: &[Handle<StandardMaterial>]) -> ParsedPart {
    let mesh = model.mesh;
    let vectors = |numbers: &[f32]| -> Vec<Vec3> {
        let (triples, _) = numbers.as_chunks::<3>();
        triples.iter().map(|&v| v.into()).collect()
    };
    let positions = vectors(&mesh.positions);
    let indices: Vec<[u32; 3]> = mesh.indices.as_chunks().0.to_vec();
    let material = mesh.material_id.and_then(|id| materials.get(id).cloned());
    if !mesh.normals.is_empty() && mesh.normals.len() == mesh.positions.len() {
        let normals = vectors(&mesh.normals);
        let triangles = Triangles { positions, indices };
        return ParsedPart {
            name: model.name,
            triangles,
            normals: Some(normals),
            material,
        };
    }
    let corners = indices.iter().map(|t| t.map(|i| positions[i as usize]));
    let (triangles, _degenerate) = merge_corners(corners);
    ParsedPart {
        name: model.name,
        triangles,
        normals: None,
        material,
    }
}
// ANCHOR_END: part

// ANCHOR: pbr
/// An MTL material as a `StandardMaterial`. MTL predates physically based
/// shading; its PBR extension adds roughness `Pr` and metallic `Pm`,
/// which `tobj` keeps among the parameters it does not know.
fn pbr(material: &tobj::Material) -> StandardMaterial {
    let [r, g, b] = material.diffuse.unwrap_or([0.8, 0.8, 0.8]);
    let alpha = material.dissolve.unwrap_or(1.0);
    let extension = |key: &str| {
        let value = material.unknown_param.get(key)?;
        value.trim().parse::<f32>().ok()
    };
    StandardMaterial {
        // MTL does not say how Kd is encoded; like most readers, take sRGB.
        base_color: Color::srgba(r, g, b, alpha),
        perceptual_roughness: extension("Pr").unwrap_or(0.6),
        metallic: extension("Pm").unwrap_or(0.0),
        alpha_mode: if alpha < 1.0 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        },
        ..default()
    }
}
// ANCHOR_END: pbr

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_libraries_are_read_in_order_and_may_contain_spaces() {
        let obj = b"# mtllib commented.mtl\nmtllib first.mtl\no part\n\
                    \x20 mtllib  my parts.mtl \r\nv 0 0 0\n";
        assert_eq!(material_libraries(obj), ["first.mtl", "my parts.mtl"]);
        assert!(material_libraries(b"o part\nv 0 0 0\n").is_empty());
    }

    /// A unit square in the XY plane, as two triangles that `tobj` indexed
    /// with a vertex per corner of each triangle (six, of four positions).
    fn square(normals: Vec<f32>) -> tobj::Model {
        let corners = [
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ];
        let mesh = tobj::Mesh {
            positions: corners.iter().flat_map(|&[x, y]| [x, y, 0.0]).collect(),
            normals,
            indices: (0..6).collect(),
            material_id: Some(1),
            ..default()
        };
        tobj::Model::new(mesh, "square".into())
    }

    #[test]
    fn complete_file_normals_are_kept_as_written() {
        let normals = [0.0, 0.0, 1.0].repeat(6);
        let materials = [Handle::default(), Handle::default()];
        let parsed = part(square(normals), &materials);
        assert_eq!(parsed.name, "square");
        // Nothing merged: the file's vertices, one normal each.
        assert_eq!(parsed.triangles.positions.len(), 6);
        assert_eq!(parsed.triangles.indices, [[0, 1, 2], [3, 4, 5]]);
        assert_eq!(parsed.normals, Some(vec![Vec3::Z; 6]));
        assert!(parsed.material.is_some());
    }

    #[test]
    fn missing_or_partial_normals_merge_the_corners() {
        for normals in [Vec::new(), vec![0.0, 0.0, 1.0]] {
            // A material id past the file's materials is no material.
            let parsed = part(square(normals), &[Handle::default()]);
            assert_eq!(parsed.triangles.positions.len(), 4);
            assert_eq!(parsed.triangles.indices, [[0, 1, 2], [0, 2, 3]]);
            assert!(parsed.normals.is_none());
            assert!(parsed.material.is_none());
        }
    }

    #[test]
    fn mtl_materials_read_srgb_dissolve_and_the_pbr_extension() {
        let mut glass = tobj::Material {
            diffuse: Some([0.2, 0.4, 0.6]),
            dissolve: Some(0.5),
            ..default()
        };
        glass.unknown_param.insert("Pr".into(), " 0.1 ".into());
        glass
            .unknown_param
            .insert("Pm".into(), "not a number".into());
        let material = pbr(&glass);
        assert_eq!(material.base_color, Color::srgba(0.2, 0.4, 0.6, 0.5));
        assert_eq!(material.perceptual_roughness, 0.1);
        assert_eq!(material.metallic, 0.0);
        assert!(matches!(material.alpha_mode, AlphaMode::Blend));

        // Without Kd or d: light gray, opaque, the loader's roughness.
        let plain = pbr(&tobj::Material::default());
        assert_eq!(plain.base_color, Color::srgb(0.8, 0.8, 0.8));
        assert_eq!(plain.perceptual_roughness, 0.6);
        assert!(matches!(plain.alpha_mode, AlphaMode::Opaque));
    }
}
