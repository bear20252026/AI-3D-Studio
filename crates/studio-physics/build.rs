//! Phase 3 原生 ThreadFit FFI 构建脚本。
//!
//! 上游 `ThreadFit/build.py` 只支持 Windows x64 + MSVC（`cl.exe`，`/arch:AVX2`）。
//! 本脚本做跨平台 C++17 共享库构建：
//!
//! - Linux / macOS：可移植标量路径（`FIT_SCALAR`），不传入 AVX2 / NEON 专用指令；
//!   Apple Silicon 使用 scalar 回退（上游未提供 NEON SIMD 路径）。
//! - Windows x86_64：MSVC 可用 `/arch:AVX2`（与上游 `build-crowd.cmd` 一致）。
//!
//! 仅编译上游 `ThreadFit/runtime/src` 下的求解器核心（Flow / Surfaces / Crowd），
//! 不复制 `examples/ac03/sample/` 示例资产，也不打包 WASM/HTML/纹理等内容。
//!
//! 子模块缺失或源码目录不存在时，不报错退出，而是把 `TF_NATIVE_BUILD=missing`
//! 交给运行时；Rust 侧显式上报“原生库不可用”，不回退到静默假数据。

use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCES: &[&str] = &["Flow.cpp", "Surfaces.cpp", "Crowd.cpp"];

fn main() {
    let manifest = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR 由 Cargo 提供"),
    );
    let src_dir = manifest.join("../../vendor/ThreadFit/ThreadFit/runtime/src");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR 由 Cargo 提供"));
    let target = std::env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");

    println!("cargo:rerun-if-changed={}", src_dir.display());
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("build.rs").display()
    );

    let missing = !src_dir.is_dir() || SOURCES.iter().any(|n| !src_dir.join(n).is_file());
    if missing {
        println!("cargo:rustc-env=TF_NATIVE_BUILD=missing");
        println!("cargo:rustc-env=TF_NATIVE_DIR=");
        println!(
            "cargo:warning=ThreadFit 子模块源码缺失（{}），原生库标记为不可用",
            src_dir.display()
        );
        return;
    }

    for name in SOURCES {
        println!("cargo:rerun-if-changed={}", src_dir.join(name).display());
    }

    let result = if is_msvc {
        build_msvc(&src_dir, &out_dir, SOURCES)
    } else {
        build_portable(&src_dir, &out_dir, SOURCES, &target)
    };

    match result {
        Ok(library) => {
            println!("cargo:rustc-env=TF_NATIVE_BUILD=built");
            println!("cargo:rustc-env=TF_NATIVE_DIR={}", out_dir.display());
            println!("cargo:warning=ThreadFit 原生库已构建：{library}");
        }
        Err(e) => {
            println!("cargo:rustc-env=TF_NATIVE_BUILD=missing");
            println!("cargo:rustc-env=TF_NATIVE_DIR=");
            println!("cargo:warning=ThreadFit 原生库构建失败，标记为不可用：{e}");
        }
    }
}

fn cxx_compiler(target: &str) -> String {
    if let Ok(cxx) = std::env::var("CXX") {
        return cxx;
    }
    if target.contains("apple") {
        "clang++".to_string()
    } else {
        "g++".to_string()
    }
}

fn run(mut cmd: Command, label: &str) -> Result<(), String> {
    let output = cmd.output().map_err(|e| format!("{label} 无法启动：{e}"))?;
    if !output.status.success() {
        // MSVC `cl.exe` 的诊断（含 LNK 错误）走 stdout；GCC/Clang 走 stderr。
        // 两侧都并入错误信息，避免 Windows 构建失败时只拿到空 stderr。
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
            (true, true) => "(无 stdout/stderr 输出)".to_string(),
            (false, true) => stdout.into_owned(),
            (true, false) => stderr.into_owned(),
            (false, false) => format!("{stdout}\n{stderr}"),
        };
        return Err(format!("{label} 失败：{detail}"));
    }
    Ok(())
}

fn build_portable(
    src_dir: &Path,
    out_dir: &Path,
    sources: &[&str],
    target: &str,
) -> Result<String, String> {
    let cxx = cxx_compiler(target);
    let mut objs = Vec::new();

    for (i, name) in sources.iter().enumerate() {
        let obj = out_dir.join(format!("threadfit_{i}.o"));
        let mut cmd = Command::new(&cxx);
        cmd.args([
            "-std=c++17",
            "-O2",
            "-fPIC",
            "-DFIT_SCALAR",
            "-D_CRT_SECURE_NO_WARNINGS",
            "-I",
            &src_dir.to_string_lossy(),
            "-c",
            &src_dir.join(name).to_string_lossy(),
            "-o",
            &obj.to_string_lossy(),
        ]);
        run(cmd, &format!("编译 {name}"))?;
        objs.push(obj);
    }

    let lib_name = if target.contains("apple") {
        "libthreadfit_native.dylib"
    } else {
        "libthreadfit_native.so"
    };
    let lib = out_dir.join(lib_name);
    let mut link = Command::new(&cxx);
    link.args(["-shared", "-fPIC", "-O2"]);
    for obj in &objs {
        link.arg(obj);
    }
    link.args(["-o", &lib.to_string_lossy()]);
    run(link, "链接 ThreadFit 共享库")?;
    Ok(lib_name.to_string())
}

fn build_msvc(src_dir: &Path, out_dir: &Path, sources: &[&str]) -> Result<String, String> {
    let mut objs = Vec::new();

    for (i, name) in sources.iter().enumerate() {
        let obj = out_dir.join(format!("threadfit_{i}.obj"));
        let mut cmd = Command::new("cl.exe");
        // `/c` 仅编译为 .obj、不链接；缺少时 cl 会把每个 .cpp 当可执行程序链接，
        // 报 LNK1561（必须定义入口点）。
        cmd.args([
            "/nologo",
            "/c",
            "/std:c++17",
            "/O2",
            "/EHsc",
            "/MT",
            "/arch:AVX2",
            "/D_CRT_SECURE_NO_WARNINGS",
            &format!("/I{}", src_dir.display()),
            &format!("/Fo{}", obj.display()),
            &src_dir.join(name).to_string_lossy(),
        ]);
        run(cmd, &format!("编译 {name}"))?;
        objs.push(obj);
    }

    let lib_name = "threadfit_native.dll";
    let lib = out_dir.join(lib_name);
    let mut link = Command::new("cl.exe");
    link.arg("/nologo");
    link.arg("/LD");
    link.arg(format!("/Fe{}", lib.display()));
    for obj in &objs {
        link.arg(obj);
    }
    run(link, "链接 ThreadFit DLL")?;
    Ok(lib_name.to_string())
}
