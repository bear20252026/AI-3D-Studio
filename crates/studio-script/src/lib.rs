//! M3 脚本隔离：在独立子进程中执行自定义 Python 脚本。
//!
//! 隔离层次（Linux 上全部生效；其他平台退化为可执行策略子集）：
//! - **独立进程**：脚本不会在 host / CLI 进程内 `exec`，独立 PID，环境变量白名单（`env_clear`）；
//! - **文件范围**：Python audit hook 拦截 `open` / 删除 / 重命名 / 创建目录，只允许访问
//!   `allowed_paths`（只读）与 `writable_paths`（可写），路径先 `realpath` 防 `..` 与符号链接逃逸；
//! - **网络**：`allow_network=false` 时拦截 `socket.*` / `urllib*` / `http.client*`；
//! - **执行权限分离**：禁止 `subprocess.Popen` / `os.system` / `os.exec` / `ctypes.dlopen`，
//!   脚本无法再拉起子进程或加载本地库；脚本运行目录在工作区内，`HOME`/`TMPDIR` 重定向；
//! - **资源限制**：`RLIMIT_AS`（内存字节）、`RLIMIT_CPU`、`RLIMIT_NOFILE`、`RLIMIT_FSIZE`，
//!   外层墙钟超时后 `kill` 子进程并回收。
//!
//! 注意：脚本仍以当前 OS 用户身份运行（无 root 时无法 `setuid` 到另一用户）；权限分离是
//! 策略 / 命名空间降权前的进程级隔离，不替代容器或独立低权限账户。真机 / 生产环境应把
//! runner 以低权限用户启动并在 host 外层再做 OS 级沙箱。

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

mod sandbox;
#[cfg(windows)]
mod windows_job;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptPolicy {
    /// 沙箱根目录（脚本的 allowed / writable 相对路径基准）。
    pub root: PathBuf,
    /// 允许读取的相对路径（默认 `["."]` 表示整个 root）。
    #[serde(default)]
    pub allowed_paths: Vec<String>,
    /// 允许写入 / 创建 / 删除的相对路径（默认无，只读）。
    #[serde(default)]
    pub writable_paths: Vec<String>,
    #[serde(default)]
    pub allow_network: bool,
    /// 内存上限（MB，作用于子进程地址空间）。
    #[serde(default = "default_memory_mb")]
    pub memory_mb: u64,
    /// 墙钟超时（毫秒）。
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    /// stdout / stderr 各自最大保留字节数。
    #[serde(default = "default_output_bytes")]
    pub max_output_bytes: usize,
}

fn default_memory_mb() -> u64 {
    128
}
fn default_timeout_ms() -> u64 {
    5_000
}
fn default_output_bytes() -> usize {
    64 * 1024
}

