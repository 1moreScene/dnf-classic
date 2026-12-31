"""核验0627登记、回调与60版Rust对照表，刷新已审阅的源码定位和离线检索页。"""
import argparse
import collections
import csv
import functools
import hashlib
import io
import json
import re
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs/skill-architecture"
SOURCE = ROOT / "references/DNF70version-squirrel-api-docs/completions"
TABLE = DOC / "0627-rust.tsv"
PAGE = DOC / "index.html"
SNAPSHOT = DOC / "sources.tsv"
DIRECTORY = DOC / "classes.md"
PE_HASH = "3f8f7f806e411ac7f26bfc1c2b52f26ec4df17e3a21ae44b38343151ac1159ad"
EXE_HASH = "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
SIZES = {"A": 1346, "B": 241, "V": 147}
KINDS = {"类": 58, "全局函数": 359, "成员方法": 883, "构造入口": 4,
         "字段": 32, "全局变量": 10, "回调": 241, "VM与标准库": 147}
VERDICTS = ("公共入口", "分散实现", "角色耦合", "局部参照", "待核实", "脚本适配")
SYMBOL = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async |const )?(?:struct|enum|trait|fn|type) (\w+)")
DATA = re.compile(r'(<script type="application/json" id="data">).*?(</script>)', re.S)


def require(ok, detail):
    """遇到漏项、重名歧义或位置不符立即报告。"""
    if not ok:
        raise ValueError(detail)


def expected_name(full):
    """只剥掉末段名称开头的sq_，保留类名、大小写、模板和其他下划线。"""
    owner, dot, name = full.rpartition(".")
    return owner + dot + name.removeprefix("sq_")


def digest(path):
    """给来源文件计算可复核的SHA-256。"""
    return hashlib.sha256(path.read_bytes()).hexdigest()


@functools.lru_cache(None)
def declarations(path):
    """读取补全中的显式声明，不对继承成员做二次展开。"""
    entries = {}
    owner = ""
    for index, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if re.match(r"^(?:\}|function |const |\w+\s*<-)", line):
            owner = ""
        cls = re.match(r"^class\s+(\w+)", line)
        if cls:
            owner = cls[1]
            entries[index] = owner
            if "}" in line:
                owner = ""
            continue
        match = re.match(r"^\s*(?:function (\w+)\s*\(|(constructor)\(|(?:const )?(\w+)\s*(?:<-|=(?!=)))", line)
        if match:
            name = next(part for part in match.groups() if part)
            entries[index] = ".".join(filter(None, (owner, name)))
    return entries


@functools.lru_cache(None)
def definitions(path):
    """按单行声明提取Rust符号，只允许唯一候选自动更新行号。"""
    result = collections.defaultdict(list)
    for line, text in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        symbol = SYMBOL.match(text)
        if symbol:
            result[symbol[1]].append(line)
    return result


def position(old, options, refresh, label):
    """只有旧位置失效且候选唯一时才能刷新，禁止自动选择另一个同名方法。"""
    if old in options:
        return old
    require(refresh and len(options) == 1, f"{label} 旧行号 {old}，候选 {options}，请检查源码及语义")
    return options[0]


