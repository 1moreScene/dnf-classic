"""按原版快照的目录序号重放多来源选择。只在此离线维护工具内重封 NPK。"""
from __future__ import annotations

import mmap
from pathlib import Path

import npk_maintenance as npk


def source_index(path: Path, key: bytes, expected: dict) -> tuple[list[dict], bytes]:
    """先核对完整原包，再以已核实的目录范围交给严格读取器。"""
    size = path.stat().st_size
    if not 0 < size <= npk.MAX_BYTES or size != expected["bytes"]:
        raise ValueError(f"原版 NPK 大小不符：{path}")
    # 大型时装包逐个映射，返回的目录只持有各条名称、位置和摘要，及时释放正文。
    with path.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as raw:
        if len(raw) != size or npk.digest(raw) != expected["sha256"]:
            raise ValueError(f"原版 NPK SHA-256 不符：{path}")
        return _parse_snapshot(raw, key, expected["sha256"])


def _parse_snapshot(raw: mmap.mmap, key: bytes, digest: str) -> tuple[list[dict], bytes]:
    """对照已核实的站点尾缀，仅按目录覆盖区严格解析原版归档。"""
    # tools/opening_resources.py 已核对 Tutorial02。原版快照中另一个同类尾缀位于
    # TowersStoryImage，采集来源目录时也要读它。两处均逐字节核对，其他尾缀仍拒绝。
    tail = {
        "9d127a4e030d4026dba4719a1af0879b63194f9853c88146fe27b59616777f7c": 939,
        "badec13aebade07310ff6533569f57c094e6285d027e89c1d9f0a923f43093ed": 84592,
    }.get(digest)
    if tail:
        marker = b"bbs.exrpg.com\0"
        # TowersStoryImage 每满 4096 字节从标记首字符重新开始。
        block = (marker * (4096 // len(marker) + 1))[:4096]
        if raw[-tail:] != (block * (tail // len(block) + 1))[:tail]:
            raise ValueError(f"站点标记尾缀不匹配：{digest}")
        return npk.parse(raw[:-tail], key)
    return npk.parse(raw, key)


def assemble(folder: Path, key: bytes, catalog: dict, sections: list) -> bytes:
    """按配方顺序读取所选正文，沿用首个来源的 32 字节区域并复用原维护工具的封包与回读。"""
    bodies = bytearray()
    kept = []
    for name, indexes in sections:
        entries, opaque = catalog[name]
        if not kept:
            first_opaque = opaque
        with (folder / name).open("rb") as stream:
            for index in indexes:
                if type(index) is not int or not 0 <= index < len(entries):
                    raise ValueError(f"原目录序号无效：{name} #{index}")
                row = entries[index]
                if 52 + 264 * (len(kept) + 1) + len(bodies) + row["bytes"] > npk.MAX_BYTES:
                    raise ValueError(f"选择结果超过单包限制：{name}")
                stream.seek(row["offset"])
                data = stream.read(row["bytes"])
                if npk.digest(data) != row["sha256"]:
                    raise ValueError(f"核对目录后来源正文发生变化：{name} #{index}")
                kept.append(dict(row, index=len(kept), offset=len(bodies)))
                bodies.extend(data)
    if not kept:
        raise ValueError("NPK 选择不得为空")
    packed, _ = npk._assemble(memoryview(bodies), key, kept, first_opaque, kept)
    return packed
