"""用于比对 Rust 的独立 Python NPK/IMG 读取器，不调用 Rust 解析代码。"""
from __future__ import annotations

import collections
import hashlib
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from npk_img_probe import filename_key, read_index
from version_manifest import sha256


def parse_img(data: bytes) -> dict:
    """以 struct 独立解释帧记录，保留原字段并按客户端低 16 位规则计算几何。"""
    if len(data) < 32:
        raise ValueError("IMG header truncated")
    unknown, version, count = struct.unpack_from("<3I", data, 20)
    if unknown >= 2:
        raise ValueError("unsupported IMG header field")
    if version == 1 and data[:18] == b"Neople Image File\0":
        index_bytes, index_end = None, len(data)
    elif version == 2 and data[:16] == b"Neople Img File\0":
        index_bytes = struct.unpack_from("<I", data, 16)[0]
        index_end = 32 + index_bytes
    else:
        raise ValueError("unsupported IMG header/version pair")
    if index_end > len(data) or count > (index_end - 32) // 8:
        raise ValueError("IMG index/count outside entry")
    at, body_total = 32, 0
    frames, unavailable = [], []
    for index in range(count):
        if at + 4 > index_end:
            raise ValueError("IMG field truncated")
        color = struct.unpack_from("<I", data, at)[0]
        if color == 17:
            if at + 8 > index_end:
                raise ValueError("IMG link truncated")
            target = struct.unpack_from("<I", data, at + 4)[0]
            if target >= index:
                raise ValueError("link must refer to earlier frame")
            resolved = frames[target].get("resolved", target)
            frames.append(dict(kind="link", record_offset=at, target=target, resolved=resolved))
            at += 8
            continue
        if color not in (14, 15, 16) or at + 8 > index_end:
            raise ValueError("unknown color or truncated metadata")
        compression = struct.unpack_from("<I", data, at + 4)[0]
        if compression not in (1, 5, 6):
            raise ValueError("unsupported IMG compression")
        header_bytes = 20 if compression == 1 else 36
        if at + header_bytes > index_end:
            raise ValueError("frame metadata truncated")
        fields = list(struct.unpack_from("<5I" if compression == 1 else "<9I", data, at))
        if compression == 1 and (fields[2] > 65535 or fields[3] > 65535):
            raise ValueError("compression 1 dimensions above 16-bit range are unsupported")
        width, height = fields[2] & 65535, fields[3] & 65535
        x, y = (0, 0) if compression == 1 else ((v + 32768) % 65536 - 32768 for v in fields[5:7])
        canvas_w, canvas_h = (width, height) if compression == 1 else (fields[7] & 65535, fields[8] & 65535)
        empty = compression != 1 and width == height == 1 and x == canvas_w and y == 0
        stored = fields[4] if compression == 6 else width * height * (4 if color == 16 else 2)
        if compression == 1 and color != 16:
            stored += 8
        body_at = index_end + body_total if version == 2 else at + header_bytes
        if body_at + stored > len(data):
            if version != 2 or not empty:
                raise ValueError(f"frame {index}: non-empty pixel data exceeds entry")
            unavailable.append(index)
        coordinates = None
        if compression == 1 and color != 16:
            coordinates = list(struct.unpack_from("<2I", data, body_at))
            x, y = ((v + 32768) % 65536 - 32768 for v in coordinates)
        frame = dict(kind="pixels", record_offset=at, raw_fields=fields, color=color, compression=compression,
                           width=width, height=height, declared_bytes=fields[4], trim_x=x, trim_y=y,
                           canvas_width=canvas_w, canvas_height=canvas_h, body_offset=body_at, stored_bytes=stored, empty=empty)
        if coordinates is not None:
            frame["payload_coordinates"] = coordinates
        frames.append(frame)
        at = at + header_bytes if version == 2 else body_at + stored
        body_total += stored
    if at != index_end:
        raise ValueError("IMG index/body has trailing bytes")
    if version == 2 and index_end + body_total != len(data) and not (unavailable and index_end + body_total > len(data)):
        raise ValueError("IMG payload boundary mismatch")
    return dict(version=version, unknown_20=unknown, index_bytes=index_bytes, frames=frames, unavailable_empty_payloads=unavailable)


def resolve(image: dict, index: int) -> tuple[int, dict]:
    """解析已经验证的引用链，返回根像素帧及其原索引。"""
    record = image["frames"][index]
    resolved = record["resolved"] if record["kind"] == "link" else index
    return resolved, image["frames"][resolved]


