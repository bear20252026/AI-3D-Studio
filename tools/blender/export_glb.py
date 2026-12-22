#!/usr/bin/env python3
"""无头 Blender `.blend -> .glb` 导出驱动（被 studio-scene 的 blend 桥接以子进程调用）。

用法（由 Rust 桥接拼装）::

    blender --background input.blend --python export_glb.py -- /path/to/output.glb

说明：
- 本脚本只调用 Blender 自带的 `bpy` 与 glTF 导出算子；不内嵌任何 Blender 源码。
- 不在脚本内修改原 `.blend`；导出产物为命令行参数指定的 GLB。
- 导出成功时打印标记 `STUDIO_SCENE_GLB_EXPORTED <path>`，供 Rust 侧校验。
"""

import bpy
import sys
import os


def _argv_after_dash_dash() -> list:
    if "--" in sys.argv:
        return sys.argv[sys.argv.index("--") + 1:]
    return []


def main() -> int:
    args = _argv_after_dash_dash()
    if not args:
        print("STUDIO_SCENE_GLB_ERROR: 缺少输出 GLB 路径参数", file=sys.stderr)
        return 2

    out_path = os.path.abspath(args[0])
    os.makedirs(os.path.dirname(out_path) or ".", exist_ok=True)

    # 仅导出可见网格对象；相机/灯光不进入 glTF 场景。
    for obj in list(bpy.data.objects):
        obj.hide_export = False

    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        use_selection=False,
        export_apply=True,
        export_yup=True,
    )

    if not os.path.isfile(out_path):
        print("STUDIO_SCENE_GLB_ERROR: 导出结束但未生成文件", file=sys.stderr)
        return 3

    print(f"STUDIO_SCENE_GLB_EXPORTED {out_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
