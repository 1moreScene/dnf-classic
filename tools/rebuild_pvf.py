"""从 Citris-60 原始归档和已审查的宽屏坐标修改重建两份 PVF。"""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
import sys
import tempfile
import zlib
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
WIDE = TOOLS / "wide_audit"
sys.path.insert(0, str(TOOLS))
from wide_audit.patch_scenes import verify_scope
from reference_pvf import (
    Archive, CITRIS_SHA256, DEFAULT_KEY, WIDE_SHA256, aes_cbc, align,
    transform_tree, words,
)

# docs/pvf-script/channel.md 记录的原始频道归档，宽屏修改不涉及此文件。
CHANNEL_SHA256 = "3528e1fa92dc5b79c2fe7f65ff063b69d3f88847cc938601f3135f84436ca606"


def _read(path: Path, expected: str) -> bytes:
    """在解析或发布前校验整份归档，拒绝误用其他版本或二次修订。"""
    raw = path.read_bytes()
    actual = hashlib.sha256(raw).hexdigest()
    if actual != expected:
        raise ValueError(f"{path} 的 SHA-256 不符，预期 {expected}，实际 {actual}")
    return raw


def _edit(path: str, original: bytes, edits: list) -> bytes:
    """沿用 patch_scenes 的原始行号和字节映射，逐段核对后逆序修改。"""
    lines = original.split(b"\r\n")
    for start, before, after in reversed(edits):
        end = start + len(before)
        if start < 0 or lines[start:end] != [line.encode("latin1") for line in before]:
            raise ValueError(f"宽屏修改未匹配 {path}，原始行号 {start}")
        lines[start:end] = [line.encode("latin1") for line in after]
    return b"\r\n".join(lines)


def _replacements(archive: Archive) -> dict[str, bytes]:
    """只接受已入库的副本和城镇修改，避免同一条目重复替换。"""
    changes = {}
    for name in ("scene_changes.json", "town_changes.json"):
        for path, edits in json.loads((WIDE / name).read_bytes()).items():
            if path in changes or not path.endswith((".map", ".til", ".dgn", ".ani")):
                raise ValueError(f"重复或超出宽屏修改范围的条目 {path}")
            changes[path] = _edit(path, archive.read(path), edits)
    return changes


def _write(archive: Archive, changes: dict[str, bytes], dest: Path) -> None:
    """按 Archive::replace 的 Citris 封装保留原始头、路径、间隙和未修改正文。"""
    raw = memoryview(archive.data)
    header = bytearray(aes_cbc(raw[:64], DEFAULT_KEY))
    guid_size, _, tree_size, count, checksum = struct.unpack_from("<5I", header, 40)
    tree_start = 64 + align(guid_size, 16)
    stored = transform_tree(raw[tree_start:archive.body], DEFAULT_KEY)
    tree = bytearray(words(stored[:tree_size], checksum))
    cursor = delta = 0
    original = archive.body
    with dest.open("xb") as output:
        output.seek(archive.body)
        # 原版 50325 目录按正文偏移排列。对连续的未改条目一次复制。
        for entry in archive.entries:
            cursor += 8 + struct.unpack_from("<I", tree, cursor + 4)[0]
            length, crc, offset = struct.unpack_from("<III", tree, cursor)
            new_offset = offset + delta
            path = entry["path"].lower().replace("\\", "/")
            if path in changes:
                start = archive.body + offset
                if start < original:
                    raise ValueError(f"原归档正文重叠或顺序异常 {path}")
                output.write(raw[original:start])
                original = start + align(length, 4)
                body = changes[path]
                length = len(body)
                padded = body.ljust(align(length, 4), b"\0")
                crc = zlib.crc32(padded, entry["number"])
                output.write(words(padded, crc, encrypt=True))
                delta = output.tell() - original
            struct.pack_into("<III", tree, cursor, length, crc, new_offset)
            cursor += 12
        output.write(raw[original:])
        checksum = zlib.crc32(tree, count)
        struct.pack_into("<I", header, 56, checksum)
        output.seek(0)
        output.write(aes_cbc(bytes(header), DEFAULT_KEY, encrypt=True))
        output.write(raw[64:tree_start])
        encoded = words(tree, checksum, encrypt=True) + stored[tree_size:]
        output.write(transform_tree(encoded, DEFAULT_KEY, encrypt=True))


def rebuild(client: Path, output: Path) -> None:
    """独立重建并复读校验两份归档，保留目标目录中的其他文件。"""
    if client.resolve() == output.resolve():
        raise ValueError("输出目录不能是原始客户端目录")
    channel = _read(client / "ChannelScript.pvf", CHANNEL_SHA256)
    archive = Archive(_read(client / "Script.pvf", CITRIS_SHA256))
    changes = _replacements(archive)
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as folder:
        stage = Path(folder)
        script = stage / "Script.pvf"
        _write(archive, changes, script)
        revised = Archive(_read(script, WIDE_SHA256))
        verify_scope(archive, revised, changes)
        for path, expected in changes.items():
            if revised.read(path) != expected:
                raise ValueError(f"写回内容不符 {path}")
        channel_path = stage / "ChannelScript.pvf"
        channel_path.write_bytes(channel)
        _read(channel_path, CHANNEL_SHA256)
        for path in (script, channel_path):
            path.replace(output / path.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", type=Path, help="Citris-60 原始客户端根目录")
    parser.add_argument("output", type=Path, help="重建的 dnf-client 目录")
    args = parser.parse_args()
    rebuild(args.client, args.output)
