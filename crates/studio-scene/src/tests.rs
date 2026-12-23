//! `studio-scene` 集成测试：真实归档只读、glb 往返、USD 解析、缓存校验、进度单调性。

use std::path::PathBuf;

use crate::model::*;
use crate::{export_glb, load_glb, load_humanoit, load_usd, CacheOptions, SceneError};

fn lilia_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../output/Lilia-Contact.humanoit")
}

fn no_progress() -> impl FnMut(LoadProgress) {
    |_| {}
}

#[test]
fn humanoit_real_archive_readonly_and_maps_geometry() {
    let path = lilia_path();
    let before = std::fs::read(&path).unwrap();
    let before_sha = sha256_hex(&before);

    let opts = CacheOptions {
        enabled: false,
        ..Default::default()
    };
    let mut percents = Vec::new();
    let doc = load_humanoit(&path, &opts, &mut |p: LoadProgress| {
        percents.push(p.percent)
    })
    .unwrap();

    assert_eq!(doc.mesh_count(), 156);
    assert_eq!(doc.materials.len(), 24);
    assert_eq!(doc.attachments.len(), 5);
    assert_eq!(doc.vertex_count(), 196_920);
    assert_eq!(doc.triangle_count(), 358_398);

    let c = &doc.contract;
    assert!(!c.skeleton_embedded);
    assert!(!c.skin_weights_embedded);
    assert!(!c.morph_targets_embedded);
    assert!(!c.normals_embedded);
    assert!(!c.uvs_embedded);
    assert!(!c.textures_embedded);
    assert!(!c.writable_back);
    assert!(c
        .unsupported
        .contains(&"runtime skeleton / bind pose".to_string()));

    // 只读校验：前后字节与哈希必须一致。
    let after = std::fs::read(&path).unwrap();
    assert_eq!(after, before);
    assert_eq!(sha256_hex(&after), before_sha);

    // 进度单调递增，收尾 100。
    assert!(percents.windows(2).all(|w| w[1] >= w[0]));
    assert_eq!(*percents.last().unwrap(), 100);
}

fn cube_document() -> SceneDocument {
    let vertices = vec![
        -1.0, -1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, -1.0, -1.0, -1.0, 1.0, 1.0,
        -1.0, 1.0, 1.0, 1.0, 1.0, -1.0, 1.0, 1.0,
    ];
    let normals = vec![
        0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0,
        1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0,
    ];
    let uvs = vec![
        0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0,
    ];
    let indices = vec![
        0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6,
        3, 0, 4, 3, 4, 7u32,
    ];
    SceneDocument {
        schema_version: SCENE_SCHEMA_VERSION,
        source: SceneSource {
            path: None,
            format: SourceFormat::Glb,
            sha256: String::new(),
            bytes: 0,
            loaded_at_utc: String::new(),
        },
        meshes: vec![SceneMesh {
            id: "obj:test:cube".into(),
            name: "Cube".into(),
            kind: "mesh".into(),
            vertices,
            indices,
            normals,
            uvs,
            material: Some("mat:test:cube".into()),
            skin: None,
            morph_target_ids: Vec::new(),
            extras: serde_json::json!({}),
        }],
        materials: vec![SceneMaterial {
            id: "mat:test:cube".into(),
            name: "CubeMat".into(),
            base_color: [0.2, 0.4, 0.6, 1.0],
            metallic: 0.1,
            roughness: 0.5,
            opacity: 1.0,
            double_sided: false,
            shader: "pbrMetallicRoughness".into(),
            maps: Default::default(),
        }],
        skeleton: None,
        morph_targets: Vec::new(),
        animations: Vec::new(),
        attachments: Vec::new(),
        contract: SceneContract::default(),
    }
}

