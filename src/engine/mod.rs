//! ActionCraft's in-process geometry engine.
//!
//! Cuts, manifold checks and wall-margin scans run here, in memory, on every CPU
//! core (`rayon`) — no Blender cold boot, no temporary files between clicks.
//! Blender stays an optional fallback / export helper (`crate::blender`).

pub mod boolean;
pub mod joints;
pub mod stances;
pub mod spatial;

/// The boolean engine compiled into this build.
pub fn backend() -> &'static str {
    if cfg!(feature = "manifold") {
        "Manifold CSG"
    } else {
        "Native in-process"
    }
}

/// The spatial index compiled into this build.
pub fn spatial_backend() -> &'static str {
    if cfg!(feature = "parry3d") {
        "parry3d BVH"
    } else {
        "BVH"
    }
}

/// One-line engine badge for the status bar, e.g. `Native in-process + BVH + rayon`.
pub fn engine_badge() -> String {
    format!("{} + {} + rayon", backend(), spatial_backend())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::*;

    #[test]
    fn native_plane_cut_is_watertight() {
        let part = make_cylinder([0.0, 0.0, 0.0], [0.0, 40.0, 0.0], 10.0, 10.0, 48);
        let (a, b) = boolean::plane_cut(&part, [0.0, 20.0, 0.0], [0.0, 1.0, 0.0]).expect("cut");
        assert!(!a.tris.is_empty() && !b.tris.is_empty());
        assert!(a.tris.len() + b.tris.len() >= part.tris.len(), "cut keeps every triangle plus the cap");
        assert!(boolean::is_watertight(&a), "first half must stay watertight");
        assert!(boolean::is_watertight(&b), "second half must stay watertight");
    }

    #[test]
    fn badge_names_the_engine_and_threading() {
        let b = engine_badge();
        assert!(b.contains("rayon"));
        assert!(b.contains("in-process") || b.contains("Manifold"));
    }
}
