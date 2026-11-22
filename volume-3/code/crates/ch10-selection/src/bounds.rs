//! The box around a machine made of parts, in the machine's own space, and
//! where that box lands on the screen.

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;
use bevy::shape::Aabb3d;

// ANCHOR: union
/// The union of the parts' boxes, in the machine's space. Each part's
/// `Aabb` is in its mesh's own space; `to_machine` takes that space into the
/// machine's. Transforming the eight corners keeps the result a box around
/// the part even when the part is rotated inside the machine.
pub fn union_of_parts(
    parts: impl IntoIterator<Item = (Affine3A, Aabb)>,
) -> Option<Aabb3d> {
    let mut union: Option<(Vec3, Vec3)> = None;
    for (to_machine, aabb) in parts {
        let (center, half) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for corner in corners(center - half, center + half) {
            let p = to_machine.transform_point3(corner);
            union = Some(match union {
                None => (p, p),
                Some((min, max)) => (min.min(p), max.max(p)),
            });
        }
    }
    union.map(|(min, max)| Aabb3d::new((min + max) / 2.0, (max - min) / 2.0))
}

/// The box around a machine's descendants that have a mesh box. `None`
/// until they exist and Bevy has computed their `Aabb`, which it does in
/// `PostUpdate` of the frame they appear in.
pub fn machine_bounds(
    machine: Entity,
    machine_transform: &GlobalTransform,
    children: &Query<&Children>,
    parts: &Query<(&GlobalTransform, &Aabb)>,
) -> Option<Aabb3d> {
    let to_machine = machine_transform.affine().inverse();
    union_of_parts(
        children
            .iter_descendants(machine)
            .filter_map(|part| parts.get(part).ok())
            .map(|(transform, aabb)| (to_machine * transform.affine(), *aabb)),
    )
}
// ANCHOR_END: union

/// The eight corners of the box from `min` to `max`.
pub fn corners(min: Vec3, max: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ]
}

// ANCHOR: screen_rect
/// The rectangle a machine's box covers on the screen: the eight corners,
/// projected, and the rectangle around them. `None` if a corner is behind
/// the camera, where a projection means nothing.
pub fn screen_rect(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    machine_transform: &GlobalTransform,
    bounds: Aabb3d,
) -> Option<Rect> {
    let (min, max) = (Vec3::from(bounds.min), Vec3::from(bounds.max));
    let mut rect: Option<Rect> = None;
    for corner in corners(min, max) {
        let world = machine_transform.transform_point(corner);
        let point = camera.world_to_viewport(camera_transform, world).ok()?;
        rect = Some(match rect {
            None => Rect::from_corners(point, point),
            Some(r) => r.union_point(point),
        });
    }
    rect
}
// ANCHOR_END: screen_rect
