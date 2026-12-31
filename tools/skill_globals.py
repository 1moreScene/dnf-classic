"""逐项检查 0627 全局登记、Rust 定义和调用位置，生成模块迁移清单。"""
import argparse
import collections
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs/skill-architecture"
TABLE = DOC / "0627-rust.tsv"
REPORT = DOC / "globals.md"
EXPORTED = {
    "ChangeDrawLayer": "crates/client/src/town/draw_order.rs",
    "SendChangeSkillEffectPacket": "crates/game/src/combat/peer.rs",
    "requestBuySkill": "crates/client/src/game_ui/learning.rs",
    "DrawSkillIcon": "crates/client/src/game_ui/quickslot.rs",
    **{name: "crates/client/src/game_ui/quickslot.rs" for name in (
        "SetExSkillSlotVisible", "SetSkillSlotPos", "SetSkillSlotVisible", "SetSkillSlotEnable",
    )},
}
FUNCTION = re.compile(r"^pub(?:\(crate\))? (?:const )?fn (\w+)(?:<[^>]+>)?\(")
COMMENT = re.compile(r"^/// (A\d+)\s")
TEST = re.compile(r"(?:^|/)(?:tests?|\w+_tests?)(?:/|\.rs$)")


def rows():
    """只读取全局函数，按登记编号核对范围和顺序。"""
    with TABLE.open(encoding="utf-8-sig", newline="") as source:
        table = list(csv.DictReader(source, delimiter="\t"))
    items = [r for r in table if r["分类"] == "全局函数"]
    if [r["编号"] for r in items] != [f"A{i}" for i in range(988, 1347)]:
        raise ValueError("全局登记范围或次序已变化")
    return table, items


def definitions(items):
    """按注释中的登记号绑定唯一参考名，保留原有模块中已命名的入口。"""
    names = {r["编号"]: r["参考API名"] for r in items}
    found = {}
    exports = {}
    for crate in ("client", "game"):
        for path in sorted((ROOT / f"crates/{crate}/src/global").glob("*.rs")):
            if path.stem in ("tests", "mod"):
                continue
            for name in re.findall(r"^pub(?:\(crate\))? use [\w:]+::(\w+);", path.read_text(), re.M):
                exports[name] = path
            scan(path, names, found)
    if exports.keys() != EXPORTED.keys():
        raise ValueError(f"请核对原模块和重新导出的入口 {exports}")
    for name, path in EXPORTED.items():
        scan(ROOT / path, names, found, name)
    return found, {name: path.stem for name, path in exports.items()}


def scan(path, names, found, expected=None):
    """检查声明前的编号及大小写，不把同名方法和试验入口混入。"""
    key = None
    for n, line in enumerate(path.read_text().splitlines(), 1):
        line = line.lstrip()
        if comment := COMMENT.match(line):
            key = comment[1]
        match = FUNCTION.match(line)
        if not match or expected and match[1] != expected:
            continue
        name = match[1]
        if key is None and line.startswith("pub(crate)") and name not in names.values():
            continue
        if names.get(key) != name or name in found:
            raise ValueError(f"{path}:{n} 登记冲突 {key} {name}")
        found[name] = (path.relative_to(ROOT).as_posix(), n)
        key = None
    if expected and expected not in found:
        raise ValueError(f"{path} 缺少 {expected}")


