//! AI-3D-Studio 可复跑性能基准（release 模式运行；固定输入与种子；无随机数依赖）。
//! 用法：`target/release/studio-bench [--out results.json] [--quick]`
//! 所有时间单位均为毫秒/操作（ms/op），记录中位数 / P95 / 均值。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use serde_json::{json, Value};

use studio_characters::{
    build_character, simulate_action, standard_actions, BodyType, ThreadFitTuning,
};
use studio_creators::{default_registry, run_creation_pipeline};
use studio_geometry::{make_sword_mesh, GeometryDocument, GeometryObject};
use studio_protocol::{Method, RequestEnvelope, RequestId, ServerInfo, PROTOCOL_VERSION};
use studio_revisions::RevisionStore;
use studio_validation::{canonical_views, detect_pair, diff_images, render_document_png};

#[derive(Clone, serde::Serialize)]
struct Stats {
    name: String,
    unit: &'static str,
    iterations: usize,
    value: f64,
    median_ms: f64,
    p95_ms: f64,
    mean_ms: f64,
    min_ms: f64,
    max_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runs: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_medians_ms: Option<Vec<f64>>,
}

fn summarize(
    name: &str,
    unit: &'static str,
    samples_ms: &mut [f64],
    note: Option<String>,
) -> Stats {
    samples_ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = samples_ms.len();
    let median_ms = if n % 2 == 1 {
        samples_ms[n / 2]
    } else {
        (samples_ms[n / 2 - 1] + samples_ms[n / 2]) / 2.0
    };
    let p95_idx = (((n as f64) * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(n - 1);
    let mean_ms = samples_ms.iter().sum::<f64>() / n as f64;
    Stats {
        name: name.to_string(),
        unit,
        iterations: n,
        value: median_ms,
        median_ms: round6(median_ms),
        p95_ms: round6(samples_ms[p95_idx]),
        mean_ms: round6(mean_ms),
        min_ms: round6(samples_ms[0]),
        max_ms: round6(samples_ms[n - 1]),
        note,
        runs: None,
        run_medians_ms: None,
    }
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn bench<F: FnMut()>(name: &str, warmup: usize, iters: usize, mut f: F) -> Stats {
    for _ in 0..warmup {
        f();
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t = Instant::now();
        f();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    summarize(name, "ms/op", &mut samples, None)
}

fn tmp_root(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("studio-bench-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    base
}

fn write_sword_doc(doc: &mut GeometryDocument, index: usize) -> Value {
    let mut sword = make_sword_mesh(&format!("Sword{index}"));
    sword.id = format!("obj:weapon:sword_{index:03}");
    sword.name = format!("Sword{index}");
    let payload = serde_json::to_value(&sword).unwrap();
    doc.add_object(sword).unwrap();
    payload
}

fn bench_protocol(quick: bool) -> Stats {
    let iters = if quick { 500 } else { 3000 };
    bench("protocol.encode_decode_fingerprint", 50, iters, || {
        let req = RequestEnvelope::new(
            RequestId::try_from("req-bench-0001").unwrap(),
            None,
            Method::Hello,
            json!({"client_protocol_version": 1, "client": {"name": "bench", "version": "0.1.0"}}),
        );
        let line = serde_json::to_vec(&req).unwrap();
        let parsed: RequestEnvelope = serde_json::from_slice(&line).unwrap();
        let fp = studio_protocol::fingerprint::fingerprint(&parsed);
        let _ = (
            fp.len(),
            studio_protocol::fingerprint::classify(&req, &parsed),
        );
    })
}

fn bench_protocol_response(quick: bool) -> Stats {
    let iters = if quick { 500 } else { 3000 };
    let info = ServerInfo {
        protocol_version: PROTOCOL_VERSION,
        server_version: "0.1.0".into(),
        max_line_bytes: 16 * 1024 * 1024,
        capabilities: vec!["capture-png".into(), "subscribe".into(), "metrics".into()],
        session_count: 3,
    };
    bench("protocol.response_success_serialize", 50, iters, || {
        let resp = studio_protocol::ResponseEnvelope::success(
            RequestId::try_from("req-bench-0001").unwrap(),
            &info,
        )
        .unwrap();
        let line = serde_json::to_vec(&resp).unwrap();
        let _v: Value = serde_json::from_slice(&line).unwrap();
    })
}

fn bench_host(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let root = tmp_root("host");
    let runtime_dir = root.join("runtime");
    let run_root = root.join("runs");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    let make_config = || studio_host::host::HostConfig {
        instance: "bench".into(),
        runtime_dir: runtime_dir.clone(),
        endpoint: studio_host::host::Endpoint::Unix(runtime_dir.join("bench.sock")),
        run_root: run_root.clone(),
        worker_command: None,
        queue_capacity: 64,
        asset_config: studio_host::assets::AssetConfig::default(),
    };
    // 服务创建（配置解析 / 状态初始化 / 锁与发现准备）
    let create_iters = if quick { 5 } else { 15 };
    out.push(bench("host.service_new", 1, create_iters, || {
        let svc = studio_host::host::ServiceInner::new(make_config()).unwrap();
        let _ = svc.config();
    }));
    // hello 分发（请求校验 + 指纹台账 + 状态读取 + 响应序列化 + 台账存储）
    let svc = studio_host::host::ServiceInner::new(make_config()).unwrap();
    let iters = if quick { 200 } else { 1000 };
    let mut samples = Vec::with_capacity(iters);
    // warmup
    for i in 0..20 {
        let req = RequestEnvelope::new(
            RequestId::try_from(format!("req-warm-{i:04}").as_str()).unwrap(),
            None,
            Method::Hello,
            json!({"client_protocol_version": 1}),
        );
        let resp = rt.block_on(svc.dispatch(req));
        assert!(resp.ok);
    }
    for i in 0..iters {
        let req = RequestEnvelope::new(
            RequestId::try_from(format!("req-bench-{i:05}").as_str()).unwrap(),
            None,
            Method::Hello,
            json!({"client_protocol_version": 1}),
        );
        let t = Instant::now();
        let resp = rt.block_on(svc.dispatch(req));
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(resp.ok);
    }
    out.push(summarize(
        "host.hello_dispatch",
        "ms/op",
        &mut samples,
        Some("单连接 in-process 分发，含台账/序列化".into()),
    ));
    // 幂等重放（同一 request_id 重发命中台账回放）
    let replay_req = RequestEnvelope::new(
        RequestId::try_from("req-replay-0001").unwrap(),
        None,
        Method::Hello,
        json!({"client_protocol_version": 1}),
    );
    assert!(rt.block_on(svc.dispatch(replay_req.clone())).ok);
    let mut samples = Vec::with_capacity(if quick { 200 } else { 1000 });
    for _ in 0..if quick { 200 } else { 1000 } {
        let t = Instant::now();
        let resp = rt.block_on(svc.dispatch(replay_req.clone()));
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(resp.ok);
    }
    out.push(summarize(
        "host.idempotent_replay",
        "ms/op",
        &mut samples,
        None,
    ));
    // 指标快照构建 + 落盘（含 50 条任务耗时历史）
    let collector = studio_host::host::metrics::MetricsCollector::new();
    for i in 0..50usize {
        collector.capture_succeeded(
            std::time::Duration::from_micros(1200 + i as u64),
            4096,
            &format!("/tmp/frame_{i}.png"),
        );
    }
    let timings: Vec<studio_protocol::metrics::TaskTiming> = (0..50)
        .map(|i| studio_protocol::metrics::TaskTiming {
            task_id: format!("task-{i:04}"),
            request_id: Some(format!("req-{i:04}")),
            method: Some("capture".into()),
            status: "succeeded".into(),
            duration_ms: 10.0 + i as f64,
            finished_at: "2026-12-22T00:00:00Z".into(),
        })
        .collect();
    let queue = studio_protocol::metrics::QueueMetrics {
        capacity: 64,
        depth: 2,
        peak_depth: 12,
        accepted: 100,
        rejected_full: 1,
    };
    let tasks = studio_protocol::metrics::TaskMetrics {
        submitted: 50,
        succeeded: 49,
        failed: 1,
        active: 0,
        timings,
    };
    let proc_m = studio_host::host::metrics::process_metrics(3, vec![101, 102], 2);
    let subs = studio_protocol::metrics::SubscriptionMetrics {
        active: 2,
        delivered: 300,
        dropped_slow: 4,
        dropped_by_topic: 1,
    };
    let recovery = studio_protocol::metrics::RecoveryMetrics {
        checkpoints_loaded: 1,
        recovered_sessions: 1,
        recovered_tasks: 2,
        resumed_generations: 1,
        last_checkpoint_at: Some("2026-12-22T00:00:00Z".into()),
    };
    let snapshot = collector.build_snapshot(
        queue.clone(),
        tasks.clone(),
        proc_m.clone(),
        subs.clone(),
        recovery.clone(),
    );
    let metrics_root = root.join("metrics-bench");
    studio_host::host::metrics::MetricsCollector::persist(&metrics_root, &snapshot).unwrap();
    let mut samples = Vec::with_capacity(100);
    for _ in 0..100 {
        let t = Instant::now();
        let snap = collector.build_snapshot(
            queue.clone(),
            tasks.clone(),
            proc_m.clone(),
            subs.clone(),
            recovery.clone(),
        );
        studio_host::host::metrics::MetricsCollector::persist(&metrics_root, &snap).unwrap();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    out.push(summarize(
        "host.metrics_snapshot_persist",
        "ms/op",
        &mut samples,
        Some("50 条任务耗时历史 + 原子落盘 latest.json".into()),
    ));
    // 检查点原子写入
    let cp_path = root
        .join("checkpoint-bench")
        .join("s1")
        .join("checkpoint.json");
    let cp = studio_host::host::checkpoint::SessionCheckpoint::fresh("s1", 3);
    let mut samples = Vec::with_capacity(100);
    for _ in 0..100 {
        let t = Instant::now();
        studio_host::host::metrics::atomic_write_json(&cp_path, &cp).unwrap();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    out.push(summarize(
        "host.checkpoint_atomic_write",
        "ms/op",
        &mut samples,
        Some("SessionCheckpoint 原子写盘".into()),
    ));
    let _ = std::fs::remove_dir_all(&root);
    out
}

fn bench_cli(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let studio = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/release/studio");
    if !studio.is_file() {
        out.push(summarize(
            "cli.startup_version",
            "ms/op",
            &mut [],
            Some(format!(
                "未找到 {}；先 cargo build --release -p studio-cli",
                studio.display()
            )),
        ));
        return out;
    }
    let n = if quick { 5 } else { 15 };
    let mut samples = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        let st = Command::new(&studio).arg("--version").output().unwrap();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(st.status.success());
    }
    out.push(summarize(
        "cli.startup_version",
        "ms/op",
        &mut samples,
        Some("子进程进程启动 + clap 解析 + 退出".into()),
    ));
    let mut samples = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        let st = Command::new(&studio)
            .args(["tool", "creation.generators", "--params", "{}"])
            .output()
            .unwrap();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(st.status.success());
    }
    out.push(summarize(
        "cli.local_tool_dispatch",
        "ms/op",
        &mut samples,
        Some("studio tool creation.generators（命令注册表+本地执行+JSON信封）".into()),
    ));
    out
}

fn bench_geometry(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let mut doc = GeometryDocument::new();
    // 60 把剑（5760 顶点 / 2880 三角形）+ 材质数量与对象数相当，固定输入。
    doc.add_material(studio_geometry::Material::steel())
        .unwrap();
    for i in 0..60 {
        write_sword_doc(&mut doc, i);
    }
    // 每把剑引用同一钢材，避免材质校验线性查找的极端；再加 20 个独立材质对象场景
    let iters = if quick { 20 } else { 60 };
    out.push(bench("geometry.validate_60_objects", 5, iters, || {
        doc.validate().unwrap();
    }));
    let dir = tmp_root("geom");
    let path = dir.join("bench.geom.json");
    let w_iters = if quick { 5 } else { 15 };
    out.push(bench(
        "geometry.write_atomic_read_60_objects",
        1,
        w_iters,
        || {
            doc.write_atomic(&path).unwrap();
            let _ = GeometryDocument::read(&path).unwrap();
        },
    ));
    out.push(bench("geometry.serialize_vec_pretty", 2, iters, || {
        let _ = serde_json::to_vec_pretty(&doc).unwrap();
    }));
    out.push(bench("geometry.deserialize_slice", 2, iters, || {
        let bytes = serde_json::to_vec(&doc).unwrap();
        let _: GeometryDocument = serde_json::from_slice(&bytes).unwrap();
    }));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn make_object_payload(i: usize) -> Value {
    // 固定结构对象 payload（含 96 顶点网格），用于 revision 状态克隆 / 冲突检查。
    let mut sword = make_sword_mesh(&format!("RevSword{i}"));
    sword.id = format!("obj:weapon:rev_{i:04}");
    serde_json::to_value(&sword).unwrap()
}

fn bench_revisions(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let mut store = RevisionStore::new();
    let payloads: Vec<Value> = (0..60).map(make_object_payload).collect();
    store.fork("cand-init", None, "bench").unwrap();
    store
        .edit_bone(
            "cand-init",
            "bone:spine",
            json!({"id": "bone:spine", "name": "spine"}),
            None,
        )
        .unwrap();
    for (i, p) in payloads.iter().enumerate() {
        let id = format!("obj:weapon:rev_{i:04}");
        store
            .edit_object("cand-init", &id, p.clone(), None, vec!["bone:spine".into()])
            .unwrap();
    }
    let init_rev = store.commit("cand-init").unwrap().revision.id.clone();
    // 再提交 8 次，每个 revision 复制完整 60 对象状态
    for k in 0..8 {
        let cand = format!("cand-r{k}");
        store.fork(&cand, None, "bench").unwrap();
        let id = format!("obj:weapon:rev_{:04}", k * 5 % 60);
        store
            .edit_object(
                &cand,
                &id,
                payloads[k * 5 % 60].clone(),
                None,
                vec!["bone:spine".into()],
            )
            .unwrap();
        if k == 3 {
            store
                .edit_bone(
                    &cand,
                    "bone:spine",
                    json!({"id": "bone:spine", "name": "spine", "v": 2}),
                    None,
                )
                .unwrap();
        }
        store.commit(&cand).unwrap();
    }
    // 冲突检查：候选编辑 5 个对象（依赖共享骨骼），基准已落后 4 个 revision
    store.fork("cand-check", Some(&init_rev), "bench").unwrap();
    for j in 0..5 {
        let i = j * 7;
        store
            .edit_object(
                "cand-check",
                &format!("obj:weapon:rev_{i:04}"),
                payloads[i].clone(),
                None,
                vec!["bone:spine".into()],
            )
            .unwrap();
    }
    let iters = if quick { 100 } else { 400 };
    let store_ref = &store;
    out.push(bench(
        "revisions.check_conflicts_5_edits_60_objects",
        10,
        iters,
        || {
            let c = store_ref.check_conflicts("cand-check").unwrap();
            std::hint::black_box(c.len());
        },
    ));
    // 候选提交（成功路径，每次 fork + edit + commit 到不断增长的 store）
    let mut counter = 0usize;
    let mut store2 = store_ref.clone();
    // 清理冲突候选以免影响
    let _ = store2.rollback_candidate("cand-check");
    out.push(bench(
        "revisions.fork_edit_commit_60_objects",
        1,
        if quick { 4 } else { 10 },
        || {
            let cand = format!("cand-bench-{counter}");
            counter += 1;
            store2.fork(&cand, None, "bench").unwrap();
            store2
                .edit_object(
                    &cand,
                    "obj:weapon:rev_0000",
                    payloads[0].clone(),
                    None,
                    vec![],
                )
                .unwrap();
            store2.commit(&cand).unwrap();
        },
    ));
    // 状态快照克隆（当前 state 60 对象）
    out.push(bench("revisions.state_clone_60_objects", 5, iters, || {
        let r = store_ref.current().unwrap();
        let s = r.state.clone();
        std::hint::black_box(s.objects.len());
    }));
    out
}

fn bench_script(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let dir = tmp_root("script");
    let policy = studio_script::ScriptPolicy::new(&dir);
    let iters = if quick { 4 } else { 10 };
    let res = studio_script::run_python_script(&policy, "print(6 * 7)").unwrap();
    assert!(res.stdout.trim() == "42");
    out.push(bench("script.python_trivial", 1, iters, || {
        let r = studio_script::run_python_script(&policy, "print(6 * 7)").unwrap();
        assert!(r.stdout.trim() == "42");
    }));
    // 超时路径（sleep 5s，超时 150ms），单独记录一次耗时与 timed_out
    let mut timeout_policy = studio_script::ScriptPolicy::new(&dir);
    timeout_policy.timeout_ms = 150;
    let t = Instant::now();
    let r = studio_script::run_python_script(
        &timeout_policy,
        "import time; time.sleep(5); print('late')",
    )
    .unwrap();
    let elapsed = t.elapsed().as_secs_f64() * 1000.0;
    assert!(r.timed_out, "expected timeout: {r:?}");
    let mut s = vec![elapsed];
    out.push(summarize(
        "script.timeout_150ms",
        "ms/op",
        &mut s,
        Some(format!(
            "timed_out={} kill={:?}",
            r.timed_out, r.kill_reason
        )),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn grid_mesh(id: &str, axis: u8, n: usize) -> GeometryObject {
    // axis=0: XY 平面 z=0；axis=1: YZ 平面 x=0；axis=2: XY 平面 z=0 平移 z=5（不相交）
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let span = 2.0f32;
    let step = span / n as f32;
    for j in 0..=n {
        for i in 0..=n {
            let u = -1.0 + i as f32 * step;
            let v = -1.0 + j as f32 * step;
            match axis {
                0 => vertices.extend_from_slice(&[u, v, 0.0]),
                1 => vertices.extend_from_slice(&[0.0, v, u]),
                _ => vertices.extend_from_slice(&[u, v, 5.0]),
            }
        }
    }
    let w = (n + 1) as u32;
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            let a = j * w + i;
            let b = a + 1;
            let c = a + w;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    GeometryObject {
        id: id.into(),
        name: id.into(),
        kind: "mesh".into(),
        vertices,
        indices,
        normals: vec![],
        uvs: vec![],
        material: None,
        skin: None,
    }
}

fn intersect_doc() -> GeometryDocument {
    let mut doc = GeometryDocument::new();
    let mut sword = make_sword_mesh("Sword");
    sword.id = "obj:weapon:bench_sword".into();
    // 移除钢材引用，避免无材质时校验失败（bench 渲染直接使用文档）
    sword.material = None;
    doc.add_object(sword).unwrap();
    let mut body = studio_geometry::make_sword_mesh("Body");
    body.id = "obj:body:bench".into();
    body.material = None;
    for v in body.vertices.as_chunks_mut::<3>().0 {
        v[0] += 0.12;
        v[1] += 0.05;
    }
    doc.add_object(body).unwrap();
    doc
}

fn bench_validation(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let dir = tmp_root("validation");
    let doc = intersect_doc();
    let cams = canonical_views(512, 512);
    let front_path = dir.join("front.png");
    let back_path = dir.join("back.png");
    let r1 = render_document_png(&cams[0], &doc, &front_path).unwrap();
    let r2 = render_document_png(&cams[1], &doc, &back_path).unwrap();
    assert!(r1.sha256 != r2.sha256);
    let render_iters = if quick { 3 } else { 11 };
    out.push(bench(
        "validation.render_png_512x512",
        1,
        render_iters,
        || {
            let r = render_document_png(&cams[0], &doc, &front_path).unwrap();
            std::hint::black_box(r.sha256.len());
        },
    ));
    out.push(bench(
        "validation.diff_images_512x512_with_png",
        1,
        render_iters,
        || {
            let d = diff_images(&front_path, &back_path, Some(&dir.join("diff.png"))).unwrap();
            std::hint::black_box(d.changed_pixels);
        },
    ));
    // 网格相交：24×24 网格共 1152 三角形 / 对象，交叉平面；以及不相交 AABB 快速路径
    let n = if quick { 16 } else { 24 };
    let a = grid_mesh("grid_a", 0, n);
    let b = grid_mesh("grid_b", 1, n);
    let c = grid_mesh("grid_c", 2, n);
    let hit = detect_pair("grid_a", &a, "grid_b", &b);
    assert!(hit.triangle_pairs > 0, "expected cross-plane intersection");
    let miss = detect_pair("grid_a", &a, "grid_c", &c);
    assert!(miss.is_empty());
    let mesh_iters = if quick { 2 } else { 5 };
    out.push(bench(
        "validation.mesh_detect_intersect_1152tri",
        1,
        mesh_iters,
        || {
            let h = detect_pair("grid_a", &a, "grid_b", &b);
            std::hint::black_box(h.intersecting_triangles);
        },
    ));
    out.push(bench(
        "validation.mesh_detect_aabb_miss_1152tri",
        2,
        if quick { 10 } else { 50 },
        || {
            let h = detect_pair("grid_a", &a, "grid_c", &c);
            assert!(h.is_empty());
        },
    ));
    // 非相交但不隔离（相互穿透的两块大网格，测量大量三角形对检测）同样计入相交基准上。
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn bench_characters(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let mut build = build_character(BodyType::Heavy).unwrap();
    build.equip_all();
    let (_, held) = standard_actions();
    let sit = held.iter().find(|a| a.name == "sit").unwrap();
    let tuning = ThreadFitTuning {
        margin: 0.0,
        iterations: 6,
        push_fraction: 0.9,
    };
    let iters = if quick { 2 } else { 4 };
    out.push(bench(
        "characters.simulate_sit_heavy_8frames",
        1,
        iters,
        || {
            let r = simulate_action(&build, sit, &tuning, None).unwrap();
            std::hint::black_box((
                r.raw.intersecting_triangles_peak,
                r.residual_intersecting_triangles,
            ));
        },
    ));
    let walk = standard_actions().0.into_iter().next().unwrap();
    out.push(bench(
        "characters.simulate_walk_heavy_6frames",
        1,
        iters,
        || {
            let r = simulate_action(&build, &walk, &tuning, None).unwrap();
            std::hint::black_box(r.solver_contact_steps);
        },
    ));
    out
}

fn bench_creators(quick: bool) -> Vec<Stats> {
    let mut out = Vec::new();
    let reg = default_registry().unwrap();
    let params = json!({"segments": 6, "scale": 1.0, "variant_scale": 1.2});
    let iters = if quick { 2 } else { 4 };
    out.push(bench("creators.lantern_pipeline", 1, iters, || {
        let dir = tmp_root("creator");
        let rep = run_creation_pipeline(&reg, "lantern", &params, &dir).unwrap();
        assert!(rep.geometry_valid && rep.rollback_state_equals_committed);
        let _ = std::fs::remove_dir_all(&dir);
    }));
    out.push(bench(
        "creators.generate_validate_lantern",
        5,
        if quick { 20 } else { 100 },
        || {
            let (doc, asset) = reg
                .generate_document("lantern", &json!({"segments": 6}))
                .unwrap();
            std::hint::black_box((doc.objects.len(), asset.triangle_count));
        },
    ));
    out
}

fn bench_python_sdk(quick: bool) -> Option<Stats> {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let code = r#"
import sys, time
sys.path.insert(0, r'REPO/sdk/python')
t0 = time.perf_counter()
import ai3d_studio
t1 = time.perf_counter()
from ai3d_studio.commands import registry, validate_arguments
for i in range(100):
    r = registry()
    validate_arguments('creation.pipeline', {'generator_id': 'lantern', 'output_dir': '/tmp/x'})
t2 = time.perf_counter()
print(f"{(t1-t0)*1000:.6f} {(t2-t0)*1000:.6f}")
"#
    .replace("REPO", &repo.to_string_lossy());
    let n = if quick { 2 } else { 5 };
    let mut import_samples = Vec::new();
    let mut registry_samples = Vec::new();
    for _ in 0..n {
        let st = Command::new("python3").arg("-c").arg(&code).output().ok()?;
        if !st.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&st.stdout);
        let parts: Vec<f64> = s
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        if parts.len() >= 2 {
            import_samples.push(parts[0]);
            registry_samples.push((parts[1] - parts[0]) / 100.0);
        }
    }
    if import_samples.is_empty() {
        return None;
    }
    let a = summarize(
        "python_sdk.import_time",
        "ms/op",
        &mut import_samples,
        Some("python3 子进程内 sys.path 注入后 import ai3d_studio".into()),
    );
    let mut b = summarize(
        "python_sdk.registry_and_validate",
        "ms/op",
        &mut registry_samples,
        Some("commands.registry() JSON 读取 + validate_arguments ×100 均值".into()),
    );
    // 返回两个：把 import 存 note 里不优雅；这里返回合并为 import 的，同时通过 panic-free 方式忽略第二
    b.note = Some(format!("registry+validate 均值；import={}ms", a.value));
    Some(b)
}

fn run_all(quick: bool) -> Vec<Stats> {
    let mut results: Vec<Stats> = Vec::new();
    results.push(bench_protocol(quick));
    results.push(bench_protocol_response(quick));
    results.extend(bench_host(quick));
    results.extend(bench_cli(quick));
    results.extend(bench_geometry(quick));
    results.extend(bench_revisions(quick));
    results.extend(bench_script(quick));
    results.extend(bench_validation(quick));
    results.extend(bench_characters(quick));
    results.extend(bench_creators(quick));
    if let Some(s) = bench_python_sdk(quick) {
        results.push(s);
    }
    results
}

fn aggregate_runs(runs: &[Vec<Stats>]) -> Vec<Stats> {
    let first = &runs[0];
    let repeat = runs.len();
    let mut out = Vec::with_capacity(first.len());
    for sample in first {
        let mut values: Vec<f64> = runs
            .iter()
            .filter_map(|r| r.iter().find(|x| x.name == sample.name))
            .map(|x| x.median_ms)
            .collect();
        let total_iters: usize = runs
            .iter()
            .filter_map(|r| r.iter().find(|x| x.name == sample.name))
            .map(|x| x.iterations)
            .sum();
        let mut agg = summarize(&sample.name, sample.unit, &mut values, None);
        agg.iterations = total_iters;
        agg.note = Some(format!("repeat={repeat}：对 {repeat} 次完整运行的中位数取 median；P95 为各次运行中位数的 P95（样本量小，仅作稳定性参考）"));
        agg.runs = Some(repeat);
        agg.run_medians_ms = Some(
            runs.iter()
                .filter_map(|r| r.iter().find(|x| x.name == sample.name))
                .map(|x| x.median_ms)
                .collect(),
        );
        out.push(agg);
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("用法: studio-bench [--out results.json] [--quick] [--repeat N]");
        println!("  --quick      降低采样迭代数（冒烟/CI）");
        println!("  --repeat N   顺序执行 N 次完整基准（默认 1），按每个基准的各次中位数再取 median/P95，降低单次小值噪声误判");
        println!("  --out PATH   写出 JSON；默认 schema 与历史一致，--repeat>1 时额外写 runs/run_medians_ms 字段");
        return;
    }
    let quick = args.iter().any(|a| a == "--quick");
    let out_path = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let repeat = args
        .iter()
        .position(|a| a == "--repeat")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 50);
    let mut all_runs: Vec<Vec<Stats>> = Vec::with_capacity(repeat);
    for _ in 0..repeat {
        all_runs.push(run_all(quick));
    }
    let results = if repeat == 1 {
        all_runs.remove(0)
    } else {
        aggregate_runs(&all_runs)
    };
    let mut map = BTreeMap::new();
    for r in &results {
        map.insert(r.name.clone(), r.clone());
    }
    let doc = json!({
        "schema_version": 1, "quick": quick, "repeat": repeat,
        "aggregation": if repeat > 1 { Some("median_of_run_medians") } else { None },
        "cargo_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "host": std::env::var("HOSTNAME").ok(),
        "timestamp_utc": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
        "results": results, "by_name": map,
    });
    println!(
        "{:<52} {:>12} {:>12} {:>12} {:>8}",
        "benchmark", "median_ms", "p95_ms", "mean_ms", "n"
    );
    for r in &results {
        println!(
            "{:<52} {:>12.6} {:>12.6} {:>12.6} {:>8}",
            r.name, r.median_ms, r.p95_ms, r.mean_ms, r.iterations
        );
    }
    if let Some(p) = out_path {
        std::fs::write(&p, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        println!("wrote {p}");
    }
}
