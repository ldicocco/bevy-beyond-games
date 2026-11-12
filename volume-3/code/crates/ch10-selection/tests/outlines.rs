//! Outlines: what each highlight asks for, how the outline follows the
//! machine's state, and what generated outline normals do to a CAD mesh.

use std::collections::{HashMap, HashSet};

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy_mod_outline::{
    ATTRIBUTE_OUTLINE_NORMAL, GenerateOutlineNormalsSettings, OutlineMeshExt,
    OutlineStencil, OutlineVolume, PropagateOutline,
};
use ch10_selection::channels::{ALARM, HOVER, SELECTION};
use ch10_selection::models::housing;
use ch10_selection::outlines::outline_of;
use ch10_selection::{
    Alarm, Highlight, HighlightPlugin, HoverStyle, Machine, OutlinesPlugin, Selected,
};

fn alarm(acknowledged: bool) -> Alarm {
    Alarm {
        text: "spindle overload".into(),
        acknowledged,
    }
}

#[test]
fn one_outline_shows_the_strongest_state() {
    let outline = |hovered, selected, alarm: Option<Alarm>| {
        let o = outline_of(&Highlight::of(hovered, selected, alarm.as_ref()));
        o.visible.then_some((o.width, o.colour))
    };
    assert_eq!(outline(false, false, None), None);
    assert_eq!(outline(true, false, None), Some((2.0, HOVER)));
    assert_eq!(outline(true, true, None), Some((4.0, SELECTION)));
    assert_eq!(outline(false, true, Some(alarm(false))), Some((5.0, ALARM)));
    // An acknowledged alarm keeps its marker but not the outline.
    assert_eq!(
        outline(false, true, Some(alarm(true))),
        Some((4.0, SELECTION))
    );
    assert_eq!(outline(false, false, Some(alarm(true))), None);
}

// ANCHOR: follow_test
/// The outline is set on the machine, with a stencil and propagation, and
/// follows its highlight when outlines are the chosen style. No GPU: the
/// test runs without `OutlinePlugin`, which only draws what these say.
#[test]
fn the_outline_follows_the_selection() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HighlightPlugin, OutlinesPlugin))
        .insert_resource(HoverStyle::Outline);
    let machine = app.world_mut().spawn(Machine).id();
    app.update();
    let entity = app.world().entity(machine);
    assert!(entity.contains::<OutlineStencil>());
    assert!(entity.contains::<PropagateOutline>());
    let visible = |app: &mut App| {
        app.update();
        app.world().get::<OutlineVolume>(machine).unwrap().visible
    };
    assert!(!visible(&mut app));
    app.world_mut().entity_mut(machine).insert(Selected);
    assert!(visible(&mut app));
    app.world_mut().entity_mut(machine).remove::<Selected>();
    assert!(!visible(&mut app));
    // Another style takes the outline away, even from a selection.
    app.world_mut().entity_mut(machine).insert(Selected);
    app.world_mut().insert_resource(HoverStyle::Frame);
    assert!(!visible(&mut app));
}
// ANCHOR_END: follow_test

fn vec3s(
    mesh: &Mesh,
    attribute: impl Into<bevy::mesh::MeshVertexAttributeId>,
) -> Vec<[f32; 3]> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        _ => panic!("no such attribute"),
    }
}

/// For each position: how many different vectors its vertices carry.
fn directions_per_position(positions: &[[f32; 3]], vectors: &[[f32; 3]]) -> usize {
    let mut at: HashMap<[u32; 3], HashSet<[u32; 3]>> = HashMap::new();
    for (p, v) in positions.iter().zip(vectors) {
        at.entry(p.map(f32::to_bits))
            .or_default()
            .insert(v.map(f32::to_bits));
    }
    at.values().map(HashSet::len).max().unwrap_or(0)
}

// ANCHOR: normals_test
/// Chapter 7's housing keeps its edges sharp: a corner is one vertex per
/// face, with that face's normal. The generated outline normals give all
/// the vertices of a position one direction, so they move together.
#[test]
fn outline_normals_join_the_vertices_of_a_corner() {
    let mesh = housing(1).mesh;
    let positions = vec3s(&mesh, Mesh::ATTRIBUTE_POSITION);
    let normals = vec3s(&mesh, Mesh::ATTRIBUTE_NORMAL);
    assert_eq!(directions_per_position(&positions, &normals), 3);

    let mesh = mesh
        .with_generated_outline_normals(&GenerateOutlineNormalsSettings::default())
        .unwrap();
    let outline = vec3s(&mesh, ATTRIBUTE_OUTLINE_NORMAL);
    assert_eq!(directions_per_position(&positions, &outline), 1);
    // The base's front left corner, at the origin: its outline normal
    // points out of all three faces, left, down and to the front.
    let corner = positions.iter().position(|p| *p == [0.0; 3]).unwrap();
    let n = Vec3::from(outline[corner]);
    assert!(n.x < 0.0 && n.y < 0.0 && n.z > 0.0, "{n}");
}
// ANCHOR_END: normals_test