def verify(rows, refresh):
    """逐行验证命名、签名、来源、路径和反向覆盖，不以符号存在代替行为验证。"""
    require([x["编号"] for x in rows] == [f"{p}{i}" for p, n in SIZES.items() for i in range(1, n + 1)], "缺号、重号或行序变化")
    require(collections.Counter(x["分类"] for x in rows) == KINDS, "登记分类或数量变化")
    used = set()
    inputs = set()
    names = collections.defaultdict(set)
    for row in rows:
        key, original = row["编号"], row["0627原名"]
        require(None not in row and all(isinstance(s, str) for s in row.values()), key)
        require(row["参考API名"] == expected_name(original), f"{key} 参考名不符")
        require(row["Rust对照"] in VERDICTS and row["公共能力"] and row["Rust复用边界"], key)
        require(row["Rust入口"] or row["Rust对照"] in ("待核实", "脚本适配"), f"{key} 缺少Rust依据")
        if not key.startswith("V"):
            require(re.fullmatch("0x[0-9A-F]{8}", row["0627调用点"]), key)
            names[key[0], row["参考API名"]].add(original)
        if row["分类"] in ("成员方法", "全局函数", "回调") or row["显式参数个数"]:
            signature = row["参数类型或声明"]
            require(signature.startswith("(") and signature.endswith(")"), key)
            n = 0 if signature == "()" else len(signature[1:-1].split(","))
            require(str(n) == row["显式参数个数"], f"{key} 实参数不符")
        sites = []
        for ref in filter(None, row["补全定位"].split(" | ")):
            file, old = ref.rsplit(":", 1)
            path = SOURCE / file
            require(path.parent == SOURCE and path.is_file(), ref)
            inputs.add(path)
            decl = declarations(path)
            if key.startswith("V"):
                candidates = [n for n, full in decl.items() if full.split(".")[-1] == original.split(".")[-1]]
            else:
                candidates = [n for n, full in decl.items() if full == original.removesuffix("%s")]
            line = position(int(old), candidates, refresh, f"{key} {file}")
            sites.append(f"{file}:{line}")
            used.add((file, line))
        require(sites or key == "V147", f"{key} 补全缺失")
        row["补全定位"] = " | ".join(sites)
        links = []
        for ref in filter(None, row["Rust入口"].split(" | ")):
            loc, symbol = ref.rsplit("#", 1)
            file, old = loc.rsplit(":", 1)
            path = ROOT / file
            require(file.startswith("crates/") and file.endswith(".rs") and ".." not in path.parts, ref)
            inputs.add(path)
            line = position(int(old), definitions(path).get(symbol, []), refresh, f"{key} {file} {symbol}")
            links.append(f"{file}:{line}#{symbol}")
        row["Rust入口"] = " | ".join(links)
    for file in SOURCE.glob("*.nut"):
        if file.name.startswith("language.library.") or file.name in ("language.nut", "docblock.attributes.nut", "language.metamethod.nut"):
            continue
        for n, name in declarations(file).items():
            require((file.name, n) in used, f"未收录声明 {file.name}:{n} {name}")
    collisions = {k: v for k, v in names.items() if len(v) > 1}
    require(collisions == {("A", "CNAvenger.getAttackAni"): {"CNAvenger.sq_getAttackAni", "CNAvenger.getAttackAni"}}, collisions)
    return inputs


def check_image(rows, path):
    """选用0627分析副本校验登记辅助及回调查名、调用目标，并检查VM原表。"""
    require(digest(path) == PE_HASH, "0627分析副本指纹不符")
    data = path.read_bytes()

    def word(off):
        """读取文件中的小端双字。"""
        return struct.unpack_from("<I", data, off)[0]

    pe = word(60)
    base = word(pe + 52)
    start = pe + 24 + struct.unpack_from("<H", data, pe + 20)[0]
    count = struct.unpack_from("<H", data, pe + 6)[0]
    sections = [struct.unpack_from("<III", data, start + 40 * n + 12) for n in range(count)]

    def offset(va):
        """按保留区段把既有证据地址转换到文件偏移。"""
        for section, length, pos in sections:
            if 0 <= va - base - section < length:
                return pos + va - base - section
        raise ValueError(hex(va))

    def check_call(call, target):
        """只复查表中已知的相对调用位置与目标地址。"""
        off = offset(call)
        require(data[off] == 0xE8 and (call + 5 + word(off + 1)) & 0xFFFFFFFF == target, hex(call))

    for row in rows:
        fields = {k: int(v, 16) for k, v in re.findall(r"(?:^| · )(\S+) ([0-9A-F]{8})(?= · |$)", row["0627定位依据"])}
        if row["编号"].startswith("A"):
            check_call(int(row["0627调用点"], 16), fields["登记辅助"])
        elif row["编号"].startswith("B"):
            check_call(fields["查名"], fields["查名目标"])
            check_call(int(row["0627调用点"], 16), fields["包装器"])
            check_call(fields["sq_call"], 0x01359280)
        else:
            name = row["0627原名"].split(".")[-1] + "\x00"
            strings = (name.encode("utf-8"), name.encode("utf-16-le"))
            off = offset(fields["原表"])
            require(data.startswith(strings, off) or data.startswith(strings, offset(word(off))), row["编号"])
            if "目标" in fields:
                require(word(off + 4) == fields["目标"], row["编号"])


def render(rows, template):
    """将表格按列去重后嵌入HTML，浏览器直接打开即可检索。"""
    keys = list(rows[0])
    values = []
    for key in keys:
        col = [x[key] for x in rows]
        codes = dict.fromkeys(col)
        if len(codes) < len(rows) // 2:
            codes = {v: i for i, v in enumerate(codes)}
            values.append({"options": list(codes), "codes": [codes[x] for x in col]})
        else:
            values.append(col)
    body = json.dumps([keys, values], ensure_ascii=False, separators=(",", ":")).replace("<", r"\u003c")
    require(len(DATA.findall(template)) == 1, "检索页数据块不唯一")
    return DATA.sub(lambda m: m[1] + body + m[2], template)


