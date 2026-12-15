"""只读清点本地 Citris PVF 的全部 EQU、STK、CRE、PET，并生成可复核的物品标签资料。"""
from __future__ import annotations

import argparse
import bisect
import collections
import hashlib
import json
import re
import struct
import sys
from pathlib import Path

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive
from test_pvf import TOKEN_RE, decode

OUTPUT = ROOT / "docs/pvf-script/items"
EXTENSIONS = ("equ", "stk", "cre", "pet")
FAMILY_NAMES = {"equ": "EQU 装备", "stk": "STK 可堆叠物品", "cre": "CRE 宠物", "pet": "PET"}
REGISTRIES = {
    "equ": "equipment/equipment.lst",
    "stk": "stackable/stackable.lst",
    "cre": "creature/creature.lst",
}
# 区间均从已知指令边界起读；只表示本次静态定位范围，不声称覆盖完整机制。
CODE_RANGES = {
    "equipment_ability": (0x8D3360, 0x8D8070),
    "stackable": (0x8D8102, 0x8D9E1C),
    "equipment": (0x8DB3F2, 0x8DE522),
    "pet": (0x90196D, 0x901CF0),
    "creature": (0x901E19, 0x902CE3),
    "creature_common": (0x902DD0, 0x9032E4),
}


def digest(raw):
    """计算来源正文的 SHA-256。"""
    return hashlib.sha256(raw).hexdigest()


