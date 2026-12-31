"""从原版 Citris-60 重建仓库未跟踪的图像包与音频包，包括本次快照中保留的旧包。"""
from __future__ import annotations

import argparse
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / ".agents/skills/dnf-npk-maintenance/scripts"))
import npk_maintenance as npk
import npk_selection

RECIPES = ROOT / "docs/resources/rebuild/packs"
BASELINE = ROOT / "docs/versions/citris60-1.1.0.json"
FOLDERS = ("ImagePacks2", "SoundPacks")
TRACKED = "ImagePacks2/pvp_90cn.npk"
HEADER = "output\tsha256\tsections"


def _sources() -> dict[str, dict]:
    """直接沿用仓库内的原版来源快照。安装目录不需要工作区的配置或构建产物。"""
    return {r["path"]: r for r in json.loads(BASELINE.read_bytes())["files"]
            if r["source"] == "client" and r["path"].lower().endswith(".npk")}


def _pack_name(name: str) -> bool:
    """限定为一个 NPK 文件名，拒绝跨目录、盘符及 Windows 数据流。"""
    return isinstance(name, str) and bool(re.fullmatch(r'[^/\\:\x00-\x1f]+\.npk', name, re.I))


def _read_plan(folder: str, sources: dict) -> dict:
    """按输出文件核对配方，源包序号为零起算，条目不能在此处排序或按名称合并。"""
    recipe = RECIPES / f"{folder}.tsv"
    lines = recipe.read_text(encoding="utf-8").splitlines()
    if len(lines) < 2 or lines[0] != HEADER:
        raise ValueError(f"缺少 NPK 选择记录或表头不符：{recipe}")
    packs = {}
    names = set()
    for number, line in enumerate(lines[1:], 2):
        name, digest, data = line.split("\t")
        sections = json.loads(data)
        if (not _pack_name(name) or name.casefold() in names
                or f"{folder}/{name}".casefold() == TRACKED.casefold()
                or not re.fullmatch("[0-9a-f]{64}", digest)
                or not isinstance(sections, list) or not sections):
            raise ValueError(f"输出包记录无效或重复：{recipe}:{number}")
        names.add(name.casefold())
        for pair in sections:
            if not isinstance(pair, list) or len(pair) != 2:
                raise ValueError(f"选择记录格式错误：{recipe}:{number}")
            source, indexes = pair
            if (not _pack_name(source) or f"{folder}/{source}" not in sources
                    or not isinstance(indexes, list) or not indexes
                    or any(type(i) is not int or i < 0 for i in indexes)):
                raise ValueError(f"来源包或选择序号无效：{recipe}:{number} {source}")
        packs[name] = digest, sections
    return packs


def rebuild(client: Path, output: Path) -> None:
    """从原始安装目录重建两个目录的所有配方包，保留其他文件，禁止覆盖。"""
    client = client.resolve(strict=True)
    output = output.resolve()
    if output.is_relative_to(client) or client.is_relative_to(output):
        raise ValueError("重建目录不得与来源目录重叠")
    sources = _sources()
    plans = {folder: _read_plan(folder, sources) for folder in FOLDERS}
    key = npk.filename_key(ROOT / "raw-exe/DNF.exe")
    for folder, packs in plans.items():
        target = output / folder
        if target.is_symlink() or not target.resolve().is_relative_to(output):
            raise ValueError(f"不能写入符号链接目录：{target}")
        for name in packs:
            path = target / name
            if path.exists() or path.is_symlink():
                raise FileExistsError(path)

    # 每个原包只做一次完整核对与解析。跨包合并时只重读选中的正文，避免缓存整套来源。
    catalog = {}
    for folder, packs in plans.items():
        needed = {source for _, sections in packs.values() for source, _ in sections}
        catalog[folder] = {}
        for name in sorted(needed):
            path = client / folder / name
            if not path.resolve().is_relative_to(client):
                raise ValueError(f"来源包超出原始客户端目录：{path}")
            catalog[folder][name] = npk_selection.source_index(path, key, sources[f"{folder}/{name}"])
    for folder, packs in plans.items():
        target = output / folder
        target.mkdir(parents=True, exist_ok=True)
        for name, (digest, sections) in packs.items():
            data = npk_selection.assemble(client / folder, key, catalog[folder], sections)
            if npk.digest(data) != digest:
                raise ValueError(f"重建 NPK 摘要不符：{folder}/{name}")
            npk.write_new(target / name, data)


