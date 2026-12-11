"""只读核对 Citris 60 NPK 索引与 IMG 头，记录同版本 EXE 格式调研证据。"""
from __future__ import annotations

import argparse
import collections
import hashlib
import json
import struct
import zlib
from pathlib import Path

from exe_disasm import ROOT, load_pe
from version_manifest import load_sources, sha256

EXE_HASH = "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"


def filename_key(exe: Path) -> bytes:
    """从固定 EXE 的实际指针及 UTF-16 表取低字节，不引用外部实现。"""
    data, _, _, offset = load_pe(exe)
    if hashlib.sha256(data).hexdigest() != EXE_HASH:
        raise ValueError("EXE hash does not match the researched baseline")
    address = struct.unpack_from("<I", data, offset(0x107D714))[0]
    start = offset(address)
    return bytes(data[start + i * 2] for i in range(256))


def read_index(stream, size: int, key: bytes) -> list[dict]:
    """按 0x00B81BB0 核实的布局读取目录，并验证所有条目的文件范围。"""
    if len(key) != 256:
        raise ValueError("NPK filename key must have 256 low bytes")
    header = stream.read(20)
    if len(header) != 20 or header[:16] != b"NeoplePack_Bill\0":
        raise ValueError("invalid NPK signature or truncated header")
    count = struct.unpack_from("<i", header, 16)[0]
    if count < 0 or count > (size - 20) // 264:
        raise ValueError("invalid NPK entry count")
    result = []
    for index in range(count):
        record = stream.read(264)
        if len(record) != 264:
            raise ValueError("truncated NPK index")
        offset, length = struct.unpack_from("<II", record)
        name_raw = bytes(byte ^ key[i] for i, byte in enumerate(record[8:]))
        end = name_raw.find(b"\0")
        if end < 0:
            raise ValueError(f"entry {index}: no decoded filename terminator")
        if offset < 20 + count * 264 or offset + length > size:
            raise ValueError(f"entry {index}: body range outside archive")
        name = name_raw[:end].decode("cp949")
        result.append(dict(index=index, path=name, offset=offset, bytes=length))
    return result


def empty_frame(width: int, height: int, geometry: list[int]) -> bool:
    """复现 0x00B967B9 与 0x00BAF1C5 的空帧判定，字段按 IImage 的低 16 位解释。"""
    x = (geometry[0] + 32768) % 65536 - 32768
    y = (geometry[1] + 32768) % 65536 - 32768
    return (width & 65535) == 1 and (height & 65535) == 1 and x == (geometry[2] & 65535) and y == 0


