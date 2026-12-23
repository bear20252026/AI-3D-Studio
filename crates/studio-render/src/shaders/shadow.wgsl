// Shadow map 深度 Pass：从主光正交相机渲染场景深度到 Depth32Float 贴图。
// 本管线只运行顶点阶段，片元深度由光栅化写入；主 Pass 用比较采样器做 PCF。

struct ShadowCameraUniform {
    light_vp: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> light: ShadowCameraUniform;

@vertex
fn vs(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return light.light_vp * vec4<f32>(position, 1.0);
}
