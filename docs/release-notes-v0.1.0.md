# Release Notes · v0.1.0 (draft)

> Status: **release engineering scaffold in place; not yet a tagged, verified
> release.** Per Issue #13 Phase 4, the v0.1.0 gate requires real
> `Lilia-Contact.humanoit` load times, peak RAM and FPS logs on Windows;
> those measurements belong to Phase 0–3 and are not claimed here.

## What this release bundles

| Platform | Artifact | Contents |
| --- | --- | --- |
| Linux x64 | `studio-linux-x64-<version>.tar.gz` | `studio`, `studiod` (current bin: `studio-host`), `studio-viewer`, bundled `lib/`, `hdri/`, docs |
| Windows x64 | `studio-windows-x64-<version>.zip` | portable zip; optional Inno Setup config in `installer/windows-installer.iss` |
| macOS arm64 | `studio-macos-arm64-<version>.dmg` + `AI-3D-Studio.app` | native `.app` bundle staged by `scripts/package_release.sh` |
| Cross-platform | `ai3d-studio-blender-addon-<version>.zip` | standalone GPL-3.0-or-later Blender 4.x add-on |

## Binaries

- `studio` — command-line client (crate `studio-cli`).
- `studiod` — resident host daemon. The crate currently publishes the binary
  as `studio-host`; the `studiod` rename is part of the Phase 0/4 Rust
  refactor. Packaging scripts accept either name.
- `studio-viewer` — native observation/viewport client (eframe/egui; the wgpu
  Phase 2 viewport is still pending).

## Bundled optional components

- **ThreadFit dynamic library** (`lib/`): bundled only when the FFI crate
  produces `threadfit.dll/.so/.dylib` in the checkout. The native ThreadFit
  FFI is Phase 3 work; the live path still keeps `workers/humanoit` as an
  offline reference/exporter.
- **Studio HDRI / IBL presets** (`hdri/`): bundled only when
  `resources/hdri/` is present in the packaged checkout; HDRI asset tracking
  is not yet in the clean clone.
- **Blender add-on**: separate GPL asset. It talks to the host over the public
  protocol v1 NDJSON IPC channel and does not bundle or link any Rust crate.

## Excluded from release archives

- `examples/ac03/sample/` sample asset set.
- Unreviewed private Companion / Epic / Humanoit assets, caches and credentials.
- Development worktrees, benchmarks, experiment workspaces and test fixtures.

## Protocol

Host IPC: protocol v1 NDJSON over Unix domain socket (Linux/macOS) or Windows
named pipe. Endpoint resolution follows `STUDIO_ENDPOINT` → discovery file
`<runtime>/<instance>.json` → default socket/pipe. See
`crates/studio-transport/src/lib.rs` and `sdk/python/ai3d_studio/client.py`.

## Verification status

- `scripts/verify.py` snapshot check: run on the Linux cloud host (371
  records, 0 mismatches at baseline `7fdc1ef`).
- Rust workspace tests, Python SDK tests and the add-on plain-Python unit
  tests are run by CI / locally; see `docs/reports/phase4-release.md` for the
  numbers captured in this phase.
- **Not yet verified:** real Windows/macOS packaging, GitHub Actions release
  run, installer build, real Blender add-on execution, and Phase 0–3 performance
  gates (load time, FPS, 30-minute soak).

## Upgrade / rollback

- Tag a clean rollback baseline before the major Rust refactors (Issue #13 §6).
- Portable archives are self-contained; unpack to a fresh directory to test
  side by side with earlier prototypes.