#[test]
fn glb_export_then_reload_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let glb_path = dir.path().join("cube.glb");
    let doc = cube_document();
    let written = export_glb(&doc, &glb_path).unwrap();
    assert!(written > 12);
    assert!(glb_path.is_file());

    let opts = CacheOptions {
        enabled: false,
        ..Default::default()
    };
    let reloaded = load_glb(&glb_path, &opts, &mut no_progress()).unwrap();
    assert_eq!(reloaded.mesh_count(), 1);
    let mesh = &reloaded.meshes[0];
    assert_eq!(mesh.vertex_count(), 8);
    assert_eq!(mesh.triangle_count(), 12);
    assert_eq!(mesh.vertices.len(), 24);
    assert!(!mesh.normals.is_empty());
    assert!(!mesh.uvs.is_empty());
    assert_eq!(reloaded.materials.len(), 1);
    assert_eq!(reloaded.materials[0].base_color, [0.2, 0.4, 0.6, 1.0]);
}

#[cfg(feature = "usd-openusd")]
#[test]
fn usda_reads_mesh_and_composes_sublayer() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub.usda");
    let root = dir.path().join("root.usda");
    std::fs::write(
        &sub,
        r#"#usda 1.0
def Xform "World"
{
    def Mesh "Tri"
    {
        point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        int[] faceVertexCounts = [3]
        int[] faceVertexIndices = [0, 1, 2]
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        &root,
        r#"#usda 1.0
(
    subLayers = [@./sub.usda@]
)
def Xform "World"
{
    def Mesh "Cube"
    {
        point3f[] points = [(-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1)]
        int[] faceVertexCounts = [4]
        int[] faceVertexIndices = [0, 1, 2, 3]
        normal3f[] normals = [(0, 0, -1), (0, 0, -1), (0, 0, -1), (0, 0, -1)]
        texCoord2f[] primvars:st = [(0, 0), (1, 0), (1, 1), (0, 1)]
    }
}
"#,
    )
    .unwrap();

    let opts = CacheOptions {
        enabled: false,
        ..Default::default()
    };
    let doc = load_usd(&root, &opts, &mut no_progress()).unwrap();
    assert_eq!(doc.mesh_count(), 2);
    let cube = doc
        .meshes
        .iter()
        .find(|m| m.name.ends_with("/World/Cube"))
        .unwrap();
    assert_eq!(cube.vertex_count(), 4);
    assert_eq!(cube.indices, vec![0, 1, 2, 3]);
    assert!(!cube.normals.is_empty());
    assert!(!cube.uvs.is_empty());
    let tri = doc
        .meshes
        .iter()
        .find(|m| m.name.ends_with("/World/Tri"))
        .unwrap();
    assert_eq!(tri.vertex_count(), 3);
}

#[test]
fn cache_hit_then_tamper_misses() {
    let dir = tempfile::tempdir().unwrap();
    let opts = CacheOptions {
        enabled: true,
        cache_dir: Some(dir.path().to_path_buf()),
        ..Default::default()
    };
    let doc = cube_document();
    let hash = "aa".repeat(32);

    crate::cache::store(&opts, &hash, SourceFormat::Glb, &doc).unwrap();
    let hit = crate::cache::lookup::<SceneDocument>(&opts, &hash, SourceFormat::Glb, 100).unwrap();
    assert!(hit.is_some());
    assert_eq!(hit.unwrap().mesh_count(), 1);

    // 篡改缓存载荷 → 载荷哈希校验失败，必须判为未命中。
    let cache_file = dir.path().join(format!("{hash}.studio-cache"));
    let mut bytes = std::fs::read(&cache_file).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    std::fs::write(&cache_file, &bytes).unwrap();
    let miss = crate::cache::lookup::<SceneDocument>(&opts, &hash, SourceFormat::Glb, 100).unwrap();
    assert!(miss.is_none());

    // schema 版本不符 → 未命中。
    let mut opts2 = opts.clone();
    opts2.schema_version = 999;
    let miss2 =
        crate::cache::lookup::<SceneDocument>(&opts2, &hash, SourceFormat::Glb, 100).unwrap();
    assert!(miss2.is_none());
}

#[test]
fn blend_bridge_reports_missing_or_fails_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nope.blend");
    let err =
        crate::blend::convert_blend_to_glb(&missing, dir.path(), &mut no_progress()).unwrap_err();
    // 文件不存在 → io 错误；若机器装有 Blender 且文件存在，进入启动/导出阶段。
    assert!(matches!(err, SceneError { .. }));
    assert!(!err.code.is_empty());
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
