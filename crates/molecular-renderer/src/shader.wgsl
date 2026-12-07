//! WGSL raycasted sphere & cylinder impostors + depth-tested 3D lines with fog & slab clipping.

struct CameraUniform {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    fog_color_density: vec4<f32>, // xyz = bg_rgb, w = fog_density (0 disables)
    clip_params: vec4<f32>,       // x = clip_enabled, y = clip_near_z, z = clip_far_z, w = cam_distance
};

@group(0) @binding(0)
var<uniform> cam: CameraUniform;

fn apply_clip_and_fog(hit_view: vec3<f32>, shaded: vec3<f32>) -> vec3<f32> {
    if (cam.clip_params.x > 0.5) {
        if (hit_view.z > cam.clip_params.y || hit_view.z < cam.clip_params.z) {
            discard;
        }
    }
    let density = cam.fog_color_density.w;
    if (density > 0.001) {
        let depth_dist = max(-hit_view.z - cam.clip_params.w * 0.55, 0.0);
        let fog_f = clamp(depth_dist * density * 0.045, 0.0, 0.85);
        return mix(shaded, cam.fog_color_density.xyz, fog_f);
    }
    return shaded;
}

struct SphereIn {
    @location(0) center_radius: vec4<f32>,
    @location(1) color: vec4<f32>,
};

struct SphereOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) view_center: vec3<f32>,
    @location(1) view_pos: vec3<f32>,
    @location(2) radius: f32,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_sphere(@builtin(vertex_index) vid: u32, inst: SphereIn) -> SphereOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>( 1.0, -1.0), vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>( 1.0,  1.0), vec2<f32>(-1.0,  1.0),
    );
    let uv = corners[vid];
    let world_center = vec4<f32>(inst.center_radius.xyz, 1.0);
    let view_center = (cam.view * world_center).xyz;
    let r = inst.center_radius.w;
    let view_pos = view_center + vec3<f32>(uv * r * 1.4, 0.0);

    var out: SphereOut;
    out.clip_pos = cam.proj * vec4<f32>(view_pos, 1.0);
    out.view_center = view_center;
    out.view_pos = view_pos;
    out.radius = r;
    out.color = inst.color;
    return out;
}

struct FragOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_sphere(in: SphereOut) -> FragOut {
    let is_ortho = abs(cam.proj[3][3] - 1.0) < 0.1;
    let ray_dir = select(normalize(in.view_pos), vec3<f32>(0.0, 0.0, -1.0), is_ortho);
    let ortho_origin = vec3<f32>(in.view_pos.xy, in.view_center.z + in.radius * 1.5);
    let persp_shift = max(dot(in.view_center, ray_dir) - in.radius * 1.5, 0.0);
    let ray_origin = select(ray_dir * persp_shift, ortho_origin, is_ortho);
    let oc = ray_origin - in.view_center;
    let b = dot(oc, ray_dir);
    let c = dot(oc, oc) - in.radius * in.radius;
    let disc = b * b - c;
    if (disc < 0.0) { discard; }
    let t = -b - sqrt(disc);
    if (t <= 0.0) { discard; }

    let hit_view = ray_origin + ray_dir * t;
    let normal = normalize(hit_view - in.view_center);
    let key_dir = normalize(vec3<f32>(0.42, 0.72, 0.56));
    let fill_dir = normalize(vec3<f32>(-0.62, -0.25, 0.38));
    let view_dir = select(normalize(-hit_view), vec3<f32>(0.0, 0.0, 1.0), is_ortho);
    let half_vec = normalize(key_dir + view_dir);

    let hemi = mix(0.14, 0.24, normal.y * 0.5 + 0.5);
    let diff = max(dot(normal, key_dir), 0.0) * 0.78 + max(dot(normal, fill_dir), 0.0) * 0.24;
    let spec = pow(max(dot(normal, half_vec), 0.0), 56.0) * 0.48;
    let rim = pow(1.0 - max(dot(normal, view_dir), 0.0), 3.0) * 0.14;
    let shaded = apply_clip_and_fog(hit_view, in.color.rgb * (hemi + diff) + vec3<f32>(spec + rim));
    let clip = cam.proj * vec4<f32>(hit_view, 1.0);

    var out: FragOut;
    out.color = vec4<f32>(shaded, 1.0);
    out.depth = clip.z / clip.w;
    return out;
}