impl ScriptPolicy {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            allowed_paths: vec![".".into()],
            writable_paths: vec![],
            allow_network: false,
            memory_mb: default_memory_mb(),
            timeout_ms: default_timeout_ms(),
            max_output_bytes: default_output_bytes(),
        }
    }
    pub fn writable(mut self, paths: &[&str]) -> Self {
        self.writable_paths = paths.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn allow_network(mut self, allow: bool) -> Self {
        self.allow_network = allow;
        self
    }
    pub fn memory_mb(mut self, mb: u64) -> Self {
        self.memory_mb = mb;
        self
    }
    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptResult {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub kill_reason: Option<String>,
    pub duration_ms: f64,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub policy: PolicySummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicySummary {
    pub root: String,
    pub allowed_paths: Vec<String>,
    pub writable_paths: Vec<String>,
    pub allow_network: bool,
    pub memory_mb: u64,
    pub timeout_ms: u64,
    pub process_isolated: bool,
    pub os_user_separated: bool,
    /// 实际生效的隔离等级，例如 `os_userns_netns_mountns+python_policy+rlimit` 或 `python_policy+rlimit`。
    #[serde(default)]
    pub sandbox_level: String,
    /// 实际使用的 OS 机制（`unshare` / `bwrap` / `none`）。
    #[serde(default)]
    pub mechanism: String,
    #[serde(default)]
    pub os_network_isolated: bool,
    #[serde(default)]
    pub os_mount_namespace: bool,
    #[serde(default)]
    pub os_user_namespace: bool,
    #[serde(default)]
    pub os_fs_readonly_root: bool,
    #[serde(default)]
    pub cgroup_v2_writable: bool,
    #[serde(default)]
    pub cgroup_limited: bool,
}

#[derive(Debug, Clone)]
pub struct ScriptError {
    pub code: String,
    pub message: String,
}
impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for ScriptError {}

const WRAPPER: &str = r#"
import sys, os, json
def _norm(p):
    if p.startswith("\\\\?\\"):
        return p[4:]
    return p
root = _norm(os.path.realpath(os.environ["STUDIO_SANDBOX_ROOT"]))
allowed_rel = json.loads(os.environ["STUDIO_SANDBOX_ALLOWED"])
writable_rel = json.loads(os.environ["STUDIO_SANDBOX_WRITABLE"])
allow_net = os.environ.get("STUDIO_SANDBOX_NETWORK") == "1"
allowed = []
for rel in allowed_rel:
    p = _norm(os.path.realpath(os.path.join(root, rel)))
    if p == root or p.startswith(root + os.sep):
        allowed.append(p)
writable = []
for rel in writable_rel:
    p = _norm(os.path.realpath(os.path.join(root, rel)))
    if p == root or p.startswith(root + os.sep):
        writable.append(p)
stdlib_roots = []
for _p in list(sys.path) + [os.path.dirname(getattr(os, "__file__", "") or "")]:
    if _p and os.path.isdir(_p):
        _rp = _norm(os.path.realpath(_p))
        if _rp not in stdlib_roots:
            stdlib_roots.append(_rp)
def _in(paths, p):
    return any(p == a or p.startswith(a + os.sep) for a in paths)
def _check_path(path, write):
    if isinstance(path, int) or path is None:
        return
    try:
        s = os.fspath(path)
    except TypeError:
        return
    if isinstance(s, bytes):
        s = os.fsdecode(s)
    p = _norm(os.path.realpath(s))
    if write:
        if not _in(writable, p):
            raise PermissionError("sandbox_write_denied: " + p)
    else:
        if not (_in(allowed, p) or _in(writable, p) or _in(stdlib_roots, p)):
            raise PermissionError("sandbox_read_denied: " + p)
def _hook(event, args):
    if event == "open":
        path, mode, flags = args
        write = False
        if isinstance(mode, str) and any(c in mode for c in "wax+"):
            write = True
        if isinstance(flags, int) and (flags & (os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC | os.O_APPEND)):
            write = True
        _check_path(path, write)
    elif event in ("os.listdir", "os.scandir", "os.chdir"):
        for a in args:
            _check_path(a, False)
    elif event in ("os.remove", "os.unlink", "os.rmdir", "os.mkdir", "os.rename", "os.replace", "shutil.rmtree", "os.truncate", "os.chmod", "os.chown", "os.utime"):
        for a in args:
            _check_path(a, True)
    elif event == "os.symlink":
        # 目标路径必须可写；源目标可以是任意字符串，但随后 open 会 realpath 校验。
        if len(args) >= 2:
            _check_path(args[1], True)
    elif event == "os.link":
        for a in args:
            _check_path(a, True)
    elif event.startswith("socket") or event.startswith("urllib") or event.startswith("http.client"):
        if not allow_net:
            raise PermissionError("sandbox_network_denied: " + event)
    elif event in ("subprocess.Popen", "os.system", "os.exec", "os.spawn", "os.posix_spawn", "os.posix_spawnp", "os.fork", "os.forkpty", "pty.spawn") or event.startswith("ctypes.dl"):
        raise PermissionError("sandbox_exec_denied: " + event)
sys.addaudithook(_hook)
script_path = os.environ["STUDIO_SANDBOX_SCRIPT"]
sys.argv = [script_path]
with open(script_path, "r", encoding="utf-8") as f:
    source = f.read()
code = compile(source, script_path, "exec")
exec(code, {"__name__": "__main__", "__file__": script_path})
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OsSandboxKind {
    None,
    Unshare,
    Bwrap,
}

#[derive(Debug, Clone)]
struct OsSandboxInfo {
    kind: OsSandboxKind,
    mechanism: &'static str,
    os_network_isolated: bool,
    os_mount_namespace: bool,
    os_user_namespace: bool,
    os_fs_readonly_root: bool,
    cgroup_v2_writable: bool,
}

fn probe_command_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn os_sandbox_info() -> &'static OsSandboxInfo {
    static INFO: OnceLock<OsSandboxInfo> = OnceLock::new();
    INFO.get_or_init(|| {
        // 仅检查 cgroup v2 挂载，并用写打开 cgroup.procs 实际验证当前进程是否有写权限；
        // 不创建/移动 cgroup，避免探针本身带来副作用。当前实现不会启用 cgroup 限制。
        let cgroup_v2_writable = std::fs::metadata("/sys/fs/cgroup/cgroup.controllers").is_ok()
            && std::fs::OpenOptions::new()
                .write(true)
                .open("/sys/fs/cgroup/cgroup.procs")
                .is_ok();
        let bwrap = probe_command_ok(
            "bwrap",
            &[
                "--ro-bind",
                "/",
                "/",
                "--dev",
                "/dev",
                "--proc",
                "/proc",
                "--unshare-all",
                "true",
            ],
        );
        if bwrap {
            return OsSandboxInfo {
                kind: OsSandboxKind::Bwrap,
                mechanism: "bwrap",
                os_network_isolated: true,
                os_mount_namespace: true,
                os_user_namespace: true,
                os_fs_readonly_root: true,
                cgroup_v2_writable,
            };
        }
        let unshare = probe_command_ok(
            "unshare",
            &[
                "--user",
                "--net",
                "--mount",
                "--map-root-user",
                "--fork",
                "--kill-child",
                "true",
            ],
        );
        if unshare {
            return OsSandboxInfo {
                kind: OsSandboxKind::Unshare,
                mechanism: "unshare",
                os_network_isolated: true,
                os_mount_namespace: true,
                os_user_namespace: true,
                os_fs_readonly_root: false,
                cgroup_v2_writable,
            };
        }
        OsSandboxInfo {
            kind: OsSandboxKind::None,
            mechanism: "none",
            os_network_isolated: false,
            os_mount_namespace: false,
            os_user_namespace: false,
            os_fs_readonly_root: false,
            cgroup_v2_writable,
        }
    })
}

/// 在独立子进程中执行 Python 脚本。
pub fn run_python_script(policy: &ScriptPolicy, script: &str) -> Result<ScriptResult, ScriptError> {
    std::fs::create_dir_all(&policy.root).map_err(|e| ScriptError {
        code: "sandbox_io".into(),
        message: format!("创建沙箱根目录失败: {e}"),
    })?;
    let root = std::fs::canonicalize(&policy.root).unwrap_or_else(|_| policy.root.clone());
    let work = root.join(format!(
        ".studio-sandbox-{}-{}",
        std::process::id(),
        unix_nanos()
    ));
    std::fs::create_dir_all(&work).map_err(|e| ScriptError {
        code: "sandbox_io".into(),
        message: format!("创建工作目录失败: {e}"),
    })?;
    let script_path = work.join("user_script.py");
    let wrapper_path = work.join("sandbox_wrapper.py");
    std::fs::write(&script_path, script).map_err(|e| ScriptError {
        code: "sandbox_io".into(),
        message: e.to_string(),
    })?;
    std::fs::write(&wrapper_path, WRAPPER).map_err(|e| ScriptError {
        code: "sandbox_io".into(),
        message: e.to_string(),
    })?;

    let python = std::env::var("STUDIO_PYTHON").unwrap_or_else(|_| "python3".to_string());
    let os_info = os_sandbox_info();
    let mut cmd;
    match os_info.kind {
        OsSandboxKind::Bwrap => {
            cmd = Command::new("bwrap");
            cmd.args([
                "--unshare-all",
                "--die-with-parent",
                "--ro-bind",
                "/",
                "/",
                "--dev",
                "/dev",
                "--proc",
                "/proc",
                "--tmpfs",
                "/tmp",
                "--bind",
            ])
            .arg(&root)
            .arg(&root)
            .arg("--chdir")
            .arg(&root)
            .arg(&python)
            .arg("-I")
            .arg("-S")
            .arg(&wrapper_path);
        }
        OsSandboxKind::Unshare => {
            cmd = Command::new("unshare");
            cmd.args([
                "--user",
                "--net",
                "--mount",
                "--map-root-user",
                "--fork",
                "--kill-child",
            ])
            .arg(&python)
            .arg("-I")
            .arg("-S")
            .arg(&wrapper_path);
        }
        OsSandboxKind::None => {
            cmd = Command::new(&python);
            cmd.arg("-I").arg("-S").arg(&wrapper_path);
        }
    }
    cmd.current_dir(&root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &work)
        .env("TMPDIR", &work)
        .env("LANG", "C.UTF-8")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("STUDIO_SANDBOX_ROOT", &root)
        .env(
            "STUDIO_SANDBOX_ALLOWED",
            serde_json::to_string(&policy.allowed_paths).unwrap_or_else(|_| "[\".\"]".into()),
        )
        .env(
            "STUDIO_SANDBOX_WRITABLE",
            serde_json::to_string(&policy.writable_paths).unwrap_or_else(|_| "[]".into()),
        )
        .env(
            "STUDIO_SANDBOX_NETWORK",
            if policy.allow_network { "1" } else { "0" },
        )
        .env("STUDIO_SANDBOX_SCRIPT", &script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mem_bytes = policy.memory_mb.max(1).saturating_mul(1024 * 1024);
        let cpu_secs = (policy.timeout_ms / 1000).max(1) + 1;
        unsafe {
            cmd.pre_exec(move || {
                // 地址空间 / CPU / 打开文件数 / 输出文件大小上限。
                let mem = libc::rlimit {
                    rlim_cur: mem_bytes as libc::rlim_t,
                    rlim_max: mem_bytes as libc::rlim_t,
                };
                let _ = libc::setrlimit(libc::RLIMIT_AS, &mem);
                let cpu = libc::rlimit {
                    rlim_cur: cpu_secs as libc::rlim_t,
                    rlim_max: cpu_secs as libc::rlim_t,
                };
                let _ = libc::setrlimit(libc::RLIMIT_CPU, &cpu);
                let nofile = libc::rlimit {
                    rlim_cur: 32,
                    rlim_max: 32,
                };
                let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &nofile);
                let fsize = libc::rlimit {
                    rlim_cur: 64 * 1024 * 1024,
                    rlim_max: 64 * 1024 * 1024,
                };
                let _ = libc::setrlimit(libc::RLIMIT_FSIZE, &fsize);
                Ok(())
            });
        }
    }

    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| ScriptError {
        code: "spawn_failed".into(),
        message: format!("启动隔离脚本进程失败({python}): {e}"),
    })?;
    let stdout_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let stderr_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let stdout_trunc = Arc::new(AtomicBool::new(false));
    let stderr_trunc = Arc::new(AtomicBool::new(false));
    let cap = policy.max_output_bytes.max(1024);
    let out_thread = spawn_reader(
        child.stdout.take(),
        stdout_buf.clone(),
        cap,
        stdout_trunc.clone(),
    );
    let err_thread = spawn_reader(
        child.stderr.take(),
        stderr_buf.clone(),
        cap,
        stderr_trunc.clone(),
    );

    let timeout = Duration::from_millis(policy.timeout_ms.max(1));
    let mut timed_out = false;
    let mut kill_reason = None;
    let exit_code;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = status.code();
                break;
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    kill_reason = Some("timeout".into());
                    let _ = child.kill();
                    let _ = child.wait();
                    exit_code = None;
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(ScriptError {
                    code: "wait_failed".into(),
                    message: format!("等待脚本进程失败: {e}"),
                });
            }
        }
    }
    if let Some(h) = out_thread {
        let _ = h.join();
    }
    if let Some(h) = err_thread {
        let _ = h.join();
    }
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    let stdout = String::from_utf8_lossy(&stdout_buf.lock().unwrap()).into_owned();
    let stderr = String::from_utf8_lossy(&stderr_buf.lock().unwrap()).into_owned();
    let _ = std::fs::remove_dir_all(&work);
    Ok(ScriptResult {
        exit_code,
        timed_out,
        kill_reason,
        duration_ms,
        stdout,
        stderr,
        stdout_truncated: stdout_trunc.load(Ordering::Relaxed),
        stderr_truncated: stderr_trunc.load(Ordering::Relaxed),
        policy: PolicySummary {
            root: root.display().to_string(),
            allowed_paths: policy.allowed_paths.clone(),
            writable_paths: policy.writable_paths.clone(),
            allow_network: policy.allow_network,
            memory_mb: policy.memory_mb,
            timeout_ms: policy.timeout_ms,
            process_isolated: true,
            // 无 root 权限无法 setuid 到独立 OS 用户；user namespace 不等同于独立 OS 账户。
            os_user_separated: false,
            sandbox_level: if os_info.kind == OsSandboxKind::None {
                "python_policy+rlimit".to_string()
            } else if os_info.os_fs_readonly_root {
                "os_bwrap_ro_root+python_policy+rlimit".to_string()
            } else {
                "os_userns_netns_mountns+python_policy+rlimit".to_string()
            },
            mechanism: if cfg!(windows) {
                sandbox::backend_name().to_string()
            } else {
                os_info.mechanism.to_string()
            },
            os_network_isolated: os_info.os_network_isolated,
            os_mount_namespace: os_info.os_mount_namespace,
            os_user_namespace: os_info.os_user_namespace,
            os_fs_readonly_root: os_info.os_fs_readonly_root,
            cgroup_v2_writable: os_info.cgroup_v2_writable,
            cgroup_limited: false,
        },
    })
}