def inspect_img(stream, entry: dict, owner: str, stats: dict, samples: dict) -> dict | None:
    """按已核对的 v1/v2 读取分支遍历所有帧记录，并抽样验证 zlib 正文。"""
    start, length = entry["offset"], entry["bytes"]
    if length < 32:
        raise ValueError("IMG header truncated")
    stream.seek(start)
    header = stream.read(32)
    if len(header) != 32:
        raise ValueError("IMG header truncated")
    version, count = struct.unpack_from("<II", header, 24)
    if version == 2 and header[:16] == b"Neople Img File\0":
        index_size = struct.unpack_from("<I", header, 16)[0]
        if 32 + index_size > length:
            raise ValueError("IMG frame index outside entry")
        index = stream.read(index_size)
        data_base = 32 + index_size
    elif version == 1 and header[:18] == b"Neople Image File\0":
        index = stream.read(length - 32)
        data_base = None
    else:
        raise ValueError("unsupported IMG header/version pair")
    if count > len(index) // 8:
        raise ValueError("IMG frame count exceeds index minimum record size")
    at = 0
    payload_total = 0
    local = collections.Counter()
    unused_empty = []
    for frame in range(count):
        record_at = at
        if at + 4 > len(index):
            raise ValueError(f"frame {frame}: truncated color field")
        color = struct.unpack_from("<I", index, at)[0]
        if color == 17:
            if at + 8 > len(index):
                raise ValueError(f"frame {frame}: truncated link")
            target = struct.unpack_from("<I", index, at + 4)[0]
            if target >= count:
                raise ValueError(f"frame {frame}: linked index {target} outside {count}")
            local[f"v{version}:link"] += 1
            local["link_backward" if target < frame else "link_self" if target == frame else "link_forward"] += 1
            at += 8
            continue
        if color not in (14, 15, 16) or at + 8 > len(index):
            raise ValueError(f"frame {frame}: unknown color {color}")
        compression = struct.unpack_from("<I", index, at + 4)[0]
        if compression == 1:
            if at + 20 > len(index):
                raise ValueError("truncated compression-1 record")
            width, height, declared = struct.unpack_from("<III", index, at + 8)
            if width > 65535 or height > 65535:
                raise ValueError("compression 1 dimensions above 16-bit range are unsupported")
            frame_header_size = 20
            geometry = [0, 0, width, height]
        elif compression in (5, 6):
            if at + 36 > len(index):
                raise ValueError("truncated compression-5/6 record")
            width, height, declared = struct.unpack_from("<III", index, at + 8)
            geometry = list(struct.unpack_from("<4i", index, at + 20))
            frame_header_size = 36
        else:
            raise ValueError(f"frame {frame}: unknown compression {compression}")
        pixel_size = 4 if color == 16 else 2
        raw_size = width * height * pixel_size
        empty = compression != 1 and empty_frame(width, height, geometry)
        if empty:
            local["empty_frames"] += 1
        prefix_size = 8 if compression == 1 and color != 16 else 0
        stored = declared if compression == 6 else raw_size + prefix_size
        if data_base is None:
            body_at = 32 + at + frame_header_size
            next_at = at + frame_header_size + stored
        else:
            body_at = data_base + payload_total
            next_at = at + frame_header_size
        in_range = body_at + stored <= length
        if next_at > len(index):
            raise ValueError(f"frame {frame}: pixel data exceeds entry")
        if not in_range:
            if data_base is None or not empty:
                raise ValueError(f"frame {frame}: non-empty pixel data exceeds entry")
            unused_empty.append(dict(frame=frame, computed_body_offset=body_at, computed_bytes=stored))
        if prefix_size:
            stream.seek(start + body_at)
            prefix = stream.read(8)
            if len(prefix) != 8:
                raise ValueError("compression-1 coordinate prefix truncated")
            geometry[:2] = struct.unpack("<2i", prefix)
        local[f"v{version}:color={color}:compression={compression}"] += 1
        if compression == 5 and declared != raw_size:
            local["compression_5_declared_size_not_used"] += 1
        key = f"v{version}:color={color}:compression={compression}"
        if (key not in samples or (samples[key]["empty_frame"] and not empty)) and in_range and stored > 0 and raw_size <= 32 * 1024 * 1024:
            stream.seek(start + body_at)
            body = stream.read(stored)
            if len(body) != stored:
                raise ValueError("sample pixel data truncated")
            if compression == 6:
                decoder = zlib.decompressobj()
                pixels = decoder.decompress(body, raw_size + 1)
                if len(pixels) != raw_size or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
                    raise ValueError(f"frame {frame}: zlib sample size/end mismatch")
            else:
                pixels = body[prefix_size:]
            samples[key] = dict(npk=owner, path=entry["path"], frame=frame, img_offset=start,
                                record_offset=32 + record_at, body_offset=body_at, width=width, height=height,
                                geometry=geometry, empty_frame=empty, declared_bytes=declared, stored_bytes=stored, pixel_bytes=len(pixels),
                                stored_sha256=hashlib.sha256(body).hexdigest(), pixel_sha256=hashlib.sha256(pixels).hexdigest())
        payload_total += stored
        at = next_at
    if at != len(index):
        raise ValueError(f"IMG index/body has {len(index) - at} trailing bytes")
    if data_base is not None and data_base + payload_total != length and not unused_empty:
        raise ValueError(f"IMG payload boundary mismatch: expected {data_base + payload_total}, actual {length}")
    stats.update(local)
    if unused_empty:
        return dict(npk=owner, path=entry["path"], bytes=length, unused_empty_ranges=unused_empty)
    return None


