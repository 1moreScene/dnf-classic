"""重建客户端 JSON。保存选择与顺序，按实际 PVF 和 NPK 重算脚本、条目和整包摘要。"""
from __future__ import annotations

import hashlib
import io
import json
from pathlib import Path
import re
import sys

from npk_img_probe import filename_key, read_index
from version_manifest import ROOT

sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive

PLAN = ROOT / "docs/resources/rebuild/manifests.json"
TRACKED = "pvp-90cn-resources.json"


def without_local_path(body: bytes) -> bytes:
    """额外字体的安装位置只存在于本机，保留其他所有字段、顺序与固定字体摘要。"""
    data = json.loads(body)
    for face in data["faces"]:
        if face.get("source_kind") == "additional-local-font":
            face.pop("source_path", None)
    return encode("ui-font.json", data)


def encode(name: str, data: dict) -> bytes:
    """保持现有生成器的字段顺序、缩进、转义和 LF 换行。"""
    return (json.dumps(data, indent=2, ensure_ascii=name != "ui-resources.json") + "\n").encode()


class Scripts:
    """同一条脚本可被多个清单引用。原版、宽屏版的读取结果分开复用。"""

    def __init__(self, client: Path, output: Path):
        """两份 PVF 均由本次构建提供，频道清单记录整个频道归档的摘要。"""
        self.archives = (Archive.open(client / "Script.pvf"), Archive.open(output / "Script.pvf"))
        self.channel = output / "ChannelScript.pvf"
        self.cache = {}

    def info(self, path: str, wide: bool) -> dict:
        """只缓存摘要与长度，避免所有脚本正文常驻内存。"""
        if (path, wide) not in self.cache:
            raw = self.channel.read_bytes() if path == self.channel.name else self.archives[wide].read(path)
            self.cache[path, wide] = dict(path=path, sha256=hashlib.sha256(raw).hexdigest(),
                                          bytes=len(raw), size=len(raw))
        return self.cache[path, wide]

    def capture(self, items: list | dict) -> dict:
        """按清单原先记录的内容选择版本。仅记录路径、列名与宽屏差异。"""
        if isinstance(items, dict):
            rows = [dict(path=k, sha256=v) for k, v in items.items()]
            columns = None
        else:
            rows, columns = items, list(items[0])
        paths, wide = [], []
        for row in rows:
            path = row["path"]
            paths.append(path)
            if row["sha256"] != self.info(path, False)["sha256"]:
                if row["sha256"] != self.info(path, True)["sha256"]:
                    raise ValueError(f"脚本摘要不匹配 {path}")
                wide.append(path)
        return dict(paths=paths, columns=columns, wide=wide)

    def materialize(self, spec: dict) -> list | dict:
        """保留原清单的映射或行表形式，逐项从所选版本恢复。"""
        wide = set(spec["wide"])
        rows = (self.info(path, path in wide) for path in spec["paths"])
        if spec["columns"] is None:
            return {row["path"]: row["sha256"] for row in rows}
        return [{k: row[k] for k in spec["columns"]} for row in rows]


def package_info(root: Path, pack: dict, key: bytes) -> list[dict]:
    """按原始索引顺序读取实际包，保留路径大小写、偏移、原始序号和长度。"""
    name = pack.get("output") or pack["path"]
    if not re.fullmatch(r"(?:ImagePacks2|SoundPacks)/[^/\\:]+\.npk", name, re.I):
        raise ValueError(f"无效的 NPK 路径 {name}")
    data = (root / name).read_bytes()
    pack["sha256"] = hashlib.sha256(data).hexdigest()
    rows = read_index(io.BytesIO(data), len(data), key)
    for row in rows:
        start = row["offset"]
        row["sha256"] = hashlib.sha256(memoryview(data)[start:start + row["bytes"]]).hexdigest()
    return rows


