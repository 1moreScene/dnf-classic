"""按 UltimateSkillCutScene.etc 和实际 ANI 的 IMG 引用重建技能插图包。"""
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests"))
from reference_ani import parse
from reference_pvf import Archive
from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources

TABLE = "etc/ultimateskillcutscene.etc"


def prepare():
    """脚本直接读取项目 PVF，维护脚本只从 Citris-60 原包选取引用的 IMG。"""
    output = ROOT / "dnf-client"
    pvf = Archive.open(output / "Script.pvf")
    table = pvf.read(TABLE)
    paths = re.findall(r"\[ANI FILE\]\s+`([^`]+)`", table.decode("utf-8-sig"))
    scripts = {TABLE: table}
    images = set()
    for path in sorted({path.lower() for path in paths}):
        scripts[path] = pvf.read(path)
        for image in parse(scripts[path])["image_paths"]:
            images.add("sprite/" + image["text"].lower())
    if not images or len(paths) != table.count(b"[SKILL INDEX]"):
        raise ValueError("技能插图表与 ANI 引用不完整")
    report = build(load_sources()["client"], output, images, "skill-cutscene-resources.json",
                   [dict(path=p, bytes=len(raw), sha256=sha(raw)) for p, raw in scripts.items()],
                   prefix="skill_cutscene", refresh_manifest=True)
    print(len(paths), "项", len(images), "个 IMG", len(report["packages"]), "个按需包")


if __name__ == "__main__":
    prepare()
