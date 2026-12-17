"""从固定来源按项目维护技能提取 CriticalHit 与 Stuck，分别校验单条归档。"""
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "dnf-client"
SCRIPT = ROOT / ".agents/skills/dnf-npk-maintenance/scripts/npk_maintenance.py"
EXE = ROOT / "raw-exe/DNF.exe"
SOURCE = "ImagePacks2/sprite_common_hiteffect.NPK"
OUTPUT = "ImagePacks2/damage_critical.npk"
SOURCE_HASH = "4e3c91a49e6eeb9da768c85c3a21d7bb0f01e84001d192736bbd311bd11f44ba"
PACK_HASH = "be8ccc4ce6e4852f72de811716268179d565b84627fadda391345c091be6c88e"


def maintain(*args):
    """调用维护技能，禁止向来源写入和覆盖既有归档。"""
    return json.loads(subprocess.check_output([sys.executable, SCRIPT, "--exe", EXE, *args]))


def prepare(source):
    """只接受已核对的同版 NPK 及既有怪物生命条资源。"""
    assert maintain("inspect", source / SOURCE)["sha256"] == SOURCE_HASH
    hud = DEST / "ImagePacks2/monster_hud_sprite_common_etc.npk"
    assert maintain("inspect", hud)["sha256"] == "17f5b0c26a1688d93600c36d8f04c6ffb93740390e6034aac67abd5f31ed8e83"
    prepare_image(source, OUTPUT, "criticalhit", PACK_HASH, "damage-resources.json")
    prepare_image(source, "ImagePacks2/hit_stuck.npk", "stuck",
                  "a27b355d42aaa019a67f3f9041a88f6f63c1c55077c545baf7a02bfa77e6e75e",
                  "stuck-resources.json")


def prepare_image(source, output, name, expected, manifest_name):
    """只重打包指定 IMG，已有归档与清单只读校验。"""
    out = DEST / output
    if not out.exists():
        maintain("repack", source / SOURCE, out, "--include", f"sprite/common/hiteffect/{name}.img",
                 "--expect-sha256", SOURCE_HASH)
    pack = maintain("inspect", out)
    assert pack["sha256"] == expected
    data = dict(schema_version=1, exe_sha256=hashlib.sha256(EXE.read_bytes()).hexdigest(),
                packages=[dict(source=SOURCE, output=output, source_sha256=SOURCE_HASH,
                               sha256=expected, entries=pack["entries"])], files=[])
    manifest = DEST / manifest_name
    if manifest.exists():
        assert json.loads(manifest.read_text("utf8")) == data
    else:
        manifest.write_text(json.dumps(data, indent=2) + chr(10), encoding="utf8")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))