def describe_entries(entries: list | dict, rows: list[dict]) -> dict:
    """清单有路径列表、映射、记录表三种布局，部分列表按路径排列。"""
    if isinstance(entries, dict):
        return dict(mode="map")
    if not entries or isinstance(entries[0], str):
        return dict(mode="names", sort=entries != [row["path"] for row in rows])
    spec = dict(mode="rows", columns=list(entries[0]))
    if "source" in spec["columns"]:
        spec["sources"] = [entry["source"] for entry in entries]
    return spec


def materialize_entries(spec: dict, rows: list[dict]) -> list | dict:
    """恢复每包的字段排列和跨包来源，按要求排序，不改变 NPK 实际索引。"""
    if spec["mode"] == "map":
        return {row["path"]: row["sha256"] for row in rows}
    if spec["mode"] == "names":
        names = [row["path"] for row in rows]
        return sorted(names) if spec["sort"] else names
    if spec["mode"] != "rows":
        raise ValueError(f"未知 NPK 清单类型 {spec['mode']}")
    if "sources" in spec:
        for row, source in zip(rows, spec["sources"], strict=True):
            row["source"] = source
    return [{k: row[k] for k in spec["columns"]} for row in rows]


def process(data: dict, scripts: Scripts, output: Path, key: bytes, *, capture: bool) -> None:
    """采集时核对重放结果，构建时只读取仓库配方和本次产物。"""
    items = data.get("scripts")
    # 物品说明清单的 missing_icons 属于缺口说明，不是脚本摘要表。
    if items and not (isinstance(items, dict) and "missing_icons" in items):
        spec = scripts.capture(items) if capture else items
        result = scripts.materialize(spec)
        if capture and result != items:
            raise ValueError("脚本记录重建不一致")
        data["scripts"] = spec if capture else result
    for pack in data.get("packages", []):
        expected = pack["sha256"]
        rows = package_info(output, pack, key)
        if capture and expected != pack["sha256"]:
            raise ValueError(f"包摘要不一致 {pack.get('output') or pack['path']}")
        if "entries" not in pack:
            row, = rows
            pack["image"], pack["image_sha256"] = row["path"], row["sha256"]
        else:
            items = pack["entries"]
            spec = describe_entries(items, rows) if capture else items
            result = materialize_entries(spec, rows)
            if capture and result != items:
                raise ValueError(f"包目录重建不一致 {pack.get('output') or pack['path']}")
            pack["entries"] = spec if capture else result
        if capture:
            pack["sha256"] = None


def capture(client: Path, workspace: Path, destination: Path) -> None:
    """仅供维护者采集已核对的工作区，写入新配方，不带本机路径和资源正文。"""
    scripts = Scripts(client, workspace)
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    plans = {}
    for file in sorted(workspace.glob("*.json")):
        if file.name == TRACKED:
            continue
        body = file.read_bytes()
        if file.name == "ui-font.json":
            body = without_local_path(body)
        data = json.loads(body)
        if encode(file.name, data) != body:
            raise ValueError(f"清单格式变化 {file.name}")
        process(data, scripts, workspace, key, capture=True)
        plans[file.name] = data
    with destination.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(plans, stream, ensure_ascii=False, indent=1)
        stream.write("\n")


def rebuild(client: Path, output: Path) -> None:
    """从空白清单集重建，任何同名目标已存在均报错。"""
    scripts = Scripts(client, output)
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    for name, data in json.loads(PLAN.read_bytes()).items():
        if name == TRACKED or not re.fullmatch(r"[\w-]+\.json", name):
            raise ValueError(f"无效清单路径 {name}")
        process(data, scripts, output, key, capture=False)
        with (output / name).open("xb") as stream:
            stream.write(encode(name, data))


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path, required=True, help="原始 Citris-60 目录")
    parser.add_argument("--capture-from", type=Path, required=True, help="已核验的项目 dnf-client")
    parser.add_argument("--output", type=Path, required=True, help="未创建的配方文件")
    args = parser.parse_args()
    capture(args.client, args.capture_from, args.output)