def decode_pixels(data: bytes, image: dict, index: int) -> tuple[bytes | None, bytes | None]:
    """使用 Python zlib 独立核对结束标志、全部输入消耗和精确像素长度。"""
    _, frame = resolve(image, index)
    if frame["empty"]:
        return None, None
    offset, size = frame["body_offset"], frame["stored_bytes"]
    source = data[offset:offset + size]
    expected = frame["width"] * frame["height"] * (4 if frame["color"] == 16 else 2)
    if frame["compression"] == 6:
        decoder = zlib.decompressobj()
        pixels = decoder.decompress(source, expected + 1)
        if not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
            raise ValueError("invalid zlib stream end")
    else:
        pixels = source[8:] if "payload_coordinates" in frame else source
    if len(pixels) != expected:
        raise ValueError("decoded pixel length mismatch")
    return source, pixels


def image_digest(data: bytes, image: dict) -> bytes:
    """对每个原始帧头和派生正文位置生成规范摘要，不依赖 JSON 的字段顺序。"""
    digest = hashlib.sha256(data[:32])
    for index, frame in enumerate(image["frames"]):
        offset = frame["record_offset"]
        length = 8 if frame["kind"] == "link" else 20 if frame["compression"] == 1 else 36
        resolved, pixels = resolve(image, index)
        digest.update(data[offset:offset + length])
        if "payload_coordinates" in frame:
            digest.update(struct.pack("<2I", *frame["payload_coordinates"]))
        digest.update(struct.pack("<QQIB", pixels["body_offset"], pixels["stored_bytes"], resolved, pixels["empty"]))
    return digest.digest()


def scan(client: Path) -> dict:
    """独立扫描全部实际正文和帧元数据，每个包每种像素格式优先选择非空样本。"""
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    reports, errors = [], []
    paths = sorted((p for p in client.rglob("*") if p.is_file() and p.suffix.lower() == ".npk"),
                   key=lambda p: p.relative_to(client).as_posix())
    for pack_number, path in enumerate(paths):
        relative = path.relative_to(client).as_posix()
        entry_digest, metadata_digest = hashlib.sha256(), hashlib.sha256()
        stats = collections.Counter()
        samples, unavailable = {}, {}
        images = parsed = frame_count = 0
        with path.open("rb") as stream:
            entries = read_index(stream, path.stat().st_size, key)
            for entry in entries:
                stream.seek(entry["offset"])
                data = stream.read(entry["bytes"])
                name_bytes = entry["path"].encode("cp949")
                entry_digest.update(struct.pack("<4I", entry["index"], entry["offset"], entry["bytes"], len(name_bytes)))
                entry_digest.update(name_bytes)
                entry_digest.update(hashlib.sha256(data).digest())
                if not entry["path"].lower().endswith(".img"):
                    continue
                images += 1
                try:
                    image = parse_img(data)
                except ValueError as error:
                    errors.append(dict(npk=relative, path=entry["path"], stage="img", error=str(error)))
                    continue
                parsed += 1
                frame_count += len(image["frames"])
                metadata_digest.update(struct.pack("<I", entry["index"]))
                metadata_digest.update(image_digest(data, image))
                for index, frame in enumerate(image["frames"]):
                    version = image["version"]
                    if frame["kind"] == "link":
                        stats[f"v{version}:link"] += 1
                        stats["link_backward"] += 1
                        continue
                    if frame["empty"]:
                        stats["empty_frames"] += 1
                    if frame["compression"] == 5 and frame["declared_bytes"] != frame["stored_bytes"]:
                        stats["compression_5_declared_size_not_used"] += 1
                    category = f"v{version}:color={frame['color']}:compression={frame['compression']}"
                    stats[category] += 1
                    if category not in samples or (samples[category]["empty"] and not frame["empty"]):
                        stored, pixels = decode_pixels(data, image, index)
                        samples[category] = dict(path=entry["path"], entry_index=entry["index"], frame=index,
                                                 empty=frame["empty"], stored_sha256=None if stored is None else hashlib.sha256(stored).hexdigest(),
                                                 pixel_bytes=None if pixels is None else len(pixels),
                                                 pixel_sha256=None if pixels is None else hashlib.sha256(pixels).hexdigest())
                if image["unavailable_empty_payloads"]:
                    unavailable[entry["path"]] = image["unavailable_empty_payloads"]
        reports.append(dict(path=relative, bytes=path.stat().st_size, sha256=sha256(path), entries=len(entries),
                            entries_sha256=entry_digest.hexdigest(), images=images, parsed_images=parsed, frames=frame_count,
                            metadata_sha256=metadata_digest.hexdigest(), frame_statistics=dict(stats),
                            unavailable_empty_payloads=unavailable, pixel_samples=samples))
        if (pack_number + 1) % 50 == 0:
            print(f"Python compared {pack_number + 1}/{len(paths)} NPK files", flush=True)
    return dict(schema_version=1, packs=reports, errors=errors)
