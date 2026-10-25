//! Chapter 7's loader for Wavefront OBJ files and their MTL materials, over
//! `tobj`.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::cad::geometry::{Triangles, merge_corners};
use crate::cad::{CadLoadError, CadModel, CadSettings, ParsedPart, finish_model};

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

        let (models, materials) =
            tobj::load_obj_buf(&mut bytes.as_slice(), &OPTIONS, |name| {
                let library = libraries.get(name.to_string_lossy().as_ref());
                match library {
                    Some(library) => tobj::load_mtl_buf(&mut library.as_slice()),
                    None => Err(tobj::LoadError::OpenFileFailed),
                }
            })?;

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

        let names: Vec<String> = materials.iter().map(|m| m.name.clone()).collect();
        let parts = models
            .into_iter()
            .map(|model| part(model, &handles, &names))
            .collect();
        finish_model(parts, settings, load_context)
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
fn part(
    model: tobj::Model,
    materials: &[Handle<StandardMaterial>],
    names: &[String],
) -> ParsedPart {
    let mesh = model.mesh;
    let positions: Vec<Vec3> = mesh
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| Vec3::from_array(*p))
        .collect();
    let indices: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
    let material = mesh.material_id.and_then(|id| materials.get(id).cloned());
    let material_name = mesh.material_id.and_then(|id| names.get(id).cloned());
    if !mesh.normals.is_empty() && mesh.normals.len() == mesh.positions.len() {
        let normals = mesh
            .normals
            .as_chunks::<3>()
            .0
            .iter()
            .map(|n| Vec3::from_array(*n))
            .collect();
        let triangles = Triangles { positions, indices };
        return ParsedPart {
            name: model.name,
            triangles,
            normals: Some(normals),
            material,
            material_name,
        };
    }
    let corners = indices.iter().map(|t| t.map(|i| positions[i as usize]));
    let (triangles, _degenerate) = merge_corners(corners);
    ParsedPart {
        name: model.name,
        triangles,
        normals: None,
        material,
        material_name,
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
