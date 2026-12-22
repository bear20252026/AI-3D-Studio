// Wireframe 线列表 shader（WGSL）。顶点位置来自主网格管线，线色取材质基础色。

struct CameraUniform {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    view_pos: vec4<f32>,
};

struct MaterialUniform {
    base_color: vec4<f32>,
    params: vec4<f32>,
    emissive: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(1) @binding(0) var<uniform> material: MaterialUniform;

struct VSOut {
    @builtin(position) clip: vec4<f32>,
};

@vertex
fn vs(@location(0) position: vec3<f32>) -> VSOut {
    var out: VSOut;
    out.clip = camera.proj * camera.view * vec4<f32>(position, 1.0);
    return out;
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    let line_color = mix(vec3<f32>(0.15, 0.18, 0.22), material.base_color.rgb, 0.6);
    return vec4<f32>(line_color, material.base_color.a);
}