def _capture_folder(client: Path, workspace: Path, folder: str, sources: dict, key: bytes) -> str:
    """核对编码名称、正文摘要和首包保留区，按工作区实际顺序记录原版目录序号。"""
    owners = defaultdict(list)
    regions = {}
    for path, expected in sorted(sources.items()):
        if not path.startswith(folder + "/"):
            continue
        name = Path(path).name
        entries, regions[name] = npk_selection.source_index(client / path, key, expected)
        for entry in entries:
            owners[entry["encoded_name"], entry["sha256"]].append((name, entry["index"]))

    lines = [HEADER]
    for pack in sorted((workspace / folder).rglob("*")):
        if pack.suffix.lower() != ".npk" or pack.relative_to(workspace).as_posix() == TRACKED:
            continue
        if pack.parent != workspace / folder or not _pack_name(pack.name):
            raise ValueError(f"不支持的输出包路径：{pack}")
        raw = npk.read_bytes(pack)
        entries, opaque = npk.parse(raw, key)
        sections = []
        for row in entries:
            candidates = owners[row["encoded_name"], row["sha256"]]
            if not sections:
                candidates = [(s, i) for s, i in candidates if regions[s] == opaque]
            if not candidates:
                raise ValueError(f"原版无匹配条目或保留区：{pack} #{row['index']} {row['path']}")
            # 仅当原名和正文逐字节相同才可能有多个来源。优先延续当前源包，其次按路径排序。
            source, index = next((v for v in candidates if sections and v[0] == sections[-1][0]),
                                 candidates[0])
            if not sections or sections[-1][0] != source:
                sections.append([source, []])
            sections[-1][1].append(index)
        if not sections:
            raise ValueError(f"空输出包：{pack}")
        lines.append("\t".join((pack.name, npk.digest(raw),
                                json.dumps(sections, ensure_ascii=False, separators=(",", ":")))))
    if len(lines) == 1:
        raise ValueError(f"没有可记录的 NPK：{workspace / folder}")
    return "\n".join(lines) + "\n"


def capture(client: Path, workspace: Path, directory: Path) -> None:
    """维护配方时显式传入完整工作区与新目录，只写索引及摘要，不覆盖原有清单。"""
    client, workspace, directory = client.resolve(), workspace.resolve(), directory.resolve()
    if directory.is_relative_to(client) or directory.is_relative_to(workspace):
        raise ValueError("配方不得写入客户端目录")
    key = npk.filename_key(ROOT / "raw-exe/DNF.exe")
    sources = _sources()
    plans = {f: _capture_folder(client, workspace, f, sources, key) for f in FOLDERS}
    directory.mkdir(parents=True, exist_ok=True)
    for folder, plan in plans.items():
        with (directory / f"{folder}.tsv").open("x", encoding="utf-8", newline="\n") as stream:
            stream.write(plan)


def main() -> None:
    """默认重建。仅维护者显式指定采集目录时更新配方副本。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path, required=True, help="原始 Citris-60 目录")
    parser.add_argument("--output", type=Path, required=True, help="新客户端目录，采集时为新配方目录")
    parser.add_argument("--capture-from", type=Path, help="只采集给定 dnf-client 下的 NPK 选择记录")
    args = parser.parse_args()
    if args.capture_from:
        capture(args.client, args.capture_from, args.output)
    else:
        rebuild(args.client, args.output)


if __name__ == "__main__":
    main()