def consumers(found):
    """扫描直接调用表达式，单列全局模块内部复用及测试文件，避免把声明计为调用。"""
    calls = collections.defaultdict(lambda: collections.defaultdict(list))
    pattern = re.compile(r"\b(" + "|".join(map(re.escape, found)) + r")\s*\(")
    # EffectClip 在全局模块内提供带 &self 的入口。只有声明含受体时才统计点号调用。
    sources = {file: (ROOT/file).read_text().splitlines() for file in {path for path, _ in found.values()}}
    methods = {name for name, (file, line) in found.items()
               if re.search(r"\(\s*&(?:mut\s+)?self\b", " ".join(sources[file][line-1:line+1]))}
    for folder in ("game/src", "client/src", "server/src", "game/examples", "client/examples"):
        for path in sorted((ROOT / "crates" / folder).rglob("*.rs")):
            file = path.relative_to(ROOT).as_posix()
            is_test = TEST.search(file)
            test_indent = None
            for n, line in enumerate(path.read_text().splitlines(), 1):
                code = line.partition("//")[0].rstrip()
                if not code:
                    continue
                if code.lstrip().startswith(("#[cfg(test)]", "#[test]")):
                    test_indent = len(code) - len(code.lstrip())
                if test_indent is not None and (code == " " * test_indent + "}" or
                     (len(code) - len(code.lstrip()) == test_indent and code.endswith(";"))):
                    test_indent = None
                for token in pattern.finditer(code):
                    # 实例 .SetPause 与对象全局 SetPause 分属不同登记。保留模块限定的自由函数。
                    prefix = code[:token.start()].rstrip()
                    # 0..GetLevelData(...) 末尾的双点属于范围运算。
                    receiver = prefix.endswith(".") and not prefix.endswith("..")
                    if (receiver and token[1] not in methods) or re.search(r"\bfn$", prefix):
                        continue
                    if is_test or test_indent is not None or "/examples/" in file:
                        kind = "测试"
                    elif "/global/" in file:
                        kind = "内部"
                    else:
                        kind = "业务"
                    calls[token[1]][kind].append((file, n))
    return calls


def anchor(file, n, title):
    """相对源码路径便于直接打开调用位置。"""
    return f"[{title}](../../{file}#L{n})"


def export_calls(target, items, found, calls, modules):
    """按模块、登记号和调用范围导出源码定位，同一行多次调用用行内序号区分。"""
    records = []
    for row in items:
        name = row["参考API名"]
        if name not in found:
            continue
        file, line = found[name]
        module = modules.get(name, Path(file).stem)
        for kind in ("业务", "内部", "测试"):
            ordinal = collections.Counter()
            for source, number in calls[name][kind]:
                ordinal[source, number] += 1
                records.append((module, row["编号"], name, kind, source, number, ordinal[source, number],
                                f"{file}:{line}"))
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open("w", encoding="utf-8-sig", newline="") as out:
        writer = csv.writer(out, delimiter="\t", lineterminator="\n")
        writer.writerow(["模块", "编号", "参考API名", "范围", "调用文件", "行号", "行内同名序号", "定义位置"])
        writer.writerows(sorted(records, key=lambda row: (row[0], int(row[1][1:]))))


def review(items):
    """核对本轮冻结范围、登记名及实际传入地址。原始分类与当前调用覆盖分开保存。"""
    entries = {r["编号"]: r for r in items}
    notes = {}
    totals = collections.Counter()
    for line in (DOC / "globals-review.md").read_text().splitlines():
        if not line.startswith("| A"):
            continue
        key, name, original, va, _, status, detail = (v.strip() for v in line.strip("|").split("|"))
        row = entries[key]
        expected = "待核实" if row["Rust对照"] == "待核实" else "未接入"
        address = re.search(r"传入 ([A-F0-9]+)", row["0627定位依据"])
        if (key in notes or name != f"`{row['参考API名']}`" or expected != original
                or not address or int(va.split()[0], 16) != int(address[1], 16)
                or status not in {"业务", "内部", "测试", "后期", "无调用", "缺证"} or not detail):
            raise ValueError(f"{key} 的全局函数复核记录与登记不符")
        totals[original] += 1
        notes[key] = (status, detail)
    if totals != {"未接入": 138, "待核实": 15}:
        raise ValueError(f"第二轮核对范围变化 {totals}")
    return notes