struct CylIn {
    @location(0) start_radius: vec4<f32>,
    @location(1) end_pad: vec4<f32>,
    @location(2) color_a: vec4<f32>,
    @location(3) color_b: vec4<f32>,
};

struct CylOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) view_a: vec3<f32>,
    @location(1) view_b: vec3<f32>,
    @location(2) view_pos: vec3<f32>,
    @location(3) radius: f32,
    @location(4) color_a: vec4<f32>,
    @location(5) color_b: vec4<f32>,
};

@vertex
fn vs_cylinder(@builtin(vertex_index) vid: u32, inst: CylIn) -> CylOut {
    var box_verts = array<vec3<f32>, 36>(
        vec3<f32>(-1.0,-1.0,-1.0), vec3<f32>( 1.0, 1.0,-1.0), vec3<f32>( 1.0,-1.0,-1.0),
        vec3<f32>(-1.0,-1.0,-1.0), vec3<f32>(-1.0, 1.0,-1.0), vec3<f32>( 1.0, 1.0,-1.0),
        vec3<f32>(-1.0,-1.0, 1.0), vec3<f32>( 1.0,-1.0, 1.0), vec3<f32>( 1.0, 1.0, 1.0),
        vec3<f32>(-1.0,-1.0, 1.0), vec3<f32>( 1.0, 1.0, 1.0), vec3<f32>(-1.0, 1.0, 1.0),
        vec3<f32>(-1.0,-1.0,-1.0), vec3<f32>(-1.0,-1.0, 1.0), vec3<f32>(-1.0, 1.0, 1.0),
        vec3<f32>(-1.0,-1.0,-1.0), vec3<f32>(-1.0, 1.0, 1.0), vec3<f32>(-1.0, 1.0,-1.0),
        vec3<f32>( 1.0,-1.0,-1.0), vec3<f32>( 1.0, 1.0, 1.0), vec3<f32>( 1.0,-1.0, 1.0),
        vec3<f32>( 1.0,-1.0,-1.0), vec3<f32>( 1.0, 1.0,-1.0), vec3<f32>( 1.0, 1.0, 1.0),
        vec3<f32>(-1.0,-1.0,-1.0), vec3<f32>( 1.0,-1.0,-1.0), vec3<f32>( 1.0,-1.0, 1.0),
        vec3<f32>(-1.0,-1.0,-1.0), vec3<f32>( 1.0,-1.0, 1.0), vec3<f32>(-1.0,-1.0, 1.0),
        vec3<f32>(-1.0, 1.0,-1.0), vec3<f32>( 1.0, 1.0, 1.0), vec3<f32>( 1.0, 1.0,-1.0),
        vec3<f32>(-1.0, 1.0,-1.0), vec3<f32>(-1.0, 1.0, 1.0), vec3<f32>( 1.0, 1.0, 1.0),
    );
    let lv = box_verts[vid];
    let va = (cam.view * vec4<f32>(inst.start_radius.xyz, 1.0)).xyz;
    let vb = (cam.view * vec4<f32>(inst.end_pad.xyz, 1.0)).xyz;
    let r = inst.start_radius.w;

    let axis = vb - va;
    let len = max(length(axis), 1e-4);
    let dir = axis / len;
    var up = vec3<f32>(0.0, 1.0, 0.0);
    if (abs(dot(dir, up)) > 0.95) { up = vec3<f32>(1.0, 0.0, 0.0); }
    let right = normalize(cross(dir, up));
    let ortho_up = cross(right, dir);

    let mid = 0.5 * (va + vb);
    let view_pos = mid + dir * (lv.z * (len * 0.5 + r * 1.15)) + right * (lv.x * r * 1.35) + ortho_up * (lv.y * r * 1.35);

    var out: CylOut;
    out.clip_pos = cam.proj * vec4<f32>(view_pos, 1.0);
    out.view_a = va;
    out.view_b = vb;
    out.view_pos = view_pos;
    out.radius = r;
    out.color_a = inst.color_a;
    out.color_b = inst.color_b;
    return out;
}

