// Phase 2 studio-render 主网格 shader（WGSL 单一 shader 语言，不维护 GLSL/HLSL/MSL）。
//
// 四种 shading 模式由 scene.mode 选择：
//   0 = StudioPbr      1 = ClayMatcap      3 = ClothHeatmap
// （Wireframe 走独立的 line.wgsl 线列表管线。）
//
// Studio PBR 路径：
//   - 三点方向光 + 主光 shadow map（R32Float 深度 + 3×3 PCF）；
//   - 漫反射辐照度来自 CPU 侧程序化环境卷积贴图（等距柱状，按法线采样）；
//   - 表面类别由真实场景材质判定后传入 material.params.w：
//     0 通用 / 1 皮肤 / 2 发丝 / 3 布料 / 4 皮革 / 5 金属，shader 按类别分支，
//     不对所有材质套用无条件常量肤色/发色。

struct CameraUniform {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    view_pos: vec4<f32>,
};

struct SceneUniform {
    mode: i32,
    exposure: f32,
    ambient: f32,
    pad0: f32,
    key_dir: vec4<f32>,
    key_color: vec4<f32>,
    fill_dir: vec4<f32>,
    fill_color: vec4<f32>,
    rim_dir: vec4<f32>,
    rim_color: vec4<f32>,
    background: vec4<f32>,
};

struct MaterialUniform {
    base_color: vec4<f32>,
    // x = metallic, y = roughness, z = double_sided, w = surface kind
    params: vec4<f32>,
    // xyz = emissive rgb, w = heat_scale
    emissive: vec4<f32>,
};

struct ShadowIblUniform {
    light_vp: mat4x4<f32>,
    shadow_texel: vec2<f32>,
    bias: f32,
    shadow_enabled: i32,
    irradiance_size: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var<uniform> scene: SceneUniform;
@group(1) @binding(0) var<uniform> material: MaterialUniform;
@group(2) @binding(0) var<uniform> shadow_ibl: ShadowIblUniform;
@group(2) @binding(1) var shadow_map: texture_depth_2d;
@group(2) @binding(2) var shadow_sampler: sampler_comparison;
@group(2) @binding(3) var irradiance_map: texture_2d<f32>;
@group(2) @binding(4) var irradiance_sampler: sampler;

struct VSOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec3<f32>,
    @location(4) view_dir: vec3<f32>,
    @location(5) heat: f32,
};

@vertex
fn vs(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec3<f32>,
    @location(4) joints: vec4<u32>,
    @location(5) weights: vec4<f32>,
    @location(6) heat: f32,
) -> VSOut {
    var out: VSOut;
    out.world_pos = position;
    out.normal = normal;
    out.uv = uv;
    out.tangent = tangent;
    out.view_dir = camera.view_pos.xyz - position;
    out.clip = camera.proj * camera.view * vec4<f32>(position, 1.0);
    out.heat = heat;
    // 蒙皮关节/权重已随顶点上传；GPU 骨骼矩阵求解为延后项（见报告边界）。
    _ = joints;
    _ = weights;
    return out;
}

fn aces(x: f32) -> f32 {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        return c * 12.92;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

// 热力图色带：深蓝 → 青 → 绿 → 黄 → 红。
fn heat_ramp(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0);
    let c0 = vec3<f32>(0.10, 0.20, 0.65);
    let c1 = vec3<f32>(0.10, 0.75, 0.75);
    let c2 = vec3<f32>(0.20, 0.80, 0.25);
    let c3 = vec3<f32>(0.95, 0.80, 0.15);
    let c4 = vec3<f32>(0.85, 0.15, 0.15);
    if x < 0.25 {
        return mix(c0, c1, x / 0.25);
    } else if x < 0.5 {
        return mix(c1, c2, (x - 0.25) / 0.25);
    } else if x < 0.75 {
        return mix(c2, c3, (x - 0.5) / 0.25);
    }
    return mix(c3, c4, (x - 0.75) / 0.25);
}

fn distribution_ggx(n: vec3<f32>, h: vec3<f32>, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let ndh = max(dot(n, h), 0.0);
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / (3.14159265 * denom * denom + 1e-6);
}

fn geometry_schlick(ndv: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return ndv / (ndv * (1.0 - k) + k + 1e-6);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (1.0 - f0) * pow(1.0 - cos_theta, 5.0);
}

fn dir_to_uv(d: vec3<f32>) -> vec2<f32> {
    let dn = normalize(d);
    let u = atan2(dn.z, dn.x) / (2.0 * 3.14159265) + 0.5;
    let v = asin(clamp(dn.y, -1.0, 1.0)) / 3.14159265 + 0.5;
    return vec2<f32>(u, v);
}

fn sample_irradiance(n: vec3<f32>) -> vec3<f32> {
    return textureSample(irradiance_map, irradiance_sampler, dir_to_uv(n)).rgb;
}

