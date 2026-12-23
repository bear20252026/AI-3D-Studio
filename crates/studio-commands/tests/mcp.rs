use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

#[test]
fn mcp_stdio_lists_tools_and_calls_local_command() {
    let root = std::env::temp_dir().join(format!(
        "studio-mcp-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_studio-mcp"))
        .args(["--root", root.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn studio-mcp");
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})).unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})
        )
        .unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"demo.sword_lifecycle","arguments":{}}})).unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"geometry.add_sword","arguments":{}}})).unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":5,"method":"bogus"})
        )
        .unwrap();
    }
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut lines = Vec::new();
    for _ in 0..5 {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        lines.push(serde_json::from_str::<Value>(line.trim()).unwrap());
    }
    let _ = child.wait();
    assert_eq!(lines.len(), 5, "notifications 不应产生响应: {lines:?}");

    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(lines[0]["result"]["capabilities"]["tools"], json!({}));

    assert_eq!(lines[1]["id"], 2);
    let tools = lines[1]["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"hello"));
    assert!(names.contains(&"metrics"));
    assert!(names.contains(&"geometry.add_sword"));
    assert!(names.contains(&"demo.sword_lifecycle"));
    assert!(names.contains(&"script.run"));
    let reg = studio_commands::registry();
    assert_eq!(
        tools.len(),
        reg.commands.len(),
        "MCP tools/list 必须与统一命令清单完全一致"
    );
    let list_spec = tools
        .iter()
        .find(|t| t["name"] == "geometry.add_sword")
        .unwrap();
    assert_eq!(list_spec["inputSchema"]["type"], "object");

    assert_eq!(lines[2]["id"], 3);
    assert_eq!(lines[2]["result"]["isError"], false, "{:?}", lines[2]);
    assert_eq!(lines[2]["result"]["structuredContent"]["ok"], true);
    assert_eq!(
        lines[2]["result"]["structuredContent"]["bone_deps"],
        json!(["bone:hand_r"])
    );
    assert_eq!(
        lines[2]["result"]["structuredContent"]["sword_present_after_rollback"],
        false
    );

    assert_eq!(lines[3]["id"], 4);
    assert_eq!(
        lines[3]["result"]["isError"], true,
        "缺少必填参数应返回 isError"
    );
    assert!(lines[3]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("invalid_argument"));

    assert_eq!(lines[4]["id"], 5);
    assert_eq!(lines[4]["error"]["code"], -32601);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn mcp_tools_call_forwards_host_command_over_unix_socket_end_to_end() {
    use std::os::unix::net::UnixListener;
    let root = std::env::temp_dir().join(format!(
        "studio-mcp-host-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let sock = root.join("host.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let seen_srv = seen.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let req: Value = serde_json::from_str(line.trim()).unwrap();
        seen_srv.lock().unwrap().push(req.clone());
        let resp = json!({"protocol_version": 1, "request_id": req["request_id"], "ok": true,
            "result": {"server_version": "mock-host-0.1", "protocol_version": 1}});
        stream.write_all(format!("{resp}\n").as_bytes()).unwrap();
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_studio-mcp"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--endpoint",
            sock.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})).unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"hello","arguments":{"session_id":"s-mcp","client_protocol_version":1}}})).unwrap();
    }
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut lines = Vec::new();
    for _ in 0..2 {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        lines.push(serde_json::from_str::<Value>(line.trim()).unwrap());
    }
    drop(child.stdin.take());
    let _ = child.wait();
    assert_eq!(lines[1]["result"]["isError"], false, "{:?}", lines[1]);
    assert_eq!(
        lines[1]["result"]["structuredContent"]["server_version"],
        "mock-host-0.1"
    );
    server.join().unwrap();
    let reqs = seen.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0]["protocol_version"], 1);
    assert_eq!(reqs[0]["method"], "hello");
    assert_eq!(reqs[0]["session_id"], "s-mcp");
    assert_eq!(reqs[0]["params"]["client_protocol_version"], 1);
    let _ = std::fs::remove_dir_all(root);
}