@fragment
fn fs_cylinder(in: CylOut) -> FragOut {
    let is_ortho = abs(cam.proj[3][3] - 1.0) < 0.1;
    let ray_dir = select(normalize(in.view_pos), vec3<f32>(0.0, 0.0, -1.0), is_ortho);
    let ba = in.view_b - in.view_a;
    let baba = dot(ba, ba);
    if (baba < 1e-8) { discard; }
    let len = sqrt(baba);
    let u = ba / len;

    // Shift ray origin close to the cylinder midpoint to eliminate f32 cancellation in ortho & far zoom.
    let mid = 0.5 * (in.view_a + in.view_b);
    let half_bound = len * 0.5 + in.radius * 2.0;
    let ortho_origin = vec3<f32>(in.view_pos.xy, mid.z + half_bound);
    let persp_shift = max(dot(mid, ray_dir) - half_bound, 0.0);
    let ray_origin = select(ray_dir * persp_shift, ortho_origin, is_ortho);

    let oc = ray_origin - in.view_a;
    let du = dot(ray_dir, u);
    let ou = dot(oc, u);
    let a = max(1.0 - du * du, 0.0);
    let b_h = dot(oc, ray_dir) - ou * du;
    let c = dot(oc, oc) - ou * ou - in.radius * in.radius;

    var t: f32 = 0.0;
    var y: f32 = 0.0;
    if (a > 1e-6) {
        let disc = b_h * b_h - a * c;
        if (disc < 0.0) { discard; }
        t = (-b_h - sqrt(disc)) / a;
        if (t <= 0.0) { discard; }
        y = ou + t * du;
        if (y < 0.0 || y > len) { discard; }
    } else {
        discard;
    }

    let hit_view = ray_origin + ray_dir * t;
    let proj_axis = in.view_a + u * y;
    let normal = normalize(hit_view - proj_axis);

    let base_color = select(in.color_b.rgb, in.color_a.rgb, y < len * 0.5);
    let key_dir = normalize(vec3<f32>(0.42, 0.72, 0.56));
    let fill_dir = normalize(vec3<f32>(-0.62, -0.25, 0.38));
    let view_dir = select(normalize(-hit_view), vec3<f32>(0.0, 0.0, 1.0), is_ortho);
    let half_vec = normalize(key_dir + view_dir);
    let hemi = mix(0.16, 0.24, normal.y * 0.5 + 0.5);
    let diff = max(dot(normal, key_dir), 0.0) * 0.78 + max(dot(normal, fill_dir), 0.0) * 0.22;
    let spec = pow(max(dot(normal, half_vec), 0.0), 40.0) * 0.36;
    let rim = pow(1.0 - max(dot(normal, view_dir), 0.0), 3.0) * 0.12;
    let shaded = apply_clip_and_fog(hit_view, base_color * (hemi + diff) + vec3<f32>(spec + rim));

    let clip = cam.proj * vec4<f32>(hit_view, 1.0);
    var out: FragOut;
    out.color = vec4<f32>(shaded, 1.0);
    out.depth = clip.z / clip.w;
    return out;
}

struct LineIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(in: LineIn) -> LineOut {
    var out: LineOut;
    let view_p = cam.view * vec4<f32>(in.position, 1.0);
    out.clip_pos = cam.proj * view_p;
    out.color = in.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}

struct SurfaceIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct SurfaceOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) view_pos: vec3<f32>,
    @location(1) view_normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_surface(in: SurfaceIn) -> SurfaceOut {
    var out: SurfaceOut;
    let view_p = cam.view * vec4<f32>(in.position, 1.0);
    out.clip_pos = cam.proj * view_p;
    out.view_pos = view_p.xyz;
    out.view_normal = (cam.view * vec4<f32>(in.normal, 0.0)).xyz;
    out.color = in.color;
    return out;
}

@fragment
fn fs_surface(in: SurfaceOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    var normal = normalize(in.view_normal);
    if (!is_front) {
        normal = -normal;
    }
    let key_dir = normalize(vec3<f32>(0.45, 0.70, 0.55));
    let fill_dir = normalize(vec3<f32>(-0.6, -0.25, 0.4));
    let view_dir = normalize(-in.view_pos);
    let half_vec = normalize(key_dir + view_dir);

    let diff = max(dot(normal, key_dir), 0.0) * 0.74 + max(dot(normal, fill_dir), 0.0) * 0.24;
    let spec = pow(max(dot(normal, half_vec), 0.0), 40.0) * 0.28;
    let lit = in.color.rgb * (0.20 + diff) + vec3<f32>(spec);
    let shaded = apply_clip_and_fog(in.view_pos, lit);
    return vec4<f32>(shaded, in.color.a);
}