def render(items, found, calls):
    """按原表能力域输出全部登记，保留 60 证据不足及局部适配的边界。"""
    notes = review(items)
    groups = collections.defaultdict(list)
    counts = collections.Counter()
    for row in items:
        name, key = row["参考API名"], row["编号"]
        usage = calls[name]
        if name in found:
            file, line = found[name]
            status = next((k for k in ("业务", "内部", "测试") if usage[k]), "仅定义")
            if key in notes and status != notes[key][0]:
                raise ValueError(f"{key} 的实际调用范围为{status}，请复查第二轮说明")
            link = anchor(file, line, Path(file).stem)
            sample = "—"
            if usage[status]:
                source, number = usage[status][0]
                sample = anchor(source, number, f"{Path(source).name} 行 {number}")
        else:
            status = row["Rust对照"] if row["Rust对照"] in ("脚本适配", "待核实") else "未接入"
            link, sample = "—", row["Rust复用边界"].replace("|", "\\|")
            if key in notes:
                status, sample = notes[key]
                if status in ("业务", "内部", "测试"):
                    raise ValueError(f"{key} 已封装的全局入口缺失")
        counts[status] += 1
        groups[row["能力域"]].append(
            f"| [{key}](index.html#{key}) | `{name}` | {row['Rust对照']} | {status} | {link} | {sample} |"
        )
    text = [
        "# 0627 全局函数迁移清单", "",
        "[原始登记、签名与 60 版证据](0627-rust.tsv) · [第二轮逐项核对](globals-review.md) · [模块说明与验证](README.md#全局函数迁移)", "",
        "下表由 `tools/skill_globals.py` 生成。每个编号只归到一类。", "",
        f"共 {len(items)} 条登记，{len(found)} 个同名 Rust 入口。"
        + "、".join(f"{k} {counts[k]}" for k in ("业务", "内部", "测试", "仅定义", "后期", "无调用", "缺证", "未接入", "待核实", "脚本适配") if counts[k]) + "。", "",
        "业务、内部、测试依次表示在业务源码、公共模块内、测试或示例中检出的直接调用。"
        "调用点按源码文本定位，未展开宏或追踪函数指针。仅定义表示未检出调用。"
        "原对照列保留迁移时的证据分类。具体参数和支持范围见定义旁的注释。"
        "后期、无调用和缺证均未注册同名实现，分别对应后期系统、本版没有对应原调用和证据尚不足。点击编号可查原始登记。", "",
    ]
    for group, records in groups.items():
        text.extend([f"## {group}", "", "| 登记 | 接口 | 原对照 | 迁移 | 定义 | 调用示例或复用边界 |",
                     "|---|---|---|---|---|---|", *records, ""])
    return "\n".join(text), counts


def main():
    """刷新只改动入口链接及清单。原始证据、签名和分类由原校验器管理。"""
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--refresh", action="store_true")
    parser.add_argument("--calls", type=Path, help="额外导出各模块全部直接调用的 TSV 文件")
    args = parser.parse_args()
    table, items = rows()
    found, modules = definitions(items)
    calls = consumers(found)
    changes = []
    for row in items:
        name = row["参考API名"]
        if name not in found:
            continue
        file, n = found[name]
        target = f"{file}:{n}#{name}"
        rest = [loc for loc in row["Rust入口"].split(" | ") if loc and not
                (loc.startswith(file + ":") and loc.endswith("#" + name))]
        updated = " | ".join([target, *rest])
        if updated != row["Rust入口"]:
            row["Rust入口"] = updated
            changes.append(row["编号"])
    report, counts = render(items, found, calls)
    if args.refresh:
        if changes:
            with TABLE.open("w", encoding="utf-8-sig", newline="") as out:
                writer = csv.DictWriter(out, fieldnames=table[0].keys(), delimiter="\t", lineterminator="\n")
                writer.writeheader()
                writer.writerows(table)
        REPORT.write_text(report)
    elif changes or not REPORT.is_file() or REPORT.read_text() != report:
        raise ValueError(f"逐项清单或源码定位已变动，请检查后刷新 {changes}")
    if args.calls:
        export_calls(args.calls, items, found, calls, modules)
    print(len(items), len(found), dict(counts))
    for k in ("内部", "测试", "仅定义"):
        print(k, " ".join(n for n in found if not calls[n]["业务"] and
                     next((c for c in ("内部", "测试") if calls[n][c]), "仅定义") == k))


if __name__ == "__main__":
    main()
