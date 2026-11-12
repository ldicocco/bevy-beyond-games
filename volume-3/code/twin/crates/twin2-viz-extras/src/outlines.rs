//! Hover, selection and an active alarm as one outline around the station,
//! with `bevy_mod_outline`, in place of Chapter 10's boxes (Chapter 10).
//! Status stays the surface color, and an alarm keeps its marker.
//!
//! The application adds `bevy_mod_outline`'s `OutlinePlugin` with the
//! method it wants, then `StationOutlinesPlugin`.

use bevy::prelude::*;
use bevy_mod_outline::{
    ATTRIBUTE_OUTLINE_NORMAL, GenerateOutlineNormalsSettings, OutlineMeshExt,
    OutlineStencil, OutlineVolume, PropagateOutline,
};

use crate::highlight::{
    ALARM, HOVER, Highlight, HighlightStyle, HighlightSystems, Level, Machine,
    SELECTION,
};

// ANCHOR: outline_of
/// The outline a station's highlight asks for: the strongest state wins.
/// Widths are in logical pixels.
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

/// Every station gets an outline, invisible until its highlight asks for
/// one, and a stencil; both propagate to its looks and their parts, which
/// are spawned again whenever the station is dressed anew.
fn prepare_station(add: On<Add<Machine>>, mut commands: Commands) {
    commands.entity(add.entity).insert((
        OutlineVolume::default(),
        OutlineStencil::default(),
        PropagateOutline,
    ));
}

// ANCHOR: outline_normals
/// Outline normals for every mesh below a station: its model's parts, the
/// boxes of a station without a model, and its stack lamp. Stations that
/// share a model share its meshes, so each mesh gets them once.
fn add_outline_normals(
    added: Query<(Entity, &Mesh3d), Added<Mesh3d>>,
    parents: Query<&ChildOf>,
    machines: Query<(), With<Machine>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (entity, Mesh3d(handle)) in &added {
        let below_a_station = parents
            .iter_ancestors(entity)
            .any(|ancestor| machines.contains(ancestor));
        let missing = meshes
            .get(handle)
            .is_some_and(|mesh| !mesh.contains_attribute(ATTRIBUTE_OUTLINE_NORMAL));
        if !(below_a_station && missing) {
            continue;
        }
        if let Some(mut mesh) = meshes.get_mut(handle)
            && let Err(error) = mesh
                .generate_outline_normals(&GenerateOutlineNormalsSettings::default())
        {
            warn!("no outline normals for {entity}: {error}");
        }
    }
}
// ANCHOR_END: outline_normals

/// The outline follows the station's highlight.
fn apply_outlines(
    mut stations: Query<(&Highlight, &mut OutlineVolume), Changed<Highlight>>,
) {
    for (highlight, mut outline) in &mut stations {
        *outline = outline_of(highlight);
    }
}

/// Outlines in place of the hover and selection boxes.
pub struct StationOutlinesPlugin;

impl Plugin for StationOutlinesPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(HighlightStyle::Outlines)
            .add_observer(prepare_station)
            .add_systems(
                Update,
                (add_outline_normals, apply_outlines.in_set(HighlightSystems)),
            );
    }
}
