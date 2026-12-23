//! studio-render 无头离屏集成测试。
//!
//! 有 adapter 时：对四种 shading 模式各渲染一帧占位立方体，校验尺寸与画面非纯色；
//! 无 adapter 时：明确记录“NoAdapter”，跳过 GPU 渲染断言（CPU 侧逻辑由
//! 单元测试覆盖），不伪造渲染成功。

use studio_render::{PbrMaterial, RenderError, RenderMesh, Renderer, SceneRenderData, ShadingMode};

fn placeholder_scene(mode: ShadingMode, msaa: u32) -> SceneRenderData {
    let mut mesh = RenderMesh::unit_cube("test-cube", PbrMaterial::default());
    // 给一半顶点压上碰撞压力，便于热力图色带出现。
    for (i, v) in mesh.vertices.iter_mut().enumerate() {
        v.heat = if i % 2 == 0 { 0.8 } else { 0.15 };
    }
    let mut scene = SceneRenderData::default();
    scene.meshes.push(mesh);
    scene.mode = mode;
    scene.msaa_samples = msaa;
    scene.camera.target = [0.0, 0.0, 0.0];
    scene.camera.position = [2.2, 1.6, 2.6];
    scene
}

#[test]
fn probe_reports_adapter_or_clear_no_adapter() {
    match Renderer::probe_headless() {
        Ok(info) => {
            eprintln!("adapter 可用: {info:?}");
            assert!(!info.name.is_empty());
        }
        Err(RenderError::NoAdapter { .. }) => {
            eprintln!("环境无可用 adapter（CPU-only），跳过 GPU 探测断言")
        }
        Err(e) => panic!("非预期渲染错误: {e}"),
    }
}

#[test]
fn headless_renders_each_mode_when_adapter_available() {
    let mut renderer = match Renderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter { .. }) => {
            eprintln!("无 adapter：跳过 GPU 离屏渲染断言");
            return;
        }
        Err(e) => panic!("非预期渲染错误: {e}"),
    };

    for mode in ShadingMode::all() {
        let scene = placeholder_scene(*mode, 1);
        let img = renderer
            .render_scene(&scene, 64, 64)
            .expect("有 adapter 时应渲染成功");
        assert_eq!(img.width(), 64, "模式 {mode:?} 宽度不符");
        assert_eq!(img.height(), 64, "模式 {mode:?} 高度不符");
        let pixels: Vec<_> = img.pixels().collect();
        let first = pixels[0];
        assert!(
            pixels.iter().any(|p| *p != first),
            "模式 {mode:?} 输出不应是纯色空帧"
        );
    }
}

#[test]
fn headless_renders_msaa_target_when_adapter_available() {
    let mut renderer = match Renderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter { .. }) => return,
        Err(e) => panic!("非预期渲染错误: {e}"),
    };
    let scene = placeholder_scene(ShadingMode::StudioPbr, 4);
    let img = renderer
        .render_scene(&scene, 48, 48)
        .expect("MSAA 场景应渲染成功");
    assert_eq!((img.width(), img.height()), (48, 48));
}