def index_markdown(rows):
    """列出类的直接声明、重载计数及角色层仍在持有的分派职责。"""
    lines = [
        "# 0627 类与角色分派索引", "",
        "[对照说明](README.md) · [检索全部记录](index.html) · [逐项数据](0627-rust.tsv)", "",
        "## 58 个登记类", "",
        "类名链接到当前补全声明，编号链接到该条登记。父类仅指脚本侧传入的父类。"
        "方法栏依次为直接登记的不同名称数和调用点数，不展开继承或另计脚本构造分派。"
        "类的 Rust 入口只展示一个复查起点，具体方法逐项看主表。", "",
        "| 登记 | 类 | 脚本父类 | 方法名 / 登记 | 字段 | Rust 对照 | 入口 |",
        "|---|---|---|---:|---:|---|---|",
    ]

    def first_link(row):
        """从一个能力的锚点中选取首个实际声明。"""
        if not row["Rust入口"]:
            return "—"
        location, name = row["Rust入口"].split(" | ")[0].split("#")
        path, n = location.split(":")
        return f"[`{name}`](../../{path}#L{n})"

    def row_link(row):
        """链接到离线检索页内的一条记录。"""
        key = row["编号"]
        return f"[{key}](index.html#{key})"

    grouped = collections.defaultdict(list)
    for row in rows:
        if row["Rust对照"] == "角色耦合":
            grouped[row["公共能力"]].append(row)
        if row["分类"] != "类":
            continue
        name = row["0627原名"]
        file, n = row["补全定位"].split(":")
        link = f"[`{name}`](../../{SOURCE.relative_to(ROOT).as_posix()}/{file}#L{n})"
        parent = row["参数类型或声明"].removeprefix("extends ").replace("无登记父类", "—")
        entries = [x for x in rows if x["所属或触发范围"] == name]
        methods = [x["0627原名"] for x in entries if x["分类"] == "成员方法"]
        fields = sum(x["分类"] == "字段" for x in entries)
        lines.append(f'| {row_link(row)} | {link} | {parent} | {len(set(methods))} / {len(methods)} | {fields} | {row["Rust对照"]} | {first_link(row)} |')
    lines.extend(["", "## 仍由角色层协调的职责", "",
                  "同一职责可能涉及多个受体、不同参数或返回值。这里只合并审阅顺序，逐次调用仍可单独打开。", "",
                  "| 职责 | 调用点 | 入口 | 复用边界 |", "|---|---|---|---|"])
    for name, items in sorted(grouped.items(), key=lambda entry: -len(entry[1])):
        sample = next((x for x in items if "未确认60版复仇者执行器" not in x["Rust复用边界"]), items[0])
        links = " ".join(row_link(row) for row in items)
        lines.append(f'| {name} | {links} | {first_link(sample)} | {sample["Rust复用边界"]} |')
    return "\n".join(lines) + "\n"


def main():
    """默认只读检查，明确刷新时才更新表中行号、来源指纹和离线页。"""
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="只读校验（默认）")
    mode.add_argument("--refresh", action="store_true", help="审阅源文件改动后刷新行号、指纹与检索页")
    parser.add_argument("--pe", type=Path, help="可选的0627-static.pe分析副本")
    options = parser.parse_args()
    with TABLE.open(encoding="utf-8-sig", newline="") as src:
        rows = list(csv.DictReader(src, delimiter="\t"))
    inputs = verify(rows, options.refresh)
    if options.pe:
        check_image(rows, options.pe)
        print("0627 登记调用、回调查名与调用、VM原表校验通过")
    exe = ROOT / "raw-exe/DNF.exe"
    if exe.exists():
        require(digest(exe) == EXE_HASH, "本地60版EXE指纹不符")
    fingerprints = "源码文件\tSHA-256\n" + "".join(f"{p.relative_to(ROOT).as_posix()}\t{digest(p)}\n" for p in sorted(inputs))
    old = PAGE.read_text(encoding="utf-8")
    page = render(rows, old)
    directory = index_markdown(rows)
    if options.refresh:
        buf = io.StringIO()
        writer = csv.DictWriter(buf, fieldnames=list(rows[0]), delimiter="\t", lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
        TABLE.write_bytes(buf.getvalue().encode("utf-8-sig"))
        SNAPSHOT.write_bytes(fingerprints.encode())
        PAGE.write_bytes(page.encode())
        DIRECTORY.write_bytes(directory.encode())
    else:
        require(SNAPSHOT.read_text(encoding="utf-8") == fingerprints, "所引源码已变化，请先检查差异再刷新")
        require(page == old, "检索页数据与TSV不符")
        require(DIRECTORY.read_text(encoding="utf-8") == directory, "类与角色分派索引需要刷新")
    print(f"已核对 {len(rows)} 条记录，{len(inputs)} 个引用文件")
    for kind in (*KINDS, "全部"):
        counts = collections.Counter(x["Rust对照"] for x in rows if kind == "全部" or x["分类"] == kind)
        print(kind, " ".join(f"{key} {counts[key]}" for key in VERDICTS))


if __name__ == "__main__":
    main()
