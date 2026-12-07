//! `wgpu` molecular visualization pipeline with raycasted sphere & cylinder impostors,
//! multi-order bonds, PBC/vector lines, slab clipping, and depth fog.

pub mod camera;
pub mod scene;
pub mod wgpu_pass;

pub use camera::ArcballCamera;
pub use scene::{
    CylinderInstance, LineVertex, RenderScene, SphereInstance, SurfaceDisplayMode, SurfaceRenderMesh,
    SurfaceVertex, next_scene_id, pick_atom,
};
pub use wgpu_pass::{MoleculeRenderCallback, MoleculeRendererResources};
