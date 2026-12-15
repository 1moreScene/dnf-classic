"""仅用于离线维护的 Citris 60 NPK 重打包、删除与恢复；不依赖项目运行时代码。"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import struct
import tempfile
from datetime import datetime, timedelta, timezone
from pathlib import Path

EXE_SHA256 = "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
MAX_BYTES = 256 * 1024 * 1024
ASCII_LOWER = str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz")


def digest(data: bytes) -> str:
    """计算字节快照的 SHA-256。"""
    return hashlib.sha256(data).hexdigest()


def read_bytes(path: Path) -> bytes:
    """只读取得受限大小的单个 NPK 快照，拒绝意外大文件。"""
    with path.open("rb") as source:
        data = source.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError("archive exceeds 256 MiB maintenance limit")
    return data


def filename_key(exe: Path) -> bytes:
    """从固定 PE 的指针读取名称密钥，先核对版本再解释虚拟地址。"""
    raw = exe.read_bytes()
    if digest(raw) != EXE_SHA256:
        raise ValueError("EXE hash differs from researched baseline")
    pe = struct.unpack_from("<I", raw, 0x3C)[0]
    optional = pe + 24
    base = struct.unpack_from("<I", raw, optional + 28)[0]
    section_table = optional + struct.unpack_from("<H", raw, pe + 20)[0]
    sections = [struct.unpack_from("<8s4I", raw, section_table + i * 40)
                for i in range(struct.unpack_from("<H", raw, pe + 6)[0])]

    def offset(address: int) -> int:
        """将有效虚拟地址映射到 PE 原始节数据。"""
        for _, _, rva, size, start in sections:
            if base + rva <= address < base + rva + size:
                return start + address - base - rva
        raise ValueError("EXE address outside raw sections")

    address = struct.unpack_from("<I", raw, offset(0x107D714))[0]
    start = offset(address)
    return bytes(raw[start + i * 2] for i in range(256))


def normalize(path: str) -> str:
    """只折叠 ASCII 大小写及斜杠，不推测区域设置。"""
    return path.replace("\\", "/").translate(ASCII_LOWER)


def parse(data: bytes, key: bytes) -> tuple[list[dict], bytes]:
    """核对目录及连续正文布局，拒绝不能无损保留的未知间隔或尾部。"""
    if len(key) != 256 or len(data) < 52 or data[:16] != b"NeoplePack_Bill\0":
        raise ValueError("invalid NPK header/key or missing 32-byte opaque region")
    count = struct.unpack_from("<i", data, 16)[0]
    if count < 0 or count > (len(data) - 52) // 264:
        raise ValueError("invalid directory count")
    end = 20 + count * 264
    opaque = data[end:end + 32]
    expected = end + 32
    entries = []
    for index in range(count):
        at = 20 + index * 264
        offset, size = struct.unpack_from("<II", data, at)
        encoded = data[at + 8:at + 264]
        name = bytes(a ^ b for a, b in zip(encoded, key, strict=True))
        terminator = name.find(b"\0")
        if terminator < 0:
            raise ValueError(f"entry {index}: filename has no terminator")
        if offset != expected or offset + size > len(data):
            raise ValueError(f"entry {index}: unsupported gap, overlap or out-of-range payload")
        entries.append(dict(index=index, path=name[:terminator].decode("cp949"), offset=offset, bytes=size,
                            encoded_name=encoded, sha256=digest(data[offset:offset + size])))
        expected += size
    if expected != len(data):
        raise ValueError("unsupported trailing data")
    return entries, opaque


def public_entry(entry: dict) -> dict:
    """导出可审阅字段，不在记录中复制名称密文或素材正文。"""
    return {k: entry[k] for k in ("index", "path", "offset", "bytes", "sha256")}


def rebuild(data: bytes, key: bytes, *, include=None, exclude=None) -> tuple[bytes, dict]:
    """只按明确选择重建目录与偏移，保留名称密文、不解释区域及保留正文。"""
    if (include is None) == (exclude is None):
        raise ValueError("choose exactly one include or exclude selection")
    entries, opaque = parse(data, key)
    selected = {normalize(p) for p in (include if include is not None else exclude)}
    if not selected or "" in selected:
        raise ValueError("selection must not be empty")
    for name in selected:
        matches = [e for e in entries if normalize(e["path"]) == name]
        if len(matches) != 1:
            raise ValueError(f"selection missing or ambiguous: {name} ({len(matches)} entries)")
    kept = [e for e in entries if (normalize(e["path"]) in selected) == (include is not None)]
    return _assemble(data, key, entries, opaque, kept)


def rebuild_selected(data, key, selected):
    """按捕获的目录序号、路径和正文摘要核对重名选择，普通路径接口仍拒绝歧义。"""
    entries, opaque = parse(data, key)
    kept = []
    for e in entries:
        name = normalize(e["path"])
        if selected.get(name) == (e["index"], e["sha256"]):
            kept.append(e)
    if not kept or len(kept) != len(selected):
        raise ValueError("directory selection mismatch")
    return _assemble(data, key, entries, opaque, kept)


def combine_selected(sources, key):
    """从多个来源的明确选择生成一个新包。沿用首包的不解释区域，并核对每条原名及正文。"""
    bodies = bytearray()
    kept = []
    opaque = None
    seen = set()
    owners = []
    for source, paths in sources:
        raw = read_bytes(source)
        selected, _ = rebuild(raw, key, include=paths)
        rows, region = parse(selected, key)
        if opaque is None:
            opaque = region
        for row in rows:
            name = normalize(row["path"])
            if name in seen:
                raise ValueError(f"duplicate path across sources: {name}")
            seen.add(name)
            if len(bodies) + row["bytes"] + 52 + len(seen) * 264 > MAX_BYTES:
                raise ValueError("combined archive exceeds maintenance limit")
            kept.append(dict(row, index=len(kept), offset=len(bodies)))
            bodies.extend(selected[row["offset"]:row["offset"] + row["bytes"]])
            owners.append(source.name)
    if len(set(owners)) < 2:
        raise ValueError("combined archive requires multiple sources")
    output, plan = _assemble(bodies, key, kept, opaque, kept)
    return output, [dict(item["after"], source=source)
                    for item, source in zip(plan["retained"], owners, strict=True)]


def _assemble(data, key, entries, opaque, kept):
    """两种选择共用正文保留、重建与逐项回读校验。"""
    kept_indices = {e["index"] for e in kept}
    removed = [e for e in entries if e["index"] not in kept_indices]
    at = 20 + len(kept) * 264 + 32
    records, bodies = [], []
    for entry in kept:
        if at > 0xFFFFFFFF:
            raise ValueError("NPK offset exceeds u32")
        records.append(struct.pack("<II", at, entry["bytes"]) + entry["encoded_name"])
        bodies.append(data[entry["offset"]:entry["offset"] + entry["bytes"]])
        at += entry["bytes"]
    output = b"NeoplePack_Bill\0" + struct.pack("<i", len(kept)) + b"".join(records) + opaque + b"".join(bodies)
    verified, after_opaque = parse(output, key)
    if opaque != after_opaque or len(verified) != len(kept):
        raise ValueError("rebuilt directory or opaque region mismatch")
    for old, new in zip(kept, verified, strict=True):
        old_body = data[old["offset"]:old["offset"] + old["bytes"]]
        new_body = output[new["offset"]:new["offset"] + new["bytes"]]
        if old["encoded_name"] != new["encoded_name"] or old_body != new_body:
            raise ValueError("retained bytes changed")
    plan = dict(schema_version=1, before=dict(bytes=len(data), sha256=digest(data), entries=len(entries)),
                after=dict(bytes=len(output), sha256=digest(output), entries=len(kept)),
                opaque_sha256=digest(opaque), removed=[public_entry(e) for e in removed],
                retained=[dict(before=public_entry(a), after=public_entry(b)) for a, b in zip(kept, verified, strict=True)])
    return output, plan


def write_new(path: Path, data: bytes):
    """独占创建新文件并同步到磁盘，禁止覆盖已有输出。"""
    with path.open("xb") as output:
        output.write(data)
        output.flush()
        os.fsync(output.fileno())


def write_receipt(path: Path, report: dict, *, new=False):
    """保存本次维护记录；初次创建禁止覆盖，后续只更新同一记录。"""
    with path.open("x" if new else "w", encoding="utf-8", newline="\n") as output:
        output.write(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
        output.flush()
        os.fsync(output.fileno())


def verify_receipt(report: dict, key: bytes):
    """从完整原始备份重建预期结果，验证当前包确实只移除了指定条目。"""
    before = read_bytes(Path(report["backup"]))
    after = read_bytes(Path(report["source"]))
    if digest(before) != report["before"]["sha256"] or digest(after) != report["after"]["sha256"]:
        raise ValueError("receipt source/backup hash mismatch")
    expected, plan = rebuild(before, key, exclude=[report["entry"]])
    if expected != after or any(plan[k] != report[k] for k in ("before", "after", "opaque_sha256", "removed", "retained")):
        raise ValueError("receipt does not describe exact entry removal")


def remove(source: Path, entry: str, expected_hash: str, client_root: Path, backup_dir: Path,
           receipt: Path, key: bytes, project_root: Path | None = None) -> dict:
    """在明确授权后备份、验证、记录，再原子替换来源中的一个条目。"""
    source, client_root, backup_dir, receipt = (p.resolve() for p in (source, client_root, backup_dir, receipt))
    if not source.is_relative_to(client_root) or backup_dir.is_relative_to(client_root):
        raise ValueError("source must be inside client root and backup must be outside it")
    if project_root and backup_dir.is_relative_to(project_root.resolve()):
        raise ValueError("whole archive backup must stay outside project")
    original = read_bytes(source)
    if digest(original) != expected_hash:
        raise ValueError("source hash differs from explicit expected hash")
    output, report = rebuild(original, key, exclude=[entry])
    backup_dir.mkdir(parents=True, exist_ok=True)
    backup = backup_dir / f"{source.name}.{expected_hash[:16]}.bak"
    if backup.exists():
        if read_bytes(backup) != original:
            raise ValueError("existing backup differs")
    else:
        write_new(backup, original)
    if read_bytes(backup) != original:
        raise ValueError("backup did not preserve original bytes")
    report.update(source=str(source), relative_path=source.relative_to(client_root).as_posix(),
                  backup=str(backup), entry=entry, client_root=str(client_root),
                  exe_sha256=EXE_SHA256, status="prepared",
                  created_at=datetime.now(timezone(timedelta(hours=8))).isoformat())
    with tempfile.TemporaryDirectory(prefix=".npk-maintenance-", dir=source.parent) as folder:
        stage = Path(folder) / "replacement.npk"
        write_new(stage, output)
        if read_bytes(stage) != output or read_bytes(source) != original:
            raise ValueError("source or staged output changed before replacement")
        write_receipt(receipt, report, new=True)
        os.replace(stage, source)
    verify_receipt(report, key)
    report["status"] = "applied"
    write_receipt(receipt, report)
    return report


def restore(receipt: Path, expected_hash: str, key: bytes) -> dict:
    """仅在用户要求撤销且当前包仍匹配修改后哈希时原子恢复备份。"""
    report = json.loads(receipt.read_text(encoding="utf-8"))
    if report["status"] != "applied" or expected_hash != report["after"]["sha256"]:
        raise ValueError("restore requires applied receipt and explicit current hash")
    verify_receipt(report, key)
    source, backup = Path(report["source"]), Path(report["backup"])
    original = read_bytes(backup)
    with tempfile.TemporaryDirectory(prefix=".npk-restore-", dir=source.parent) as folder:
        stage = Path(folder) / "original.npk"
        write_new(stage, original)
        if digest(read_bytes(source)) != expected_hash:
            raise ValueError("source changed before restore")
        os.replace(stage, source)
    if read_bytes(source) != original:
        raise ValueError("restored source differs from backup")
    report["status"] = "restored"
    write_receipt(receipt, report)
    return report


def main() -> int:
    """分派离线维护命令，任何未知布局或核对失败都返回非零且不自动重试。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    inspect = commands.add_parser("inspect")
    inspect.add_argument("source", type=Path)
    repack = commands.add_parser("repack")
    repack.add_argument("source", type=Path)
    repack.add_argument("output", type=Path)
    selections = repack.add_mutually_exclusive_group(required=True)
    selections.add_argument("--include", action="append")
    selections.add_argument("--exclude", action="append")
    repack.add_argument("--expect-sha256", required=True)
    deletion = commands.add_parser("remove")
    deletion.add_argument("source", type=Path)
    deletion.add_argument("--entry", required=True)
    deletion.add_argument("--expect-sha256", required=True)
    deletion.add_argument("--client-root", type=Path, required=True)
    deletion.add_argument("--backup-dir", type=Path, required=True)
    deletion.add_argument("--receipt", type=Path, required=True)
    deletion.add_argument("--project-root", type=Path)
    verification = commands.add_parser("verify")
    verification.add_argument("receipt", type=Path)
    undo = commands.add_parser("restore")
    undo.add_argument("receipt", type=Path)
    undo.add_argument("--expect-sha256", required=True)
    args = parser.parse_args()
    key = filename_key(args.exe)
    if args.command == "inspect":
        raw = read_bytes(args.source)
        entries, opaque = parse(raw, key)
        report = dict(bytes=len(raw), sha256=digest(raw), opaque_sha256=digest(opaque), entries=[public_entry(e) for e in entries])
    elif args.command == "repack":
        raw = read_bytes(args.source)
        if digest(raw) != args.expect_sha256:
            raise ValueError("source hash differs from explicit expected hash")
        output, report = rebuild(raw, key, include=args.include, exclude=args.exclude)
        write_new(args.output, output)
    elif args.command == "remove":
        report = remove(args.source, args.entry, args.expect_sha256, args.client_root, args.backup_dir, args.receipt, key, args.project_root)
    elif args.command == "verify":
        report = json.loads(args.receipt.read_text(encoding="utf-8"))
        verify_receipt(report, key)
    else:
        report = restore(args.receipt, args.expect_sha256, key)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError, struct.error) as error:
        raise SystemExit(f"NPK maintenance failed: {error}")
