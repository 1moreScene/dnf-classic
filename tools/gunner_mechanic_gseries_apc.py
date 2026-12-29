"""从 Citris-60 全部登记 AIC 追踪枪手机械技能的学习、快捷栏、AI 选择、KEY 输入及 EQU。"""
from collections import Counter
import hashlib
import json
from pathlib import Path
import re

from audit_death_actions import registry
from gunner_common_evidence import original_pvf
from item_script_research import registry as item_registry
from noirpera_apc_audit import section, pairs, script_path

SKILLS = {27, 28, 29, 42, 43, 46, 50, 59, 63, 67, 68, 79, 80, 81, 83, 95, 96}
SLOTS = "asdfgh"


def scripts(archive, path, body, quick):
    """按 53EBF0 展开可达的按键流。只把事件和动作选择的返回值作为技能入口。"""
    values = re.findall(r"\x60([^\x60]*)\x60", section(body, "key stream"))
    names = []
    while values:
        first = values.pop(0)
        if first.lower().endswith(".key"):
            names.append((Path(first).stem.lower(), script_path(path, "key", first)))
        else:
            file = script_path(path, "key", values.pop(0))
            names.append((first.lower() or Path(file).stem, file))
    keys = dict(names)
    ai = re.findall(r"\x60([^\x60]*)\x60", section(body, "ai pattern"))
    todo = [script_path(path, "ai", file) for file in ai[::2] if file]
    sources = set()
    selected = {}
    checks = set()
    while todo:
        file = todo.pop()
        if file in sources:
            continue
        sources.add(file)
        text = archive.read(file).decode("cp949").lower()
        for name in re.findall(r"\[import ai\]\s*\x60([^\x60]+)\x60", text):
            todo.append(script_path(path, "ai", name))
        checks.update(map(int, re.findall(r"(?:\[check use skill\]|\x60is the skill in cooltime\(\)\x60)\s*(\d+)", text)))
        for m in re.finditer(r"\[return(?: str)?\]\s*(?:\x60([^\x60]*)\x60|(-?\d+))", text):
            name = m[1]
            source = keys.get(name)
            if m[2] and 0 <= int(m[2]) < len(names):
                name, source = names[int(m[2])]
            if source:
                selected.setdefault(source, []).append([file, text.count("\n", 0, m.start()) + 1, name])
    todo = list(selected)
    rows = {}
    while todo:
        file = todo.pop()
        if file in rows:
            continue
        text = archive.read(file).decode("cp949").lower()
        imports = []
        for name in re.findall(r"\[import key\]\s*\x60([^\x60]+)\x60", text):
            target = next((f for _, f in names if Path(f).name == name), script_path(path, "key", name))
            imports.append(target)
            todo.append(target)
        inputs = []
        for m in re.finditer(r"\[input\]\s*(?:\[state check2?\]\s*)?\x60([^\x60]*)\x60\s*(-?\d+)", text):
            key = m[1]
            slot = SLOTS.index(key) if len(key) == 1 and key in SLOTS else None
            direct = re.fullmatch(r"skill:(\d+)", key)
            skill = int(direct[1]) if direct else quick[slot][0] if slot is not None and slot < len(quick) else None
            inputs.append([text.count("\n", 0, m.start()) + 1, key, int(m[2]), skill])
        rows[file] = dict(callers=selected.get(file, []), inputs=inputs, imports=imports)
    reached = sorted({k for row in rows.values() for _, _, _, k in row["inputs"] if k in SKILLS})
    return dict(checks=sorted(checks & SKILLS), reached=reached, rows=rows)


def collect(archive):
    """逐条检查全量 AIC。保留所有快捷槽位和未命中输入的技能，防止将声明误报为发动。"""
    jobs = Counter()
    result = {}
    equipment = {row["id"]: row["path"] for row in item_registry(archive, "equipment/equipment.lst")}
    for index, path in registry(archive, "aicharacter").items():
        text = archive.read(path).decode("cp949").lower()
        info = re.search(r"\[minimum info\](.*?)(?=\[)", text, re.S)[1].split()
        job = int(info[1])
        jobs[job] += 1
        if job not in (2, 5):
            continue
        quick = pairs(section(text, "quick skill"))
        learned = pairs(section(text, "skill"))
        keys = scripts(archive, path, text, quick)
        custom = pairs(section(text, "custom skill level"), 4)
        if not keys["reached"] and not any(row[0] in SKILLS for row in quick + learned + custom):
            continue
        overrides = {name: section(text, name).split() for name in ("skill data up", "skill correction")}
        items = [(i, a, b, equipment[i]) for i, a, b in pairs(section(text, "equipment"), 3)]
        result[index] = dict(path=path, job=job, grow=int(info[2]), level=int(info[5]),
                             quick=quick, learned=learned, equipment=items, custom=custom, overrides=overrides,
                             limited=list(map(int, section(text, "limit passiveobject").split())), **keys)
    return dict(sha256=hashlib.sha256(archive.data).hexdigest(), jobs=dict(jobs), apcs=result)


def main():
    """输出复核清单与简表，输入记录只表示静态可达，不代表 AI 在实际对局选中。"""
    data = collect(original_pvf())
    folder = Path(__file__).resolve().parents[1] / "artifacts/mechanic-gseries"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "apc.json").write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n")
    print(data["jobs"])
    for index, a in data["apcs"].items():
        print(index, a["job"], a["path"], "KEY", a["reached"], "AI", a["checks"], "limit", a["limited"])


if __name__ == "__main__":
    main()
