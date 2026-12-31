"""只读比较两个客户端的实际资源路径、大小和原始 SHA-256，报告写入独立的新目录。"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

IGNORED = {"DNF.cfg", "DNF.cfg.lock"}
PROFILE = "ui-font.json"
STATUSES = ("same", "missing", "extra", "changed", "case_mismatch", "font_path_only")
COLUMNS = ("status", "reference_path", "actual_path", "reference_bytes", "actual_bytes",
           "reference_sha256", "actual_sha256")


def _inventory(root: Path) -> dict[str, tuple[int, str]]:
    """按目录项原名遍历，保留大小写和隐藏文件。遇到不可读目录或链接不能静默漏项。"""
    files = {}
    pending = [root]
    while pending:
        for path in pending.pop().iterdir():
            name = path.relative_to(root).as_posix()
            if path.is_symlink():
                raise ValueError(f"资源目录含符号链接，无法按实际文件核对：{path}")
            if path.is_dir():
                pending.append(path)
            elif name not in IGNORED:
                if not path.is_file():
                    raise ValueError(f"资源目录含非普通文件：{path}")
                with path.open("rb") as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                files[name] = (path.stat().st_size, digest)
    return files


def _pairs(reference: set[str], actual: set[str]) -> list[tuple[str, str]]:
    """先精确匹配。仅当两侧各有一条未匹配路径时，才将大小写差异合并成一行。"""
    result = [(name, name) for name in reference & actual]
    left, right = defaultdict(list), defaultdict(list)
    for name in reference - actual:
        left[name.casefold()].append(name)
    for name in actual - reference:
        right[name.casefold()].append(name)
    for key in left.keys() | right.keys():
        if len(left[key]) == len(right[key]) == 1:
            result.append((left[key][0], right[key][0]))
        else:
            result.extend((name, "") for name in left[key])
            result.extend(("", name) for name in right[key])
    return sorted(result, key=lambda pair: pair[0] or pair[1])


def _unique(items: list) -> dict:
    """重复键可能掩盖其他配置变更，不能按本机字体路径差异处理。"""
    data = dict(items)
    if len(data) != len(items):
        raise ValueError("字体配置存在重复键")
    return data


def _font_profile(path: Path) -> tuple[str, list]:
    """仅取出声明为额外本地字体的来源路径，保留字体顺序、类型、摘要及全部其他字段。"""
    profile = json.loads(path.read_bytes(), object_pairs_hook=_unique)
    if not isinstance(profile, dict) or not isinstance(profile.get("faces"), list):
        raise ValueError("字体配置缺少 faces 列表")
    locations = []
    for face in profile["faces"]:
        if not isinstance(face, dict):
            raise ValueError("字体记录无效")
        if face.get("source_kind") == "additional-local-font":
            if "source_path" in face and not isinstance(face["source_path"], str):
                raise ValueError("字体来源路径无效")
            locations.append(face.pop("source_path", None))
    return json.dumps(profile, allow_nan=False), locations


def _font_only(reference: Path, actual: Path) -> bool:
    """格式变化、不可解析或没有实际路径变化时，仍按原始内容不一致报告。"""
    try:
        before, old_paths = _font_profile(reference / PROFILE)
        after, new_paths = _font_profile(actual / PROFILE)
    except (ValueError, RecursionError):
        return False
    return before == after and old_paths != new_paths


def compare(reference: Path, actual: Path, report: Path, *, allow_font_path=False) -> dict:
    """逐文件记录差异。放行字体路径不改变原始摘要、差异分类和总差异数。"""
    reference = reference.resolve(strict=True)
    actual = actual.resolve(strict=True)
    report = report.resolve()
    for source in (reference, actual):
        if not source.is_dir():
            raise NotADirectoryError(source)
        if report.is_relative_to(source) or any(
                p.exists() and p.samefile(source) for p in report.parents):
            raise ValueError(f"报告必须在资源目录之外：{report}")
    if report.exists():
        raise FileExistsError(f"报告目录已存在：{report}")

    left, right = _inventory(reference), _inventory(actual)
    counts = Counter()
    rows = []
    for old, new in _pairs(set(left), set(right)):
        n, h = left.get(old, ("", ""))
        m, k = right.get(new, ("", ""))
        if not new:
            status = "missing"
        elif not old:
            status = "extra"
        elif old != new:
            status = "case_mismatch"
        elif (n, h) == (m, k):
            status = "same"
        elif old == PROFILE and _font_only(reference, actual):
            status = "font_path_only"
        else:
            status = "changed"
        counts[status] += 1
        rows.append((status, old, new, n, m, h, k))

    differences = len(rows) - counts["same"]
    summary = {
        "schema_version": 1,
        "reference_files": len(left), "actual_files": len(right),
        "reference_bytes": sum(size for size, _ in left.values()),
        "actual_bytes": sum(size for size, _ in right.values()),
        **{status: counts[status] for status in STATUSES},
        "differences": differences, "allow_font_path": allow_font_path,
        "ok": differences == (counts["font_path_only"] if allow_font_path else 0),
    }
    report.mkdir(parents=True, exist_ok=False)
    with (report / "comparison.tsv").open("x", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(COLUMNS)
        writer.writerows(rows)
    with (report / "summary.json").open("x", encoding="utf-8", newline="\n") as stream:
        stream.write(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    return summary


def main(argv: list[str] | None = None) -> int:
    """一致时返回 0，存在未放行的差异时返回 1，比较无法执行时返回 2。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", required=True, type=Path, help="基准客户端目录")
    parser.add_argument("--actual", required=True, type=Path, help="待核对客户端目录")
    parser.add_argument("--report", required=True, type=Path, help="尚未创建的独立报告目录")
    parser.add_argument("--allow-font-path", action="store_true", help="仅放行额外本机字体的来源路径差异")
    args = parser.parse_args(argv)
    try:
        summary = compare(args.reference, args.actual, args.report, allow_font_path=args.allow_font_path)
    except (OSError, ValueError, RuntimeError) as error:
        print(f"资源比较未完成：{error}", file=sys.stderr)
        return 2
    print(json.dumps(summary, ensure_ascii=False))
    return 0 if summary["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
