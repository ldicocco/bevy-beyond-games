//! Outlines with `bevy_mod_outline`: hover, selection and an active alarm
//! as one outline around the whole machine, its width and color chosen by
//! `Highlight::strongest`, the precedence the other channels share.

use bevy::prelude::*;
use bevy_mod_outline::{
    ATTRIBUTE_OUTLINE_NORMAL, GenerateOutlineNormalsSettings, OutlineMeshExt,
    OutlineStencil, OutlineVolume, PropagateOutline,
};
use ch07_engineering_geometry::CadModelSpawned;

use crate::channels::{ALARM, HOVER, HoverStyle, SELECTION};
use crate::highlight::{Highlight, HighlightSystems, Level, Machine};

// ANCHOR: outline_of
/// The outline a machine's highlight asks for. One outline is one channel,
/// so the strongest state decides; widths are in logical pixels.
pub fn outline_of(highlight: &Highlight) -> OutlineVolume {
    let (width, colour) = match highlight.strongest() {
        None => return OutlineVolume::default(),
        Some(Level::Hover) => (2.0, HOVER),
        Some(Level::Selected) => (4.0, SELECTION),
        Some(Level::Alarm) => (5.0, ALARM),
    };
    OutlineVolume {
        visible: true,
        width,
        colour,
    }
}
// ANCHOR_END: outline_of

// ANCHOR: prepare
/// Every machine gets an outline, invisible until a highlight asks for it,
/// and a stencil, which masks its own interior and hides the outlines of
/// machines behind it. `PropagateOutline` makes every descendant inherit
/// both, the parts that arrive later included.
fn prepare_machine(add: On<Add<Machine>>, mut commands: Commands) {
    commands.entity(add.entity).insert((
        OutlineVolume::default(),
        OutlineStencil::default(),
        PropagateOutline,
    ));
}
// ANCHOR_END: prepare

// ANCHOR: outline_normals
/// Vertex extrusion pushes each vertex outward along its outline normal.
/// A CAD mesh keeps its edges sharp by giving a corner one vertex per face,
/// each with that face's normal; pushed apart, they open cracks. The
/// generated normals average the normals at each position, so the
/// vertices of a corner move together.
fn add_outline_normals(
    spawned: On<CadModelSpawned>,
    children: Query<&Children>,
    parts: Query<&Mesh3d>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for part in children.iter_descendants(spawned.entity) {
        let Ok(Mesh3d(handle)) = parts.get(part) else {
            continue;
        };
        // Machines that load one file share its meshes: generate once.
        let has_normals = meshes
            .get(handle)
            .is_none_or(|mesh| mesh.contains_attribute(ATTRIBUTE_OUTLINE_NORMAL));
        if has_normals {
            continue;
        }
        if let Some(mut mesh) = meshes.get_mut(handle)
            && let Err(error) = mesh
                .generate_outline_normals(&GenerateOutlineNormalsSettings::default())
        {
            warn!("no outline normals for {part}: {error}");
        }
    }
}
// ANCHOR_END: outline_normals

// ANCHOR: apply
/// The outline follows the highlight, when outlines are the chosen style.
fn apply_outlines(
    style: Res<HoverStyle>,
    mut machines: Query<(Ref<Highlight>, &mut OutlineVolume), With<Machine>>,
) {
    for (highlight, mut outline) in &mut machines {
        if !(style.is_changed() || highlight.is_changed()) {
            continue;
        }
        let wanted = match *style {
            HoverStyle::Outline => outline_of(&highlight),
            _ => OutlineVolume::default(),
        };
        // `OutlineVolume` has no `PartialEq`: compare what it shows.
        let same = outline.visible == wanted.visible
            && outline.width == wanted.width
            && outline.colour == wanted.colour;
        if !same {
            *outline = wanted;
        }
    }
}
// ANCHOR_END: apply

/// Outlines as the shared channel of hover, selection and alarm. Needs
/// `bevy_mod_outline`'s `OutlinePlugin`, which the application adds with
/// the method it wants as the default.
pub struct OutlinesPlugin;

impl Plugin for OutlinesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HoverStyle>()
            .add_observer(prepare_machine)
            .add_observer(add_outline_normals)
            .add_systems(Update, apply_outlines.in_set(HighlightSystems));
    }
}