def norm(path):
    """沿用归档的 ASCII 路径比较方式，不改写字符串参数。"""
    return path.replace("\\", "/").translate(str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz"))


def lex(text):
    """保留词法位置与注释，畸形输入只记录已识别前缀，不擅自修复样例。"""
    tokens, comments, diagnostics = [], [], []
    newlines = [m.start() for m in re.finditer("\n", text)]
    cursor = 0
    for match in TOKEN_RE.finditer(text):
        kind, value = match.lastgroup, match.group()
        line = bisect.bisect_left(newlines, match.start()) + 1
        if cursor != match.start() or kind == "atom" and value.startswith(("`", "[", "/*")):
            diagnostics.append(dict(line=line, character_offset=cursor, reason="词法不完整；仅统计此前前缀"))
            break
        token = dict(kind=kind, value=value, line=line, start=match.start(), end=match.end())
        if kind in ("tag", "quoted", "atom"):
            tokens.append(token)
        elif kind in ("line", "block"):
            comments.append(token)
        cursor = match.end()
    else:
        if cursor != len(text):
            diagnostics.append(dict(character_offset=cursor, reason="存在未识别的尾部"))
    return tokens, comments, diagnostics


def registry(archive, path):
    """逐行保存编号与路径，保留不同编号引用同一正文及重复注册的证据。"""
    _, text = decode(archive.read(path))
    tokens, _, diagnostics = lex(text)
    if diagnostics or len(tokens) % 2:
        raise ValueError(f"注册清单词法异常：{path}")
    root = path.rsplit("/", 1)[0]
    rows = []
    for i in range(0, len(tokens), 2):
        number, name = tokens[i:i + 2]
        if number["kind"] != "atom" or name["kind"] != "quoted":
            raise ValueError(f"注册清单参数异常：{path}:{number['line']}")
        rows.append(dict(id=int(number["value"], 10), path=norm(root + "/" + name["value"][1:-1]), line=number["line"]))
    return rows


def shape(values):
    """用词法类型记录观测参数，区分反引号、文本引用、整数和浮点，不据此规定官方语法。"""
    result = []
    for token in values:
        value = token["value"]
        if token["kind"] == "quoted":
            kind = "反引号"
        elif re.fullmatch(r"<\d+::[^>]*>", value):
            kind = "文本引用"
        elif re.fullmatch(r"[+-]?\d+", value):
            kind = "整数"
        elif re.fullmatch(r"[+-]?(?:\d*\.\d+|\d+\.\d*)(?:[eE][+-]?\d+)?", value):
            kind = "浮点"
        else:
            kind = "其他原子"
        if result and result[-1][0] == kind:
            result[-1][1] += 1
        else:
            result.append([kind, 1])
    return "，".join(f"{kind}×{count}" for kind, count in result) or "无直接参数"


def source_example(path, raw, text, token, values, comments, end, ids):
    """保存原路径、行号、参数和片段哈希；注释仅归属于当前标签后的区间。"""
    sample = dict(path=path, line=token["line"], entry_sha256=digest(raw), ids=ids,
                  arguments=[v["value"] for v in values[:32]], argument_count=len(values),
                  snippet=text[token["start"]:min(end, token["start"] + 1500)].rstrip())
    nearby = [dict(line=c["line"], text=c["value"]) for c in comments
              if token["end"] <= c["start"] < end]
    if nearby:
        sample["comments"] = nearby[:12]
    return sample


def scan(archive):
    """扫描所有物品脚本，并将注册编号、独立正文、样例与未注册条目分别计数。"""
    registries, ids_by_path, families_by_path = {}, collections.defaultdict(list), {}
    for ext, path in REGISTRIES.items():
        rows = registry(archive, path)
        registries[ext] = dict(path=path, sha256=digest(archive.read(path)), rows=rows)
        for row in rows:
            ids_by_path[row["path"]].append(row["id"])
            if row["path"] in families_by_path and families_by_path[row["path"]] != ext:
                raise ValueError(f"同一正文进入不同脚本注册清单：{row['path']}")
            families_by_path[row["path"]] = ext
    groups = {ext: dict(files=0, bytes=0, registered_files=0, tags={}, quoted_values={}, types={}, diagnostics=[])
              for ext in EXTENSIONS}
    files, sample_texts = [], {}
    for path in sorted(archive.by_path):
        ext = path.rsplit(".", 1)[-1]
        if ext not in groups:
            continue
        raw = archive.read(path)
        content, text = decode(raw)
        ids = sorted(ids_by_path.get(path, []))
        if text is None:
            raise ValueError(f"物品脚本不能严格解码：{path}: {content}")
        tokens, comments, diagnostics = lex(text)
        # stackable.lst 实际注册 1657 份 .equ 后缀正文，须按注册入口及声明识别 STK。
        family = families_by_path.get(path)
        if family is None:
            if any(t["kind"] == "tag" and t["value"] == "[stackable type]" for t in tokens):
                family = "stk"
            else:
                family = ext
        group = groups[family]
        group["files"] += 1
        group["bytes"] += len(raw)
        group["registered_files"] += bool(ids)
        if diagnostics:
            group["diagnostics"].append(dict(path=path, sha256=digest(raw), diagnostics=diagnostics))
        fields = []
        for i, token in enumerate(tokens):
            if token["kind"] == "tag":
                fields.append((i, token))
        declared_type = None
        type_tag = {"equ": "[equipment type]", "stk": "[stackable type]"}.get(family)
        for i, token in fields:
            if token["value"] == type_tag and i + 1 < len(tokens) and tokens[i + 1]["kind"] == "quoted":
                declared_type = tokens[i + 1]["value"][1:-1]
                break
        role = "三表注册正文" if ids else "样例" if "sample" in path else "三表外正文"
        files.append(dict(path=path, sha256=digest(raw), length=len(raw), ids=ids, type=declared_type, role=role, family=family, extension=ext))
        if "sample" in path:
            sample_texts[path] = dict(sha256=digest(raw), text=text)
        type_row = group["types"].setdefault(declared_type or "（无类型声明）", dict(files=0, registered_files=0, registered_ids=0, examples=[]))
        type_row["files"] += 1
        type_row["registered_files"] += bool(ids)
        type_row["registered_ids"] += len(ids)
        if len(type_row["examples"]) < 2:
            type_row["examples"].append(dict(path=path, ids=ids))
        seen_tags, seen_values = set(), set()
        for field_index, (i, token) in enumerate(fields):
            stop = fields[field_index + 1][0] if field_index + 1 < len(fields) else len(tokens)
            end = fields[field_index + 1][1]["start"] if field_index + 1 < len(fields) else len(text)
            values = tokens[i + 1:stop]
            tag = token["value"]
            row = group["tags"].setdefault(tag, dict(count=0, files=0, roles={}, shapes={}, examples=[], sample_comments=[]))
            row["count"] += 1
            row["files"] += tag not in seen_tags
            seen_tags.add(tag)
            row["roles"][role] = row["roles"].get(role, 0) + 1
            fmt = shape(values)
            row["shapes"][fmt] = row["shapes"].get(fmt, 0) + 1
            if len(row["examples"]) < 3:
                row["examples"].append(source_example(path, raw, text, token, values, comments, end, ids))
            if "sample" in path and any(token["end"] <= c["start"] < end for c in comments):
                row["sample_comments"].append(source_example(path, raw, text, token, values, comments, end, ids))
            for value in values:
                if value["kind"] != "quoted" or not re.fullmatch(r"`\[[^\]\r\n]+\]`", value["value"]):
                    continue
                literal = value["value"][1:-1]
                key = (tag, literal)
                entry = group["quoted_values"].setdefault(tag, {}).setdefault(literal, dict(count=0, files=0, example=dict(path=path, line=value["line"])))
                entry["count"] += 1
                entry["files"] += key not in seen_values
                seen_values.add(key)
    for ext, reg in registries.items():
        paths = collections.Counter(r["path"] for r in reg["rows"])
        numbers = collections.Counter(r["id"] for r in reg["rows"])
        reg.update(registration_count=len(reg["rows"]), unique_paths=len(paths), unique_ids=len(numbers),
                   extensions=dict(sorted(collections.Counter(p.rsplit(".", 1)[-1] for p in paths).items())),
                   aliases={p: sorted(ids_by_path[p]) for p, count in paths.items() if count > 1},
                   duplicate_ids={str(n): c for n, c in numbers.items() if c > 1},
                   missing_paths=sorted(p for p in paths if p not in archive.by_path))
    return dict(groups=groups, registries=registries), files, sample_texts


def wide_string(raw, offset, address):
    """读取 EXE 内有界 UTF-16 字符串，用于核对原始指针。"""
    try:
        start = offset(address)
    except ValueError:
        return None
    for size in range(0, 256, 2):
        if raw[start + size:start + size + 2] == b"\0\0":
            try:
                return raw[start:start + size].decode("utf-16le")
            except UnicodeError:
                return None
    return None


def exe_evidence():
    """沿已知解析器指令边界记录标签字符串的直接立即数引用，不把引用等同于语义消费。"""
    raw, base, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    if digest(raw) != EXE_HASH:
        raise ValueError("EXE 与已有证据版本不一致，需要先复核地址")
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.skipdata = True
    ranges, refs = {}, collections.defaultdict(list)
    instructions_by_range = {}
    for name, (start, end) in CODE_RANGES.items():
        chunk = raw[offset(start):offset(end - 1) + 1]
        instructions = list(engine.disasm_lite(chunk, start))
        instructions_by_range[name] = instructions
        ranges[name] = dict(start=hex(start), end_exclusive=hex(end), sha256=digest(chunk))
        for i, (address, size, mnemonic, operands) in enumerate(instructions):
            if mnemonic not in ("push", "mov"):
                continue
            match = re.search(r"(?:^|, )0x([0-9a-f]+)$", operands)
            if not match:
                continue
            pointer = int(match[1], 16)
            value = wide_string(raw, offset, pointer)
            if value is None or not re.fullmatch(r"\[[^\]\r\n]+\]", value):
                continue
            refs[value].append(dict(range=name, instruction=hex(address), string_va=hex(pointer),
                                    mnemonic=mnemonic, operands=operands))
    # 类型分支由顺序反汇编提取；寄存器值另由入口 8D808E/8D8090 确认。
    types = []
    instructions = instructions_by_range["stackable"]
    current = None
    for address, size, mnemonic, operands in instructions:
        if not 0x8D8449 <= address < 0x8D88D8:
            continue
        if mnemonic == "push" and operands.startswith("0x"):
            value = wide_string(raw, offset, int(operands, 16))
            if value and value.startswith("["):
                current = dict(value=value, comparison=hex(address))
        if current and mnemonic == "mov" and operands.startswith("dword ptr [esi + 0xa4], "):
            rhs = operands.rsplit(", ", 1)[1]
            code = {"edi": 0, "ebx": 7}.get(rhs)
            if code is None:
                code = int(rhs, 0)
            current.update(code=code, assignment=hex(address))
            types.append(current)
            current = None
    slots = []
    for index in range(23):
        pointer = struct.unpack_from("<I", raw, offset(0xFECB70) + index * 4)[0]
        slots.append(dict(code=index, value=wide_string(raw, offset, pointer), string_va=hex(pointer)))
    shared_calls = []
    for name, instructions in instructions_by_range.items():
        for address, size, mnemonic, operands in instructions:
            if mnemonic == "call" and operands == "0x8d3360":
                shared_calls.append(dict(range=name, instruction=hex(address), target="0x8d3360"))
    # 保存关键原指令，方便人工检查提取算法之外的寄存器初始化与类型数据流。
    proof = {}
    for name, start, end in (("stackable_type", 0x8D8427, 0x8D88D8),
                             ("stackable_registers", 0x8D808E, 0x8D8095),
                             ("enchant_shared_reader", 0x8D9A47, 0x8D9AF0),
                             ("stackable_weight", 0x8D82EF, 0x8D831E),
                             ("hp_recovery", 0x8D91BC, 0x8D9270)):
        proof[name] = [dict(va=hex(a), mnemonic=m, operands=o) for a, _, m, o in
                       engine.disasm_lite(raw[offset(start):offset(end)], start)]
    return dict(sha256=digest(raw), image_base=hex(base), ranges=ranges, tag_references=dict(sorted(refs.items())),
                stackable_types=sorted(types, key=lambda r: r["code"]), equipment_types=slots,
                shared_ability_calls=shared_calls, instructions=proof,
                scope="已知指令区间的静态引用与赋值；未验证完整解析器、条件执行、对象生命周期或联机结算")


def meaning_for(meanings, ext, tag):
    """按原始拼写选择已复核说明；结束标签只关联原开始标签，未知项明确待证。"""
    closing = tag.startswith("[/")
    opening = "[" + tag[2:] if closing else tag
    record = meanings.get(ext, {}).get(opening) or meanings.get("common", {}).get(opening)
    if record is None:
        return dict(meaning="结束标记；对应开始项的含义待证" if closing else "待证：当前只有脚本实例及静态定位，未确认字段含义", evidence="待证", sources=[])
    if isinstance(record, list):
        definition = meanings["evidence_definitions"][record[1]]
        result = dict(meaning=record[0], evidence=definition["level"], sources=definition["sources"])
    else:
        result = dict(record)
    if closing:
        result["meaning"] = "结束 " + opening + " 段；" + result["meaning"]
        result["evidence"] = "词法结束标记；开始项：" + result["evidence"]
    return result


def md(value):
    """转义 Markdown 表格单元格而不改动数据文件中的原始文本。"""
    return str(value).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("|", "&#124;").replace("\r", "").replace("\n", "<br>")


def family_refs(report, family, tag):
    """只给当前脚本族展示相关解析区间，避免同名标签的其它消费者挤占定位列。"""
    allowed = {"equ": {"equipment", "equipment_ability"}, "stk": {"stackable", "equipment_ability"},
               "cre": {"creature", "creature_common"}, "pet": {"pet"}}[family]
    return [r for r in report["exe"]["tag_references"].get(tag, []) if r["range"] in allowed]


def render(report, meanings, samples):
    """生成逐类型标签、枚举原拼写、样例注释和注册分类文档。"""
    documents = {}
    for ext, group in report["groups"].items():
        lines = [f"# {FAMILY_NAMES[ext]}脚本标签", "", "由 `tools/item_script_research.py` 从来源 PVF 重建。版本、边界和计数规则见 [调研说明](README.md)。", "",
                 f"正文 {group['files']} 份，注册正文 {group['registered_files']} 份；标签原拼写 {len(group['tags'])} 个（包含结束标签）。", "",
                 "下列参数是下一标签之前的观测词法形状，不是已经验证的参数语法。同名标签可出现在基础属性、套装、附魔、条件等不同作用域；表格没有将其合并为常驻效果。", "",
                 "| 原标签 | 中文含义与边界 | 含义证据 | 次数 / 文件 | 最常见直接参数 | 首例 | EXE 指令定位 |", "| --- | --- | --- | ---: | --- | --- | --- |"]
        for tag, row in sorted(group["tags"].items()):
            meaning = meaning_for(meanings, ext, tag)
            row["semantics"] = meaning
            refs = family_refs(report, ext, tag)
            example = row["examples"][0]
            fmt = sorted(row["shapes"].items(), key=lambda r: (-r[1], r[0]))[0][0]
            citations = "；".join(meaning.get("sources", []))
            meaning_text = meaning["meaning"] + (" 来源：" + citations if citations else "")
            lines.append("| " + " | ".join(md(v) for v in (tag, meaning_text, meaning["evidence"],
                         f"{row['count']} / {row['files']}", fmt, f"{example['path']}:{example['line']}",
                         "、".join(r["range"] + ":" + r["instruction"] for r in refs[:5]) or "本次区间无同名直接引用")) + " |")
        lines += ["", "## 反引号内的方括号字符串", "", "以下是参数值，不能当成标签。上下文只表示最近的前置标签，不代替嵌套语法或运行时解释。", "",
                  "| 前置标签 | 原参数值 | 次数 / 文件 | 位置 |", "| --- | --- | ---: | --- |"]
        for tag, values in sorted(group["quoted_values"].items()):
            for value, row in sorted(values.items()):
                example = row["example"]
                lines.append("| " + " | ".join(md(v) for v in (tag, value, f"{row['count']} / {row['files']}", f"{example['path']}:{example['line']}")) + " |")
        documents[f"{ext}.md"] = "\n".join(lines) + "\n"
    lines = ["# 原 PVF 物品样例与注释", "", "原文保留，包括过时写法、拼写和畸形引号。样例只证明作者注释和实例，不证明本 EXE 仍支持全部字段。", ""]
    for path, data in sorted(samples.items()):
        lines += [f"## {path}", "", f"条目 SHA-256：`{data['sha256']}`。行号按解码后的 LF 计数。", "", "```text"]
        lines += [f"{i:4}: {line.rstrip(chr(13))}" for i, line in enumerate(data["text"].split("\n"), 1)]
        lines += ["```", ""]
    documents["samples.md"] = "\n".join(lines)
    lines = ["# 物品注册类型与编号", "", "类型由正文标签和 EXE 类型表决定，不能按目录、编号范围或 .stk 扩展名推断。注册编号数和独立脚本数分别统计。", "",
             "| 类型 | EXE 值 | 独立正文 | 注册正文 | 注册编号 | 含义与边界 |", "| --- | ---: | ---: | ---: | ---: | --- |"]
    for ext, table in (("equ", report["exe"]["equipment_types"]), ("stk", report["exe"]["stackable_types"])):
        for native in table:
            value = native["value"]
            row = report["groups"][ext]["types"].get(value, {})
            explanation = meanings.get("types", {}).get(value, "待证；此处只确认 EXE 类型编号")
            lines.append("| " + " | ".join(md(v) for v in (f"{ext.upper()} {value}", native["code"], row.get("files", 0), row.get("registered_files", 0), row.get("registered_ids", 0), explanation)) + " |")
    lines += ["", "## PVF 有类型声明而本次 EXE 类型表未匹配的值", ""]
    for ext, table in (("equ", report["exe"]["equipment_types"]), ("stk", report["exe"]["stackable_types"])):
        native_values = {v["value"] for v in table}
        for value, row in sorted(report["groups"][ext]["types"].items()):
            if value not in native_values:
                lines.append(f"- .{ext} `{value}`：{row['files']} 份，注册 {row['registered_files']} 份；首例 `{row['examples'][0]['path']}`。")
    lines += ["", "## 多个编号引用同一脚本", "", "全部关系见 `evidence.json` 的 registries.*.aliases 和 `files.tsv` 的 ids 列。不能按文件数代替物品编号数，也不能静默用最后一个编号覆盖前面的编号。", ""]
    for ext, reg in report["registries"].items():
        lines.append(f"- {FAMILY_NAMES[ext]}：注册行 {reg['registration_count']}，独立编号 {reg['unique_ids']}，独立路径 {reg['unique_paths']}，多编号路径 {len(reg['aliases'])}，缺失路径 {len(reg['missing_paths'])}，重复编号 {len(reg['duplicate_ids'])}；后缀分布 {reg['extensions']}。")
    documents["types.md"] = "\n".join(lines) + "\n"
    lines = ["# 待证标签与下一步证据", "", "这里列出尚无可靠含义证据的全部开标签。已有说明的字段也可能缺少执行、生命周期或联机证据，须继续遵守各条边界。", "",
             "| 脚本族 | 原标签 | 实例参数（最多前 32 项） | 位置 | 同族 EXE 引用 |", "| --- | --- | --- | --- | --- |"]
    for ext, group in report["groups"].items():
        for tag, row in sorted(group["tags"].items()):
            if tag.startswith("[/") or row["semantics"]["evidence"] != "待证":
                continue
            example = row["examples"][0]
            refs = family_refs(report, ext, tag)
            lines.append("| " + " | ".join(md(v) for v in (ext.upper(), tag, " ".join(example["arguments"]),
                         f"{example['path']}:{example['line']}", "、".join(r["instruction"] for r in refs) or "本次区间无同名直接引用")) + " |")
    documents["pending.md"] = "\n".join(lines) + "\n"
    all_values = {tag for group in report["groups"].values() for tag in group["tags"]}
    lines = ["# EXE 区间内的其它方括号字符串", "", "这些原字符串未作为当前四族 PVF 的标签出现。它们可能是类型值、属性名、结束标记或当前未使用的声明。直接引用本身不能证明本版本支持该脚本语法。", "",
             "| 原字符串 | 原指令区间与地址 |", "| --- | --- |"]
    for tag, refs in sorted(report["exe"]["tag_references"].items()):
        if tag not in all_values:
            lines.append("| " + md(tag) + " | " + "、".join(r["range"] + ":" + r["instruction"] for r in refs) + " |")
    documents["exe-strings.md"] = "\n".join(lines) + "\n"
    return documents


def build(source_path, output):
    """直接读取用户原 PVF，并比较项目副本；不提取资源、不修改归档。"""
    source = Archive.open(source_path)
    report, files, samples = scan(source)
    workspace_path = ROOT / "dnf-client/Script.pvf"
    workspace = Archive.open(workspace_path)
    changes = []
    for path in sorted(source.by_path.keys() | workspace.by_path.keys()):
        left, right = source.by_path.get(path), workspace.by_path.get(path)
        if left is None or right is None or (left["length"], left["crc32"]) != (right["length"], right["crc32"]):
            a = source.read(path) if left else None
            b = workspace.read(path) if right else None
            changes.append(dict(path=path, source_sha256=digest(a) if a is not None else None,
                                workspace_sha256=digest(b) if b is not None else None))
    report.update(schema_version=1, source=dict(config="config/sources.local.json:client/Script.pvf", sha256=digest(source.data),
                  version=source.version, guid=source.guid, entry_count=len(source.entries)),
                  workspace=dict(path="dnf-client/Script.pvf", sha256=digest(workspace.data), differences=changes), exe=exe_evidence())
    meanings = json.loads((output / "meanings.json").read_text(encoding="utf-8"))
    if meanings["source_sha256"] != report["source"]["sha256"] or meanings["exe_sha256"] != report["exe"]["sha256"]:
        raise ValueError("中文含义证据绑定的 PVF/EXE 版本发生变化，须先复核再生成")
    documents = render(report, meanings, samples)
    for reg in report["registries"].values():
        del reg["rows"]
    documents["evidence.json"] = json.dumps(report, ensure_ascii=False, indent=2) + "\n"
    documents["files.tsv"] = "path\tsha256\tbytes\tids\ttype\trole\tfamily\textension\n" + "".join(
        "\t".join((r["path"], r["sha256"], str(r["length"]), ",".join(map(str, r["ids"])), r["type"] or "", r["role"], r["family"], r["extension"])) + "\n" for r in files)
    return report, documents


def main():
    """生成或逐字节核验调研产物，来源配置只用于读取。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--output", type=Path, default=OUTPUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    report, documents = build(args.source or load_sources()["client"] / "Script.pvf", args.output)
    mismatches = []
    for name, text in documents.items():
        path = args.output / name
        if args.check:
            if not path.exists() or path.read_bytes() != text.encode("utf-8"):
                mismatches.append(name)
        else:
            path.write_bytes(text.encode("utf-8"))
    summary = {ext: dict(files=g["files"], registered_files=g["registered_files"], tags=len(g["tags"]),
                        opening_tags=sum(not t.startswith("[/") for t in g["tags"]), diagnostics=len(g["diagnostics"]),
                        pending=sum(not t.startswith("[/") and r["semantics"]["evidence"] == "待证" for t, r in g["tags"].items()))
               for ext, g in report["groups"].items()}
    print(json.dumps(dict(source=report["source"], groups=summary, differences=len(report["workspace"]["differences"]), mismatches=mismatches), ensure_ascii=False, indent=2))
    if mismatches:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
