//! Native spatial queries: wall margin, containment and ray sweeps against the
//! figure's triangles through a bounding-volume hierarchy on every CPU core
//! (`rayon`). With the `parry3d` feature, `parry3d_nearest_hit` uses parry3d's
//! `TriMesh` Qbvh instead of the built-in tree.

use crate::mesh::{Model, V3};

/// Distance from `p` to the figure's outer skin (negative = outside the figure).
/// The same multi-ray wall-margin test the joint containment uses; `radius` bounds
/// the search box around `p`.
#[allow(dead_code)] // public API: the seam-aware variant in contain.rs drives the live checks
pub fn wall_margin(model: &Model, p: V3, radius: f32) -> f32 {
    crate::contain::Patch::around(model, p, radius).clearance(p)
}

/// Minimum wall margin for every point, in parallel — the containment scan used for
/// joints and cut previews.
#[allow(dead_code)] // public API (parallel wall-margin sweep)
pub fn wall_margins(model: &Model, points: &[V3], radius: f32) -> Vec<f32> {
    use rayon::prelude::*;
    points.par_iter().map(|&p| wall_margin(model, p, radius)).collect()
}

/// How far the solid reaches from `p` along `d` before the outer skin.
#[allow(dead_code)] // public API (socket depth / limb reach query)
pub fn exit_along(model: &Model, p: V3, d: V3, radius: f32) -> Option<f32> {
    crate::contain::Patch::around(model, p, radius).exit_along(p, d)
}

/// parry3d path (optional): build a parry3d `TriMesh` from one part and cast a ray.
/// Compile-check with `cargo build --features parry3d`.
#[cfg(feature = "parry3d")]
#[allow(dead_code)] // public API: parry3d ray-cast alternative to the built-in BVH
pub fn parry3d_nearest_hit(part: &crate::mesh::Part, origin: V3, dir: V3) -> Option<f32> {
    use parry3d::math::{Isometry, Point, Vector};
    use parry3d::query::{Ray, RayCast};
    use parry3d::shape::TriMesh;
    let verts: Vec<Point<f32>> = part.positions.iter().map(|p| Point::new(p[0], p[1], p[2])).collect();
    let tris: Vec<[u32; 3]> = part.tris.clone();
    let mesh = TriMesh::new(verts, tris);
    let ray = Ray::new(Point::new(origin[0], origin[1], origin[2]), Vector::new(dir[0], dir[1], dir[2]));
    mesh.cast_ray(&Isometry::identity(), &ray, f32::MAX, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::*;

    #[test]
    fn wall_margin_matches_the_cylinder() {
        let part = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 10.0, 10.0, 48);
        let model = Model { name: "t".into(), parts: vec![part] };
        let c = wall_margin(&model, [0.0, 20.0, 0.0], 40.0);
        assert!((c - 10.0).abs() < 0.5, "centre sees the 10 mm wall: {c}");
        assert!(wall_margin(&model, [12.0, 20.0, 0.0], 40.0) < 0.0, "outside is negative");
        let ms = wall_margins(&model, &[[0.0, 20.0, 0.0], [12.0, 20.0, 0.0]], 40.0);
        assert!((ms[0] - 10.0).abs() < 0.5 && ms[1] < 0.0);
    }
}
