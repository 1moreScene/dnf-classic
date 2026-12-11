"""只供开发验证使用的 NPK 版本记录与回归素材定位，不执行写入或素材修复。"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path

from version_manifest import ROOT, sha256

BASE_MANIFEST = ROOT / "docs/versions/citris60-1.1.0.json"
MAINTENANCE = ROOT / "docs/versions/npk-maintenance.json"


def source_state() -> dict:
    """从不可变版本快照逐项应用明确记录的维护变更，未知变更仍必须失败。"""
    baseline_bytes = BASE_MANIFEST.read_bytes()
    baseline = json.loads(baseline_bytes)
    originals = {e["path"]: dict(bytes=e["bytes"], sha256=e["sha256"])
                 for e in baseline["files"] if e["source"] == "client" and e["path"].lower().endswith(".npk")}
    current = {path: entry.copy() for path, entry in originals.items()}
    historical = json.loads((ROOT / "docs/resources/npk-img-scan.json").read_text(encoding="utf-8"))
    diagnostics = [dict(npk=d["npk"], path=d["path"], stage="img", error=d["error"]) for d in historical["img_errors"]]
    changes = []
    if MAINTENANCE.exists():
        ledger = json.loads(MAINTENANCE.read_text(encoding="utf-8"))
        if ledger["schema_version"] != 1 or ledger["base_manifest_sha256"] != hashlib.sha256(baseline_bytes).hexdigest():
            raise ValueError("NPK maintenance ledger baseline mismatch")
        for change in ledger["changes"]:
            path = change["relative_path"]
            before = {k: change["before"][k] for k in ("bytes", "sha256")}
            if change["action"] != "remove_entry" or current.get(path) != before or len(change["removed"]) != 1:
                raise ValueError("unsupported or out-of-order NPK maintenance record")
            if change["removed"][0]["path"] != change["entry"]:
                raise ValueError("maintenance removal path mismatch")
            if change["before"]["entries"] - change["after"]["entries"] != 1:
                raise ValueError("maintenance directory count mismatch")
            if change["before"]["bytes"] - change["after"]["bytes"] != 264 + change["removed"][0]["bytes"]:
                raise ValueError("maintenance length delta mismatch")
            if len(change["retained"]) != change["after"]["entries"]:
                raise ValueError("maintenance retained count mismatch")
            for item in change["retained"]:
                if any(item["before"][key] != item["after"][key] for key in ("path", "bytes", "sha256")):
                    raise ValueError("maintenance changed retained entry content")
            current[path] = {k: change["after"][k] for k in ("bytes", "sha256")}
            diagnostics = [d for d in diagnostics if not (d["npk"] == path and d["path"] == change["entry"])]
            changes.append(change)
    return dict(originals=originals, current=current, diagnostics=diagnostics, changes=changes)


def original_npk(client: Path, relative: str) -> Path:
    """读取精确匹配原快照的完整来源包；回归异常另使用按需重打包素材。"""
    state = source_state()
    source = client / relative
    actual = dict(bytes=source.stat().st_size, sha256=sha256(source))
    if actual == state["originals"][relative]:
        return source
    raise ValueError(f"需要与原快照相同的来源 NPK：{relative}")


def regression_npk(relative: str, entry: str) -> Path:
    """核对可迁移回归包及其原始 IMG 哈希，不依赖旧电脑上的完整原包备份。"""
    from npk_img_probe import filename_key, read_index
    manifest = json.loads((ROOT / "docs/resources/npk-regression.json").read_text(encoding="utf-8"))
    if manifest["schema_version"] != 1:
        raise ValueError("unsupported regression manifest")
    state = source_state()
    candidates = [p for p in manifest["packages"] if p["source"] == relative]
    if len(candidates) != 1:
        raise ValueError("regression package missing or ambiguous")
    package = candidates[0]
    if {k: package["before"][k] for k in ("bytes", "sha256")} != state["originals"][relative]:
        raise ValueError("regression source baseline mismatch")
    root = (ROOT / "dnf-client").resolve()
    path = (root / package["output"]).resolve()
    if not path.is_relative_to(root):
        raise ValueError("regression path escapes asset directory")
    if dict(bytes=path.stat().st_size, sha256=sha256(path)) != {k: package["after"][k] for k in ("bytes", "sha256")}:
        raise ValueError("regression package hash mismatch")
    with path.open("rb") as stream:
        entries = read_index(stream, path.stat().st_size, filename_key(ROOT / "raw-exe/DNF.exe"))
        if len(entries) != package["after"]["entries"]:
            raise ValueError("regression directory count mismatch")
        for actual, saved in zip(entries, package["retained"], strict=True):
            expected = saved["after"]
            if any(actual[k] != expected[k] for k in ("index", "path", "offset", "bytes")):
                raise ValueError("regression directory mismatch")
            stream.seek(actual["offset"])
            if hashlib.sha256(stream.read(actual["bytes"])).hexdigest() != expected["sha256"]:
                raise ValueError("regression IMG hash mismatch")
        if sum(e["path"] == entry for e in entries) != 1:
            raise ValueError("regression IMG missing or ambiguous")
    return path


def installed_source_state(client: Path) -> dict:
    """区分原始安装与有记录的维护版本，拒绝未知哈希和混合版本，不改写来源。"""
    state = source_state()
    measured = {relative: dict(bytes=(client / relative).stat().st_size, sha256=sha256(client / relative))
                for relative in state["current"]}
    if measured == state["current"]:
        return dict(state, profile="maintained")
    if measured == state["originals"]:
        historical = json.loads((ROOT / "docs/resources/npk-img-scan.json").read_text(encoding="utf-8"))
        diagnostics = [dict(npk=d["npk"], path=d["path"], stage="img", error=d["error"]) for d in historical["img_errors"]]
        return dict(state, current=state["originals"], changes=[], diagnostics=diagnostics, profile="original")
    raise ValueError("NPK 来源既不匹配原始快照，也不匹配已记录的维护版本；基准未修改")


def verify_current_edits(client: Path, state: dict | None = None):
    """逐条核对维护后的目录、已删除名称和保留正文，不仅比较容器哈希。"""
    from npk_img_probe import filename_key, read_index
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    state = state if state is not None else installed_source_state(client)
    for change in state["changes"]:
        source = client / change["relative_path"]
        measured = dict(bytes=source.stat().st_size, sha256=sha256(source))
        if measured != state["current"][change["relative_path"]]:
            raise ValueError("maintained NPK hash mismatch")
        with source.open("rb") as stream:
            entries = read_index(stream, source.stat().st_size, key)
            if len(entries) != change["after"]["entries"] or any(e["path"] == change["entry"] for e in entries):
                raise ValueError("removed entry remains in current NPK")
            for actual, expected in zip(entries, change["retained"], strict=True):
                expected = expected["after"]
                if any(actual[k] != expected[k] for k in ("index", "path", "offset", "bytes")):
                    raise ValueError("maintained directory differs from recorded result")
                stream.seek(actual["offset"])
                if hashlib.sha256(stream.read(actual["bytes"])).hexdigest() != expected["sha256"]:
                    raise ValueError("maintained payload differs from original")
