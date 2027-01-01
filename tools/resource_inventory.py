"""资源总表的读写与独立核对。正常构建只读总表，维护采集另行指定新文件。"""
from __future__ import annotations

import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess
from typing import NamedTuple

from version_manifest import ROOT, sha256

BASE = ROOT / "docs/resources/rebuild"
TABLE = BASE / "resources.tsv"
LOCAL = {"DNF.cfg", "DNF.cfg.lock"}
DIALOG_FAMILY = "MSungPRC-Xbold"
DIALOG_FONT = f"Fonts/{DIALOG_FAMILY}.otf"
DIALOG_PROFILE = "npc-dialog-font.json"
WARROOM_CAPTIONS = "native/warroom-zh.str"
FONT_NAMES = {"Fonts/SimSun.ttc": "ui-font.json", DIALOG_FONT: DIALOG_PROFILE}
COLUMNS = ("path", "producer", "bytes", "sha256")


class Asset(NamedTuple):
    """记录生成途径、字节数、摘要。ui-font.json 不计额外字体的本机路径。"""
    producer: str
    size: int
    digest: str


def fingerprint(name: str, path: Path) -> tuple[int, str]:
    """二进制按原字节核对。字体配置单独剔除本机字段，其余内容仍须匹配。"""
    if name == "ui-font.json":
        from rebuild_manifests import without_local_path
        body = without_local_path(path.read_bytes())
        return len(body), hashlib.sha256(body).hexdigest()
    return path.stat().st_size, sha256(path)


def inventory(table: Path = TABLE) -> dict[str, Asset]:
    """检查跨平台同名冲突、路径越界和字体来源，避免任意文件被选作仓库输入。"""
    records, seen = {}, set()
    with table.open(encoding="utf-8", newline="") as stream:
        rows = csv.reader(stream, delimiter="\t")
        if tuple(next(rows, ())) != COLUMNS:
            raise ValueError(f"资源表头不符 {table}")
        for name, producer, size, digest in rows:
            if (name.casefold() in seen or name in LOCAL or re.search(r"[\\:\x00-\x1f]", name)
                    or any(part in {"", ".", ".."} for part in name.split("/"))
                    or producer not in {"git", "manifest", "files", "pvf", "packs", "font", "regression"}
                    or not size.isdecimal() or not re.fullmatch("[0-9a-f]{64}", digest)
                    or (producer == "font") != (name in FONT_NAMES)
                    or (producer == "git" and not git_asset(name))):
                raise ValueError(f"资源表路径、来源或摘要无效 {name}")
            seen.add(name.casefold())
            records[name] = Asset(producer, int(size), digest)
    if not FONT_NAMES.keys() <= records.keys():
        raise ValueError("总表缺少额外字体的摘要")
    return records


def git_asset(name: str) -> bool:
    """只接受项目维护的词条表、宽屏与触控补图和已有决斗场资源。"""
    return name in {"ImagePacks2/pvp_90cn.npk", "pvp-90cn-resources.json",
                    "native/ui-numbered-override.str", WARROOM_CAPTIONS,
                    "native/wide-tiles.json", "native/wide-gate-tiles.json",
                    "native/wide-left.npk", "native/wide-upper.npk", "native/wide-cutscene.npk"} or bool(
        re.fullmatch(r"native/touch-pad/[\w-]+\.png", name))


def verify_tree(folder: Path, records: dict[str, Asset], missing: set[str]) -> None:
    """按实际路径双向比对临时目录，除已声明缺失的外部字体外不允许增删。"""
    if missing - FONT_NAMES.keys():
        raise ValueError(f"非法缺项 {missing}")
    names = {path.relative_to(folder).as_posix() for path in folder.rglob("*") if path.is_file()}
    wanted = records.keys() - missing
    if names != wanted:
        raise ValueError(f"资源路径有差异，缺少 {sorted(wanted - names)}，多出 {sorted(names - wanted)}")
    for name in sorted(names):
        path = folder / name
        if path.is_symlink() or fingerprint(name, path) != records[name][1:]:
            raise ValueError(f"重建结果与资源总表不符 {name}")


def capture(workspace: Path, destination: Path) -> None:
    """用已审查的工作区生成独立验收基线，不允许从源目录带入个人配置。"""
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--", "dnf-client"], cwd=ROOT)
    names = {s.removeprefix("dnf-client/") for s in tracked.decode().split("\0") if s}
    if not all(map(git_asset, names)):
        raise ValueError("仓库内有未审查的资源或字体")
    producers = {name: "git" for name in names}
    producers.update(dict.fromkeys(FONT_NAMES, "font"))
    producers.update({"Script.pvf": "pvf", "ChannelScript.pvf": "pvf", "regression/congcong.npk": "regression"})
    for directory, filename, kind in (("", "files/files.tsv", "files"), ("ImagePacks2/", "packs/ImagePacks2.tsv", "packs"),
                                      ("SoundPacks/", "packs/SoundPacks.tsv", "packs")):
        for line in (BASE / filename).read_text("utf-8").splitlines()[1:]:
            producers[directory + line.split("\t", 1)[0]] = kind
    producers.update(dict.fromkeys(json.loads((BASE / "manifests.json").read_bytes()), "manifest"))
    actual = {p.relative_to(workspace).as_posix() for p in workspace.rglob("*") if p.is_file()} - LOCAL
    if actual != producers.keys():
        raise ValueError(f"工作区与资源来源不符 {sorted(actual ^ producers.keys())}")
    with destination.open("x", encoding="utf-8", newline="") as stream:
        rows = csv.writer(stream, delimiter="\t", lineterminator="\n")
        rows.writerow(COLUMNS)
        for name in sorted(producers):
            rows.writerow((name, producers[name], *fingerprint(name, workspace / name)))


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--capture-from", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    capture(args.capture_from, args.output)
