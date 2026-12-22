# AI-3D-Studio Blender Add-on (GPL-3.0-or-later)

A lightweight Blender 4.x add-on that bridges Blender to the local `studiod`
host over the protocol v1 NDJSON transport (Unix domain socket on Linux/macOS,
Windows named pipe on Windows).

> **License boundary:** this directory is a standalone GPL component. It holds
> only Python add-on code and tests; it does not bundle, vendor or link any
> Rust crate. It speaks only to the host over its public IPC protocol. See
> [`LICENSE`](LICENSE).

## Features

- **Connect to Host** — protocol v1 `hello` handshake against the resolved endpoint.
- **Send to Blender** — build a JSON manifest of the selected objects, export
  the selection to glTF Binary (`.glb`) or Wavefront OBJ, then push the
  manifest + exported asset path to the host (`send_objects` method).
- **Pull from Blender** — request the latest server-side `capture`/`result`
  and load any returned image file into Blender.

## Endpoint resolution

The client resolves the host endpoint in the same order as the Rust CLI / SDK:

1. Add-on preference **Host endpoint** (explicit override);
2. `STUDIO_ENDPOINT` environment variable;
3. Discovery file `<runtime>/<instance>.json` (field `endpoint`);
4. Default:
   - Unix: `<runtime>/<instance>.sock`
   - Windows: `\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`

Runtime directory: `STUDIO_RUNTIME_DIR` > `$XDG_RUNTIME_DIR/ai3d-studio` >
`/tmp/ai3d-studio-<uid>` (Unix); `%LOCALAPPDATA%\AI-3D-Studio\run` (Windows).
The instance name defaults to `default` and can be overridden in the add-on
preferences.

## Install

### Blender 4.2+ (extension manifest)

1. Build the distributable zip (see below) or use the `studio_addon/` folder
   directly in development.
2. Blender → **Edit → Preferences → Add-ons → Install from Disk…** select the
   built zip.
3. Enable **3D View: AI-3D Studio Bridge**.

### Blender 4.0–4.1 (legacy add-on)

Copy the `studio_addon/` folder into Blender's `scripts/addons/` directory, then
enable it in **Preferences → Add-ons**. The `bl_info` block in
`studio_addon/__init__.py` declares Blender 4.0 compatibility.

## Usage

1. Start the `studiod` host (see the repository root `README.md` / `docs/`).
2. In Blender, open the **3D Viewport** → sidebar (N) → **AI-3D Studio** tab.
3. Click **Connect to Host** to verify the link.
4. Select objects, choose the export format in **Preferences**, then click
   **Send to Blender**.
5. Click **Pull from Blender** to fetch the latest host result/capture.

## Protocol envelope

Each request is one NDJSON line:

```json
{
  "protocol_version": 1,
  "request_id": "req-blender<pid>-<ns>",
  "method": "hello",
  "session_id": "optional",
  "params": { }
}
```

The response is one NDJSON line; `ok: true` carries `result`, `ok: false`
carries `error: {code, message, details}`. Reference implementations:
`crates/studio-transport/src/lib.rs`, `crates/studio-cli/src/endpoint.rs`,
`sdk/python/ai3d_studio/client.py`.

## Build the distributable zip

```bash
python3 integrations/blender-addon/scripts/build_addon.py
```

Output: `integrations/blender-addon/dist/ai3d-studio-blender-addon-<version>.zip`
(`dist/` is git-ignored). The zip contains a single top-level add-on folder
with the Python modules, `LICENSE`, `README.md` and `blender_manifest.toml`;
tests are not shipped.

## Tests (plain Python, no Blender required)

```bash
python3 -m unittest discover -s integrations/blender-addon/tests -v
```

The transport tests use a mock socket / mock pipe opener; the operator and
scene-IO tests stub `bpy`. Real in-Blender execution and the host-side asset
import endpoint are tracked as Phase 4 / follow-up items.

## Status and limitations

- The add-on is verified by plain-Python unit tests on the Linux cloud host;
  **it has not been executed inside a real Blender installation**.
- The host-side `send_objects` import endpoint and live scene synchronization
  are completed as part of Phase 4; the add-on currently sends a stable
  protocol v1 envelope and performs local export / result pull.
- No third-party Python dependency is required; only the Blender-bundled
  standard library is used.