def scan(client: Path) -> dict:
    """扫描本地全部 NPK 的目录和 IMG 头，仅读取，不导出或复制素材。"""
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    paths = sorted((p for p in client.rglob("*") if p.is_file() and p.suffix.lower() == ".npk"),
                   key=lambda p: p.relative_to(client).as_posix())
    records, errors = [], []
    groups = {}
    suffixes = collections.Counter()
    gaps = collections.Counter()
    entries_total = 0
    frame_stats = collections.Counter()
    pixel_samples = {}
    img_errors = []
    empty_range_notes = []
    names = collections.defaultdict(list)
    for path in paths:
        relative = path.relative_to(client).as_posix()
        try:
            with path.open("rb") as stream:
                entries = read_index(stream, path.stat().st_size, key)
                entries_total += len(entries)
                index_end = 20 + 264 * len(entries)
                if entries:
                    gaps[min(e["offset"] for e in entries) - index_end] += 1
                record = dict(path=relative, bytes=path.stat().st_size, sha256=sha256(path), entries=len(entries))
                records.append(record)
                for entry in entries:
                    virtual = entry["path"].replace("\\", "/").lower()
                    names[virtual].append(relative)
                    suffixes[Path(virtual).suffix] += 1
                    if not virtual.endswith(".img"):
                        continue
                    stream.seek(entry["offset"])
                    header = stream.read(min(entry["bytes"], 32))
                    # 字段位置由 EXE 的 32 字节复制及版本分支确认；原始头同时保留。
                    if len(header) < 32:
                        group = "truncated"
                    elif header.startswith(b"Neople Img File\0"):
                        group = f"Neople Img File/version={struct.unpack_from('<I', header, 24)[0]}"
                    elif header.startswith(b"Neople Image File\0"):
                        group = f"Neople Image File/version={struct.unpack_from('<I', header, 24)[0]}"
                    else:
                        group = "unrecognized"
                    stats = groups.setdefault(group, dict(files=0, frames=0, samples=[]))
                    stats["files"] += 1
                    if len(header) == 32:
                        stats["frames"] += struct.unpack_from("<I", header, 28)[0]
                    if len(stats["samples"]) < 5:
                        stats["samples"].append(dict(npk=relative, **entry, header_hex=header.hex()))
                    try:
                        note = inspect_img(stream, entry, relative, frame_stats, pixel_samples)
                        if note:
                            empty_range_notes.append(note)
                    except (ValueError, zlib.error) as error:
                        img_errors.append(dict(npk=relative, path=entry["path"], offset=entry["offset"], error=str(error)))
        except (OSError, ValueError, UnicodeError) as error:
            errors.append(dict(path=relative, error=str(error)))
    return dict(schema_version=1, exe_sha256=EXE_HASH, npk_files=len(paths), indexed_entries=entries_total,
                archive_records=records, filename_suffixes=dict(sorted(suffixes.items())),
                index_end_to_first_entry_gaps={str(k): v for k, v in sorted(gaps.items())},
                img_headers=dict(sorted(groups.items())), errors=errors, img_errors=img_errors,
                frame_statistics=dict(sorted(frame_stats.items())), pixel_samples=dict(sorted(pixel_samples.items())),
                empty_frame_range_notes=empty_range_notes,
                duplicate_virtual_names={name: owners for name, owners in sorted(names.items()) if len(owners) > 1})


def main():
    """生成可重复的 NPK 与 IMG 头调查清单。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/npk-img-probe.json")
    args = parser.parse_args()
    report = scan(load_sources()["client"])
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(npk_files=report["npk_files"], indexed_entries=report["indexed_entries"],
                          img_headers={k: {"files": v["files"], "frames": v["frames"]} for k, v in report["img_headers"].items()},
                          errors=report["errors"], img_errors=len(report["img_errors"]), frame_statistics=report["frame_statistics"],
                          pixel_samples=len(report["pixel_samples"]), empty_frame_range_notes=len(report["empty_frame_range_notes"]),
                          duplicate_virtual_names=len(report["duplicate_virtual_names"])), ensure_ascii=True, indent=2))


if __name__ == "__main__":
    main()
