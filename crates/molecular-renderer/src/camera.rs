//! Arcball orbit/pan/zoom camera for 3D molecular viewports.

use glam::{Mat4, Quat, Vec3, Vec4};

#[derive(Debug, Clone)]
pub struct ArcballCamera {
    pub target: Vec3,
    pub distance: f32,
    pub orientation: Quat,
    pub fov_y_rad: f32,
    pub perspective: bool,
}

impl Default for ArcballCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            distance: 10.0,
            orientation: Self::isometric_orientation(),
            fov_y_rad: 45.0_f32.to_radians(),
            perspective: false,
        }
    }
}

impl ArcballCamera {
    #[must_use]
    pub fn isometric_orientation() -> Quat {
        // Classic 3-axis CAD isometric orientation: 45 deg yaw, ~35.264 deg pitch down
        let yaw = Quat::from_axis_angle(Vec3::Y, 45.0_f32.to_radians());
        let pitch = Quat::from_axis_angle(Vec3::X, -35.264_f32.to_radians());
        (yaw * pitch).normalize()
    }

    pub fn set_isometric(&mut self) {
        self.orientation = Self::isometric_orientation();
        self.perspective = false;
    }

    pub fn snap_xy(&mut self) {
        self.orientation = Quat::IDENTITY;
    }

    pub fn snap_xz(&mut self) {
        self.orientation = Quat::from_axis_angle(Vec3::X, -std::f32::consts::FRAC_PI_2);
    }

    pub fn snap_yz(&mut self) {
        self.orientation = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2);
    }

    pub fn fit_bounds(&mut self, center: Vec3, radius: f32) {
        self.target = center;
        self.distance = (radius.max(1.0) * 2.6).clamp(3.0, 500.0);
    }

    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        let yaw = Quat::from_axis_angle(Vec3::Y, -delta_x * 0.008);
        let pitch = Quat::from_axis_angle(Vec3::X, -delta_y * 0.008);
        self.orientation = (self.orientation * yaw * pitch).normalize();
    }

    pub fn pan(&mut self, delta_x: f32, delta_y: f32, viewport_height: f32) {
        let scale = (self.distance * (self.fov_y_rad * 0.5).tan() * 2.0) / viewport_height.max(1.0);
        let right = self.orientation * Vec3::X;
        let up = self.orientation * Vec3::Y;
        self.target -= right * (delta_x * scale);
        self.target += up * (delta_y * scale);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(1.2, 1000.0);
    }

    #[must_use]
    pub fn eye(&self) -> Vec3 {
        self.target + (self.orientation * Vec3::Z) * self.distance
    }

    #[must_use]
    pub fn view_matrix(&self) -> Mat4 {
        let eye = self.eye();
        let up = self.orientation * Vec3::Y;
        glam::camera::rh::view::look_at_mat4(eye, self.target, up)
    }

    #[must_use]
    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.01);
        if self.perspective {
            glam::camera::rh::proj::directx::perspective(self.fov_y_rad, aspect, 0.1, 1000.0)
        } else {
            let half_h = self.distance * (self.fov_y_rad * 0.5).tan();
            let half_w = half_h * aspect;
            glam::camera::rh::proj::directx::orthographic(
                -half_w, half_w, -half_h, half_h, -500.0, 500.0,
            )
        }
    }

    /// Precomputes the combined projection * view matrix for batch screen projection.
    #[must_use]
    pub fn view_proj_matrix(&self, viewport_rect: egui::Rect) -> Mat4 {
        let aspect = (viewport_rect.width() / viewport_rect.height().max(1.0)).max(0.01);
        self.proj_matrix(aspect) * self.view_matrix()
    }

    /// Projects a 3D world point using a precomputed `view_proj_matrix`.
    #[must_use]
    #[inline]
    pub fn project_point_with_vp(
        vp: &Mat4,
        world: Vec3,
        viewport_rect: egui::Rect,
    ) -> Option<egui::Pos2> {
        let clip = *vp * Vec4::new(world.x, world.y, world.z, 1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.z < 0.0 || ndc.z > 1.0 {
            return None;
        }
        let x = viewport_rect.left() + (ndc.x * 0.5 + 0.5) * viewport_rect.width();
        let y = viewport_rect.top() + (0.5 - ndc.y * 0.5) * viewport_rect.height();
        Some(egui::pos2(x, y))
    }

    /// Projects a 3D world point onto 2D viewport screen coordinates.
    #[must_use]
    pub fn project_to_screen(&self, world: Vec3, viewport_rect: egui::Rect) -> Option<egui::Pos2> {
        let vp = self.view_proj_matrix(viewport_rect);
        Self::project_point_with_vp(&vp, world, viewport_rect)
    }
}
