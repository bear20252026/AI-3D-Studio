//! M1-08 观察窗口单元 / 集成测试（不依赖真实 Humanoit 资产）。
//!
//! 用本机 Unix socket 模拟 studiod 的 hello / subscribe 协议，验证观察窗口
//! 只读订阅、最新值覆盖与丢弃计数、断开/重连以及发现文件校验；不发 open /
//! motion / capture / stop，也不启动任何游戏页面或布料进程。

use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::UnixListener;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use studio_protocol::{SessionSnapshot, SubscribeFaultEvent, SubscriptionEventEnvelope};
use studio_viewer::client::resolve_endpoint;
use studio_viewer::{connect_viewer, LatestMailbox};

fn snapshot(generation: u32, collected: &str, action: &str) -> SessionSnapshot {
    serde_json::from_value(json!({
        "session_id": "s1",
        "generation": generation,
        "worker": {
            "pid": 1234,
            "browser_id": "browser-test",
            "page_id": "page-test",
            "webgl_context_id": "gl-test",
            "cloth_process_ids": ["cloth-test"],
            "load_count": 1,
            "active_cloth_connections": 1
        },
        "phase": "running",
        "collected_at": collected,
        "latest_valid_frame_at": collected,
        "ready_at": collected,
        "action": {"name": action, "frame": 1, "since": collected},
        "position": {"x": 0.0, "y": 0.0, "z": 0.0, "height": 0.0},
        "cloth": {"ticks": 1, "contact_steps": 1, "all_finite": true},
        "stale": false
    }))
    .unwrap()
}

fn state_event(seq: u64, generation: u32, action: &str) -> SubscriptionEventEnvelope {
    serde_json::from_value(json!({
        "subscription_id": "sub-test-1",
        "seq": seq,
        "at": "2026-12-21T00:00:00Z",
        "topic": "state",
        "payload": {"snapshot": snapshot(generation, "2026-12-21T00:00:00Z", action)}
    }))
    .unwrap()
}

#[test]
fn mailbox_latest_value_skips_old_and_never_blocks() {
    let mb = LatestMailbox::new();
    for i in 1..=100u64 {
        mb.publish(state_event(
            i,
            i as u32,
            if i == 100 { "run" } else { "walk" },
        ));
    }
    let stats = mb.stats();
    assert_eq!(stats.received, 100);
    assert_eq!(stats.state_events, 100);
    assert_eq!(stats.skipped, 99, "旧状态应被最新值覆盖并计入 skips");
    assert_eq!(stats.last_seq, 100);
    assert_eq!(stats.out_of_order, 0);
    let updates = mb.take_latest();
    let state = updates.state.expect("应取到最新状态");
    assert_eq!(state.generation, 100);
    assert_eq!(state.action.unwrap().name, "run");
    assert!(mb.take_latest().state.is_none(), "无新事件时不得重复交付");
    assert_eq!(mb.stats().skipped, 99);
    // 乱序 seq 被计数但不破坏最新值。
    mb.publish(state_event(3, 3, "jump"));
    assert_eq!(mb.stats().out_of_order, 1);
    assert_eq!(mb.take_latest().state.unwrap().action.unwrap().name, "jump");
}

#[test]
fn mailbox_frame_event_updates_frame_and_snapshot() {
    let mb = LatestMailbox::new();
    let f: SubscriptionEventEnvelope = serde_json::from_value(json!({
        "subscription_id": "sub-1",
        "seq": 1,
        "at": "2026-12-21T00:00:00Z",
        "topic": "frame",
        "payload": {
            "latest_frame_at": "2026-12-21T00:00:00Z",
            "latest_png_path": "/tmp/frame-001.png",
            "snapshot": snapshot(1, "2026-12-21T00:00:00Z", "idle")
        }
    }))
    .unwrap();
    mb.publish(f);
    let u = mb.take_latest();
    assert_eq!(
        u.frame.unwrap().latest_png_path.as_deref(),
        Some("/tmp/frame-001.png")
    );
    assert_eq!(u.state.unwrap().generation, 1);
    assert_eq!(mb.stats().frame_events, 1);
    assert_eq!(mb.stats().state_events, 1);
}

