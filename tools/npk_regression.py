"""将原始异常 IMG 按需重打包为可迁移的回归素材，保留全部原始正文。"""
from __future__ import annotations

import argparse
import importlib.util
import json
from pathlib import Path

from npk_source_state import source_state
from version_manifest import ROOT, load_sources, sha256

RELATIVE = "ImagePacks2/sprite_monster_act8_congcong.NPK"
ENTRY = "sprite/monster/act8/congcong/congcong.img"
MANIFEST = ROOT / "docs/resources/npk-regression.json"
OUTPUT = "regression/congcong.npk"


def write_exact(path: Path, raw: bytes):
    """独占创建新文件；重复生成只接受逐字节相同的已有内容。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        if path.read_bytes() != raw:
            raise ValueError(f"已有输出不同，保留原文件：{path}")
        return
    with path.open("xb") as output:
        output.write(raw)


def build(source: Path, output: Path) -> dict:
    """核对原包版本，通过维护技能只选出异常 IMG，不复制完整来源 NPK。"""
    original = source_state()["originals"][RELATIVE]
    if dict(bytes=source.stat().st_size, sha256=sha256(source)) != original:
        raise ValueError("需要原始版本 NPK；已删除条目的来源请通过 --source 指定原包备份")
    script = ROOT / ".agents/skills/dnf-npk-maintenance/scripts/npk_maintenance.py"
    spec = importlib.util.spec_from_file_location("citris_npk_maintenance", script)
    maintenance = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(maintenance)
    raw, plan = maintenance.rebuild(maintenance.read_bytes(source),
                                    maintenance.filename_key(ROOT / "raw-exe/DNF.exe"), include=[ENTRY])
    report = dict(schema_version=1, packages=[dict(source=RELATIVE, output=OUTPUT,
                  before=plan["before"], after=plan["after"], opaque_sha256=plan["opaque_sha256"], retained=plan["retained"])])
    manifest = (json.dumps(report, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    # 所有已有输出先核对完毕，避免清单冲突时留下部分新输出。
    for path, body in ((output / OUTPUT, raw), (MANIFEST, manifest)):
        if path.exists() and path.read_bytes() != body:
            raise ValueError(f"已有输出不同，保留原文件：{path}")
    write_exact(output / OUTPUT, raw)
    write_exact(MANIFEST, manifest)
    return report


def main() -> int:
    """从原始安装包或明确指定的备份生成回归素材，不修改安装目录。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "dnf-client")
    args = parser.parse_args()
    source = args.source or load_sources()["client"] / RELATIVE
    print(json.dumps(build(source, args.output), ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError) as error:
        raise SystemExit(str(error))
