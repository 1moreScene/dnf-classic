"""只读指定版本的 90cn 客户端，离线导出决斗场实际使用的帧。"""
from __future__ import annotations

import argparse
import json
import struct
import zlib
from pathlib import Path

import npk_maintenance as npk


ROOT = Path(__file__).resolve().parents[4]
OUTPUT = "ImagePacks2/pvp_90cn.npk"
MANIFEST = "pvp-90cn-resources.json"
CLIENT_SHA256 = "02bac039e3ed8e4a78ffce86b26a13b4e85e21d321a4862a9344156f6fe54b68"
# 列表下标即输出帧号。来源包含别的玩法和大幅背景，只选择本次绘制使用的帧。
SOURCES = (
    ("ImagePacks2/sprite_interface2_pvp02_revision.NPK",
     "8ac3e10b55e32446ffa7e47473e742c70c14cee8c259e2ca49e7ae1beacb003e",
     "sprite/interface2/pvp02/revision/revision.img", list(range(10))),
    ("ImagePacks2/sprite_interface2_pvp_pvp_tournament02.NPK",
     "57941a50b1e85d8692c4bf35a76d7a6c8da1067d5f383379489f512077b7df05",
     "sprite/interface2/pvp/pvp_tournament02/pvp_tournament02.img",
     [0, 1, 6, 7, 10, 11, 12, 13, 14, 17, 18, 19, 28, 29, 30, 31,
      44, 45, 46, 47, 48, 49, 50, 51, 53, 54]),
)


def extract_pixels(atlas, bounds, color, width, height):
    """按图集矩形取原始像素字节，旋转存储的帧逆时针还原，不转色、不重采样。"""
    kind, w, h, pixels = atlas
    x, y, right, bottom, rotated = bounds
    size = (height, width) if rotated else (width, height)
    if (kind != color or rotated not in (0, 1) or (right - x, bottom - y) != size
            or right > w or bottom > h):
        raise ValueError("invalid 90cn atlas rectangle")
    stride = {14: 2, 16: 4}[kind]
    raw = bytearray()
    for row in range(height):
        for col in range(width):
            u, v = (right - 1 - row, y + col) if rotated else (x + col, y + row)
            at = (v * w + u) * stride
            raw.extend(pixels[at:at + stride])
    return bytes(raw)


def select_frames(data, selected):
    """限已核对的两份 IMG。v5 的独立帧保留压缩正文，图集帧转为 v2。"""
    magic, index_size, flag, version, count = struct.unpack_from("<16s4I", data)
    if magic != b"Neople Img File\0" or flag != 0:
        raise ValueError("unexpected 90cn IMG header")
    sheets, total, reserved = struct.unpack_from("<3I", data, 32)
    if version != 5 or total != len(data) or reserved != 0:
        raise ValueError("unexpected 90cn IMG version or length")
    cursor = 44 + 28 * sheets
    index_end = cursor + index_size
    body = index_end
    atlases = []
    for i in range(sheets):
        mode, kind, number, size, length, w, h = struct.unpack_from("<7I", data, 44 + i * 28)
        pixels = zlib.decompress(data[body:body + size])
        body += size
        if mode != 1 or number != i or len(pixels) != length or length != w * h * {14: 2, 16: 4}[kind]:
            raise ValueError("invalid 90cn atlas data")
        atlases.append((kind, w, h, pixels))

    frames = {}
    for i in range(count):
        color, compression, width, height, size, *geometry = struct.unpack_from("<9I", data, cursor)
        cursor += 36
        if compression == 6:
            payload = data[body:body + size]
            body += size
        elif compression == 7:
            _, sheet, *bounds = struct.unpack_from("<7I", data, cursor)
            cursor += 28
            if i not in selected:
                continue
            payload = zlib.compress(extract_pixels(atlases[sheet], bounds, color, width, height))
        else:
            raise ValueError("unexpected 90cn frame encoding")
        if i in selected:
            record = struct.pack("<9I", color, 6, width, height, len(payload), *geometry)
            frames[i] = record, payload
    if cursor != index_end or body != total or len(frames) != len(selected):
        raise ValueError("90cn frame selection or boundary mismatch")
    records, bodies = zip(*(frames[i] for i in selected))
    return (struct.pack("<16s4I", magic, 36 * len(records), flag, 2, len(records))
            + b"".join(records) + b"".join(bodies))


def build(client):
    """核对版本和来源摘要，沿用维护工具的目录生成及回读检查，记录新旧 IMG 对应关系。"""
    if npk.digest(npk.read_bytes(client / "DNF.exe")) != CLIENT_SHA256:
        raise ValueError("90cn client version mismatch")
    key = npk.filename_key(ROOT / "raw-exe/DNF.exe")
    bodies = bytearray()
    entries, candidates = [], {}
    opaque = None
    for source, digest, path, frames in SOURCES:
        raw = npk.read_bytes(client / source)
        if npk.digest(raw) != digest:
            raise ValueError(f"90cn NPK version mismatch: {source}")
        rows, region = npk.parse(raw, key)
        if opaque is None:
            opaque = region
        row, = [r for r in rows if r["path"] == path]
        start = row["offset"]
        output = select_frames(raw[start:start + row["bytes"]], frames)
        entries.append(dict(row, index=len(entries), offset=len(bodies),
                            bytes=len(output), sha256=npk.digest(output)))
        bodies.extend(output)
        candidates[path] = [dict(source=source, source_sha256=digest, sha256=row["sha256"],
                                 source_frames=frames)]
    archive, plan = npk._assemble(bodies, key, entries, opaque, entries)
    package = dict(output=OUTPUT, sha256=npk.digest(archive),
                   entries=[item["after"] for item in plan["retained"]])
    manifest = dict(schema_version=1, exe_sha256=npk.EXE_SHA256, source_exe_sha256=CLIENT_SHA256,
                    packages=[package], files=[], image_candidates=candidates)
    return archive, manifest


def main():
    """只创建新文件，--check 时重建到内存并核对现有包和清单。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path, default=Path(r"D:\地下城与勇士"))
    parser.add_argument("--output", type=Path, default=ROOT / "dnf-client")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    archive, manifest = build(args.client)
    package = args.output / OUTPUT
    report = args.output / MANIFEST
    if args.check:
        if package.read_bytes() != archive or json.loads(report.read_bytes()) != manifest:
            raise ValueError("90cn PVP package or manifest mismatch")
    else:
        if package.exists() or report.exists():
            raise FileExistsError("90cn PVP output already exists")
        package.parent.mkdir(parents=True, exist_ok=True)
        npk.write_new(package, archive)
        npk.write_receipt(report, manifest, new=True)
    print(OUTPUT, len(archive), npk.digest(archive))


if __name__ == "__main__":
    main()