#[test]
fn discovery_requires_matching_protocol_version() {
    let dir = std::env::temp_dir().join(format!("studio-viewer-discovery-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ok_path = dir.join("ok.json");
    std::fs::write(
        &ok_path,
        json!({"endpoint": "/tmp/fake.sock", "pid": 1, "protocol_version": 1, "session_count": 1, "started_at": "2026-12-21T00:00:00Z"}).to_string(),
    )
    .unwrap();
    assert_eq!(
        resolve_endpoint(None, Some(&ok_path)).unwrap(),
        "/tmp/fake.sock"
    );

    let bad_path = dir.join("bad.json");
    std::fs::write(
        &bad_path,
        json!({"endpoint": "/tmp/old.sock", "pid": 1, "protocol_version": 99, "session_count": 1, "started_at": "x"}).to_string(),
    )
    .unwrap();
    assert!(
        resolve_endpoint(None, Some(&bad_path)).is_err(),
        "协议版本不符必须拒绝接管"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn viewer_subscribes_only_and_reads_latest_events_without_touching_session() {
    let dir = std::env::temp_dir().join(format!("studio-viewer-ipc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("studiod.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();

    let methods_seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let server_methods = methods_seen.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        // hello
        reader.read_line(&mut line).unwrap();
        let hello: Value = serde_json::from_str(line.trim()).unwrap();
        server_methods
            .lock()
            .unwrap()
            .push(hello["method"].as_str().unwrap().to_string());
        let rid = hello["request_id"].as_str().unwrap().to_string();
        writeln!(
            writer,
            "{}",
            json!({"protocol_version":1,"request_id":rid,"ok":true,"result":{"protocol_version":1,"server_version":"test","max_line_bytes":65536,"capabilities":["subscribe"],"session_count":1}})
        )
        .unwrap();
        writer.flush().unwrap();

        // subscribe
        line.clear();
        reader.read_line(&mut line).unwrap();
        let sub: Value = serde_json::from_str(line.trim()).unwrap();
        server_methods
            .lock()
            .unwrap()
            .push(sub["method"].as_str().unwrap().to_string());
        assert_eq!(sub["session_id"], "s1");
        assert_eq!(sub["params"]["topics"], json!(["state", "frame", "fault"]));
        assert_eq!(sub["params"]["include_latest"], true);
        let rid = sub["request_id"].as_str().unwrap().to_string();
        let latest = snapshot(7, "2026-12-21T12:58:38Z", "idle");
        writeln!(
            writer,
            "{}",
            json!({"protocol_version":1,"request_id":rid,"ok":true,"result":{"subscription_id":"sub-test-1","topics":["state","frame","fault"],"latest":latest}})
        )
        .unwrap();
        writer.flush().unwrap();

        // push state, frame, fault events
        let s = state_event(1, 8, "walk");
        writeln!(writer, "{}", serde_json::to_string(&s).unwrap()).unwrap();
        let f: SubscriptionEventEnvelope = serde_json::from_value(json!({
            "subscription_id": "sub-test-1", "seq": 2, "at": "2026-12-21T12:59:00Z",
            "topic": "frame", "payload": {"latest_frame_at": "2026-12-21T12:59:00Z", "latest_png_path": "/tmp/nonexistent-viewer-test.png"}
        })).unwrap();
        writeln!(writer, "{}", serde_json::to_string(&f).unwrap()).unwrap();
        let flt: SubscriptionEventEnvelope = serde_json::from_value(json!({
            "subscription_id": "sub-test-1", "seq": 3, "at": "2026-12-21T12:59:01Z",
            "topic": "fault", "payload": {"session_id": "s1", "generation": 8,
                "error": {"code": "worker_failed", "message": "simulated fault", "retryable": false}}
        })).unwrap();
        writeln!(writer, "{}", serde_json::to_string(&flt).unwrap()).unwrap();
        writer.flush().unwrap();
        // Hold connection until client disconnects.
        let mut buf = [0u8; 1];
        let _ = std::io::Read::read(&mut reader, &mut buf);
    });

    let counter = Arc::new(AtomicU64::new(0));
    let client = connect_viewer(sock_path.to_str().unwrap(), "s1", counter.clone()).unwrap();
    assert_eq!(client.subscription_id, "sub-test-1");

    let deadline = Instant::now() + Duration::from_secs(3);
    while client.mailbox().stats().received < 3 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let stats = client.mailbox().stats();
    assert_eq!(stats.received, 3, "应收到 state/frame/fault 三条事件");
    assert!(stats.closed.is_none());

    let updates = client.mailbox().take_latest();
    let state = updates.state.expect("最新 state");
    assert_eq!(state.generation, 8);
    assert_eq!(state.action.unwrap().name, "walk");
    let frame = updates.frame.expect("最新 frame");
    assert_eq!(
        frame.latest_png_path.as_deref(),
        Some("/tmp/nonexistent-viewer-test.png")
    );
    let fault: SubscribeFaultEvent = updates.fault.expect("最新 fault");
    assert_eq!(fault.error.message, "simulated fault");
    assert_eq!(fault.generation, 8);

    let seen = methods_seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec!["hello", "subscribe"],
        "观察窗口不得发 open/motion/capture/stop"
    );
    assert!(seen
        .iter()
        .all(|m| !matches!(m.as_str(), "open" | "motion" | "capture" | "stop")));

    // 断开订阅只影响本连接；不修改后台会话。再次连接即重连（serial 递增）。
    drop(client);
    let counter2 = Arc::new(AtomicU64::new(5));
    let started = Instant::now();
    let _ = server.join();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "客户端断开后读线程应快速退出"
    );
    let _ = counter2;
    let _ = std::fs::remove_dir_all(&dir);
}

/// 当前进程存活线程数。
#[cfg(unix)]
fn live_thread_count() -> usize {
    std::fs::read_dir("/proc/self/task")
        .map(|r| r.count())
        .unwrap_or(0)
}

#[cfg(windows)]
fn live_thread_count() -> usize {
    // Windows 预期实现：CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD) 遍历
    // THREADENTRY32，统计 th32OwnerProcessID == GetCurrentProcessId() 的条目。
    // 本环境无 Windows 真机，该计数路径未编译验证；Windows 下不断言差值。
    0
}

/// 10 次同进程断开 / 重连，断言读线程不泄漏（Issue #13）。
#[cfg(unix)]
#[test]
fn ten_reconnects_do_not_leak_reader_threads() {
    use std::os::unix::net::UnixListener;

    let dir = std::env::temp_dir().join(format!("studio-viewer-leak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("studiod.sock");
    let listener = Arc::new(UnixListener::bind(&sock_path).unwrap());
    let counter = Arc::new(AtomicU64::new(0));

    let baseline = live_thread_count();
    for _ in 0..10 {
        let listener = listener.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let hello: Value = serde_json::from_str(line.trim()).unwrap();
            let rid = hello["request_id"].as_str().unwrap().to_string();
            writeln!(
                writer,
                "{}",
                json!({"protocol_version":1,"request_id":rid,"ok":true,"result":{"protocol_version":1,"server_version":"test","max_line_bytes":65536,"capabilities":["subscribe"],"session_count":1}})
            )
            .unwrap();
            writer.flush().unwrap();

            line.clear();
            reader.read_line(&mut line).unwrap();
            let sub: Value = serde_json::from_str(line.trim()).unwrap();
            let rid = sub["request_id"].as_str().unwrap().to_string();
            let latest = snapshot(7, "2026-12-21T12:58:38Z", "idle");
            writeln!(
                writer,
                "{}",
                json!({"protocol_version":1,"request_id":rid,"ok":true,"result":{"subscription_id":"sub-test-1","topics":["state","frame","fault"],"latest":latest}})
            )
            .unwrap();
            writer.flush().unwrap();

            // 保持连接直到客户端断开。
            let mut buf = [0u8; 1];
            let _ = std::io::Read::read(&mut reader, &mut buf);
        });

        let client = connect_viewer(sock_path.to_str().unwrap(), "s1", counter.clone()).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        drop(client); // disconnect 内部 join 读线程
        server.join().unwrap();
    }

    // 等待 OS 回收已退出线程的 task 条目。
    std::thread::sleep(Duration::from_millis(200));
    let after = live_thread_count();
    assert!(
        after <= baseline + 2,
        "订阅读线程泄漏: baseline={baseline}, after={after}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