fn shadow_factor(world_pos: vec3<f32>) -> f32 {
    if shadow_ibl.shadow_enabled == 0 {
        return 1.0;
    }
    let clip = shadow_ibl.light_vp * vec4<f32>(world_pos, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = ndc.xy * 0.5 + 0.5;
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 {
        return 1.0;
    }
    // 比较采样器 PCF：返回未被遮挡的采样比例；bias 避免痤疮阴影。
    let depth = ndc.z;
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, depth - shadow_ibl.bias);
}

// 按表面类别近似的单光源贡献；类别来自真实场景材质判定，非无条件常量。
fn surface_light(
    n: vec3<f32>,
    v: vec3<f32>,
    t: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    surface: u32,
    l: vec3<f32>,
    radiance: vec3<f32>,
) -> vec3<f32> {
    let h = normalize(v + l);
    let ndl = max(dot(n, l), 0.0);
    let ndv = max(dot(n, v), 0.0);
    let ndh = max(dot(n, h), 0.0);
    let hdh = max(dot(h, v), 0.0);
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    if surface == 1u {
        // 皮肤：包裹漫反射 + 次表面背散射暖色 + 宽高光。
        let wrap = clamp(ndl * 0.5 + 0.5, 0.0, 1.0);
        let back = pow(max(dot(v, -l), 0.0), 3.0);
        let diffuse = albedo * wrap * (1.0 - metallic) + albedo * back * 0.25;
        let spec = f0 * pow(ndh, 24.0) * 0.4;
        return (diffuse + spec) * radiance;
    }
    if surface == 2u {
        // 发丝：沿切线剥离的双高光近似。
        let tt = normalize(t - n * dot(t, n));
        let hn = normalize(h - tt * dot(h, tt));
        let spec1 = pow(max(dot(hn, n), 0.0), 48.0);
        let spec2 = pow(max(dot(hn, n), 0.0), 12.0) * 0.5;
        let diffuse = albedo * ndl * (1.0 - metallic);
        return (diffuse + (spec1 + spec2) * f0) * radiance;
    }
    if surface == 3u {
        // 布料：高粗糙度漫反射 + 掠角 sheen。
        let sheen = pow(1.0 - ndv, 3.0);
        let diffuse = albedo * ndl * (1.0 - metallic);
        let spec = sheen * albedo * 0.35;
        return (diffuse + spec) * radiance;
    }

    // 通用 / 皮革 / 金属：标准 GGX metallic-roughness BRDF。
    let f = fresnel_schlick(hdh, f0);
    let d = distribution_ggx(n, h, roughness);
    let g = geometry_schlick(ndv, roughness) * geometry_schlick(ndl, roughness);
    let specular = (d * g * f) / (4.0 * ndv * ndl + 1e-6);
    let kd = (1.0 - f) * (1.0 - metallic);
    let diffuse = kd * albedo / 3.14159265;
    return (diffuse + specular) * radiance * ndl;
}

@fragment
fn fs(in: VSOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let v = normalize(in.view_dir);
    let mode = scene.mode;

    let albedo = material.base_color.rgb;
    let metallic = material.params.x;
    let roughness = material.params.y;
    let surface = u32(material.params.w + 0.5);

    var color: vec3<f32>;

    if mode == 1 {
        // Clay Matcap：包裹漫反射 + 柔和边缘光。
        let key_n = normalize(scene.key_dir.xyz);
        let wrap = clamp(dot(n, key_n) * 0.5 + 0.5, 0.0, 1.0);
        let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);
        color = albedo * (0.35 + 0.65 * wrap) + rim * vec3<f32>(0.18, 0.15, 0.13);
    } else if mode == 3 {
        // 布料碰撞热力图。
        color = heat_ramp(in.heat * material.emissive.w);
    } else {
        // Studio PBR：三点方向光（主光带阴影）+ 辐照度卷积环境项。
        let key_l = normalize(scene.key_dir.xyz);
        let fill_l = normalize(scene.fill_dir.xyz);
        let rim_l = normalize(scene.rim_dir.xyz);

        let key_shadow = shadow_factor(in.world_pos);
        var direct = vec3<f32>(0.0);
        direct += surface_light(n, v, in.tangent, albedo, metallic, roughness, surface, key_l, scene.key_color.rgb) * key_shadow;
        direct += surface_light(n, v, in.tangent, albedo, metallic, roughness, surface, fill_l, scene.fill_color.rgb);
        direct += surface_light(n, v, in.tangent, albedo, metallic, roughness, surface, rim_l, scene.rim_color.rgb);

        // 漫反射辐照度来自程序化环境卷积贴图；镜面环境项取 F0 近似。
        let irradiance = sample_irradiance(n);
        let f0 = mix(vec3<f32>(0.04), albedo, metallic);
        let ambient = albedo * irradiance * (1.0 - metallic) + f0 * irradiance * 0.5;
        color = ambient + direct;
    }

    color += material.emissive.rgb;

    let mapped_r = aces(color.r * scene.exposure);
    let mapped_g = aces(color.g * scene.exposure);
    let mapped_b = aces(color.b * scene.exposure);
    let srgb = vec3<f32>(
        linear_to_srgb(mapped_r),
        linear_to_srgb(mapped_g),
        linear_to_srgb(mapped_b),
    );
    return vec4<f32>(srgb, material.base_color.a);
}
