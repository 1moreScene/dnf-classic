"""Create/check a deterministic source baseline; never copy or modify assets."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MANIFEST = ROOT / "docs/versions/citris60-1.1.0.json"
SERVER_REFERENCES = [
    "README.md",
    "src/Citris60.Server/Pvf/PvfReader.cs",
    "src/Citris60.Server/Pvf/PvfConverter.cs",
    "src/Citris60.Server/Pvf/PvfScriptHelpers.cs",
    "src/Citris60.Server/Pvf/ClientStringPack.cs",
    "client_mod/citris_dll/citris_clean.c",
    "docs/CITRIS_NATIVE.md",
    "docs/citris-common-protocol-analysis.md",
    "tests/test_citris60_e2e.py",
]


# 读取本机来源配置并检查外部目录。
def load_sources(path: Path | None = None) -> dict[str, Path]:
    path = path or ROOT / "config/sources.local.json"
    raw = json.loads(path.read_text(encoding="utf-8-sig")) if path.exists() else {}
    raw["client"] = os.environ.get("CITRIS_CLIENT") or raw.get("client")
    raw["server"] = os.environ.get("CITRIS_SERVER") or raw.get("server") or "references/Citris60-Server"
    if not raw["client"]:
        raise ValueError("请运行 python tools/configure_sources.py --client 本机Citris-60目录，或设置 CITRIS_CLIENT")
    result = {}
    for name in ("client", "server"):
        folder = Path(raw[name]).expanduser()
        if not folder.is_absolute():
            folder = ROOT / folder
        folder = folder.resolve(strict=True)
        if not folder.is_dir():
            raise ValueError(f"{name} is not a directory: {folder}")
        result[name] = folder
    return result


# 分块读取文件并计算 SHA-256。
def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


# 读取 PE32 元数据和节的原始字节哈希。
def pe_metadata(path: Path) -> dict:
    data = path.read_bytes()
    assert data[:2] == b"MZ", f"not PE: {path}"
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    assert data[pe:pe + 4] == b"PE\0\0", f"not PE: {path}"
    machine, sections, timestamp = struct.unpack_from("<HHI", data, pe + 4)
    optional_size = struct.unpack_from("<H", data, pe + 20)[0]
    optional = pe + 24
    assert struct.unpack_from("<H", data, optional)[0] == 0x10B, "expected PE32"
    entry = struct.unpack_from("<I", data, optional + 16)[0]
    base = struct.unpack_from("<I", data, optional + 28)[0]
    records = []
    for index in range(sections):
        at = optional + optional_size + index * 40
        name = data[at:at + 8].rstrip(b"\0").decode("ascii")
        virtual_size, rva, raw_size, raw_offset = struct.unpack_from("<4I", data, at + 8)
        assert raw_offset + raw_size <= len(data)
        records.append(dict(name=name, rva=f"0x{rva:08X}", virtual_size=virtual_size,
                            raw_offset=raw_offset, raw_size=raw_size,
                            raw_sha256=hashlib.sha256(data[raw_offset:raw_offset + raw_size]).hexdigest()))
    return dict(machine=f"0x{machine:04X}", timestamp=timestamp, image_base=f"0x{base:08X}",
                entrypoint_rva=f"0x{entry:08X}", sections=records)


# 按稳定路径顺序生成来源文件版本快照。
def build(sources: dict[str, Path]) -> dict:
    files = []
    client = sources["client"]
    client_files = sorted((p for p in client.rglob("*") if p.is_file()),
                          key=lambda p: p.relative_to(client).as_posix())
    candidates = [("client", p.relative_to(client).as_posix(), p) for p in client_files]
    candidates += [("server", name, sources["server"] / name) for name in SERVER_REFERENCES]
    candidates += [("workspace", "raw-exe/DNF.exe", ROOT / "raw-exe/DNF.exe")]
    for index, (source, relative, path) in enumerate(candidates):
        files.append(dict(source=source, path=relative, bytes=path.stat().st_size, sha256=sha256(path)))
        if (index + 1) % 100 == 0:
            print(f"Hashed {index + 1}/{len(candidates)} files", file=sys.stderr, flush=True)
    by_name = {(item["source"], item["path"]): item for item in files}
    cleanup = json.loads((client / "DNF.cleaned.report.json").read_text(encoding="utf-8-sig"))
    return dict(
        schema_version=1,
        baseline_id="citris60-1.1.0-local",
        scope="All client files; selected server reference files; workspace analysis executable. No assets copied.",
        files=files,
        executable_provenance=dict(
            report="client:DNF.cleaned.report.json",
            reported_status=cleanup["status"],
            reported_input_sha256=cleanup["source_sha256"],
            reported_output_sha256=cleanup["output_sha256"],
            workspace_matches_client=by_name["workspace", "raw-exe/DNF.exe"]["sha256"] == by_name["client", "DNF.exe"]["sha256"],
            client_matches_reported_output=by_name["client", "DNF.exe"]["sha256"] == cleanup["output_sha256"],
            dnf1_matches_reported_input=by_name["client", "DNF1.exe"]["sha256"] == cleanup["source_sha256"],
            evidence_scope="File hashes and PE fields independently measured. Cleanup behavior and runtime correctness are claims of the supplied report, not independently proven.",
        ),
        executables={name: pe_metadata(client / name) for name in ("DNF.exe", "DNF1.exe")},
    )


# 处理命令行入口并返回明确的成功或失败状态。
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", type=Path)
    parser.add_argument("--output", type=Path, default=DEFAULT_MANIFEST)
    parser.add_argument("--check", action="store_true", help="Compare without modifying the existing baseline")
    args = parser.parse_args()
    actual = build(load_sources(args.sources))
    if args.check:
        expected = json.loads(args.output.read_text(encoding="utf-8"))
        if actual != expected:
            before = {(x["source"], x["path"]): x for x in expected["files"]}
            after = {(x["source"], x["path"]): x for x in actual["files"]}
            for key in sorted(before.keys() | after.keys()):
                if before.get(key) != after.get(key):
                    print(f"DIFFERENT {key[0]}:{key[1]}", file=sys.stderr)
            print("Baseline mismatch; original manifest preserved", file=sys.stderr)
            return 1
        print(f"PASS baseline: {len(actual['files'])} files")
        return 0
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(actual, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"Wrote {args.output}: {len(actual['files'])} files")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError, AssertionError) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        raise SystemExit(1)