fn spawn_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
    buf: Arc<Mutex<Vec<u8>>>,
    cap: usize,
    truncated: Arc<AtomicBool>,
) -> Option<std::thread::JoinHandle<()>> {
    pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut b = buf.lock().unwrap();
                        let room = cap.saturating_sub(b.len());
                        if room > 0 {
                            b.extend_from_slice(&chunk[..n.min(room)]);
                        }
                        if n > room {
                            truncated.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
        })
    })
}

fn unix_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// 便捷：判断脚本是否成功（退出码 0、未超时）。
pub fn is_success(result: &ScriptResult) -> bool {
    result.exit_code == Some(0) && !result.timed_out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "studio-script-{tag}-{}-{}",
            std::process::id(),
            unix_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn runs_isolated_and_writes_only_inside_allowed_root() {
        let root = sandbox("write");
        let policy = ScriptPolicy::new(&root).writable(&["."]).timeout_ms(3000);
        let res = run_python_script(
            &policy,
            "open('out.txt','w').write('ok')\nprint(open('out.txt').read())\n",
        )
        .unwrap();
        assert!(res.exit_code == Some(0), "stderr={}", res.stderr);
        assert!(res.stdout.contains("ok"));
        assert_eq!(std::fs::read_to_string(root.join("out.txt")).unwrap(), "ok");
        assert!(res.policy.process_isolated);
        assert!(!res.policy.os_user_separated);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn denies_outside_file_network_and_subprocess() {
        let root = sandbox("deny");
        let policy = ScriptPolicy::new(&root).writable(&["."]).timeout_ms(3000);
        let r1 = run_python_script(&policy, "open('/etc/hostname','r').read()\n").unwrap();
        assert_ne!(r1.exit_code, Some(0));
        assert!(
            r1.stderr.contains("sandbox_read_denied"),
            "stderr={}",
            r1.stderr
        );
        let r2 = run_python_script(&policy, "import socket\ns=socket.socket()\n").unwrap();
        assert!(
            r2.stderr.contains("sandbox_network_denied") || r2.exit_code != Some(0),
            "stderr={}",
            r2.stderr
        );
        let r3 = run_python_script(
            &policy,
            "import subprocess\nsubprocess.Popen(['/bin/echo','hi'])\n",
        )
        .unwrap();
        assert!(
            r3.stderr.contains("sandbox_exec_denied"),
            "stderr={}",
            r3.stderr
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn enforces_memory_and_wall_clock_limits() {
        let root = sandbox("limits");
        let policy = ScriptPolicy::new(&root).timeout_ms(300).memory_mb(32);
        let t0 = Instant::now();
        let timeout = run_python_script(&policy, "while True:\n    pass\n").unwrap();
        assert!(timeout.timed_out, "{timeout:?}");
        assert!(timeout.kill_reason.as_deref() == Some("timeout"));
        assert!(t0.elapsed() < Duration::from_secs(3));
        let mem = run_python_script(
            &policy.timeout_ms(2000),
            "x = bytearray(256 * 1024 * 1024)\n",
        )
        .unwrap();
        assert_ne!(mem.exit_code, Some(0), "大内存分配应失败: {mem:?}");
        assert!(
            mem.stderr.contains("MemoryError") || mem.stderr.contains("Killed"),
            "stderr={}",
            mem.stderr
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn blocks_symlink_dir_fd_ctypes_and_listdir_escape() {
        let root = sandbox("adversarial");
        let outside = root.parent().unwrap().join(format!(
            "studio-script-outside-{}-{}.txt",
            std::process::id(),
            unix_nanos()
        ));
        std::fs::write(&outside, "secret").unwrap();
        let link = root.join("escape_link");
        #[cfg(windows)]
        let _ = &link;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let policy = ScriptPolicy::new(&root).writable(&["."]).timeout_ms(2000);
        let r_sym = run_python_script(&policy, "open('escape_link','r').read()\n").unwrap();
        assert_ne!(r_sym.exit_code, Some(0));
        assert!(
            r_sym.stderr.contains("sandbox_read_denied"),
            "stderr={}",
            r_sym.stderr
        );

        let r_dirfd = run_python_script(&policy, "import os\nfd=os.open('.', os.O_RDONLY)\nos.open('../etc/hostname', os.O_RDONLY, dir_fd=fd)\n").unwrap();
        assert_ne!(r_dirfd.exit_code, Some(0));
        assert!(
            r_dirfd.stderr.contains("sandbox_read_denied"),
            "stderr={}",
            r_dirfd.stderr
        );

        let r_osopen = run_python_script(
            &policy,
            "import os\nos.open('/etc/hostname', os.O_RDONLY)\n",
        )
        .unwrap();
        assert_ne!(r_osopen.exit_code, Some(0));
        assert!(
            r_osopen.stderr.contains("sandbox_read_denied"),
            "stderr={}",
            r_osopen.stderr
        );

        let r_list = run_python_script(&policy, "import os\nos.listdir('/etc')\n").unwrap();
        assert_ne!(r_list.exit_code, Some(0));
        assert!(
            r_list.stderr.contains("sandbox_read_denied"),
            "stderr={}",
            r_list.stderr
        );

        let r_ctypes =
            run_python_script(&policy, "import ctypes\nctypes.CDLL('libc.so.6')\n").unwrap();
        assert_ne!(r_ctypes.exit_code, Some(0));
        assert!(
            r_ctypes.stderr.contains("sandbox_exec_denied")
                || r_ctypes.stderr.contains("ModuleNotFoundError"),
            "stderr={}",
            r_ctypes.stderr
        );

        let r_spawn = run_python_script(
            &policy,
            "import os\nos.posix_spawn('/bin/true', ['true'], {})\n",
        )
        .unwrap();
        assert_ne!(r_spawn.exit_code, Some(0));
        assert!(
            r_spawn.stderr.contains("sandbox_exec_denied"),
            "stderr={}",
            r_spawn.stderr
        );

        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reports_actual_os_sandbox_level_and_blocks_network_namespace_when_available() {
        let root = sandbox("oslevel");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let policy = ScriptPolicy::new(&root)
            .timeout_ms(3000)
            .allow_network(true);
        let script = format!("import socket\ns=socket.create_connection(('127.0.0.1',{port}),timeout=0.3)\nprint('CONNECTED')\n");
        let r = run_python_script(&policy, &script).unwrap();
        assert!(r.policy.process_isolated);
        assert!(!r.policy.sandbox_level.is_empty());
        if r.policy.os_network_isolated {
            assert!(
                !r.stdout.contains("CONNECTED"),
                "OS netns 应阻断 loopback 连接: stdout={} stderr={}",
                r.stdout,
                r.stderr
            );
        }
        // 未指定 writable 时写 root 内文件仍被策略拒绝
        let rw = run_python_script(
            &ScriptPolicy::new(&root).timeout_ms(2000),
            "open('x','w').write('x')\n",
        )
        .unwrap();
        assert_ne!(rw.exit_code, Some(0));
        assert!(
            rw.stderr.contains("sandbox_write_denied"),
            "stderr={}",
            rw.stderr
        );
        drop(listener);
        let _ = std::fs::remove_dir_all(root);
    }
}
