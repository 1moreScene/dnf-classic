"""核对本地 Citris-60 的末动作召唤声明及地图摆放。只读脚本，不执行 ACT 条件。"""
from collections import Counter, defaultdict
from functools import cache
import hashlib
import posixpath
import re

from town_area_resources import Archive, ROOT

CLIENT = ROOT / "dnf-client"
ENTRY = re.compile(r"(?mi)^\[(last action|down action)\]\s*`([^`]+)`")
COMMAND = re.compile(r"(?mi)^\[(CREATE PASSIVEOBJECT|SUMMON MONSTER)\]\s*\[INDEX\]\s*(\d+)\b")
BLOCK = re.compile(r"(?ms)^\[(monster|monster condition|passive object|special passive object)\]\s*(.*?)^\[/\1\]")


def relative(owner, name):
    """按引用文件目录解析脚本，统一 PVF 的大小写与分隔符。"""
    return posixpath.normpath(posixpath.join(posixpath.dirname(owner), name.replace("\\", "/"))).lower()


def registry(pvf, kind):
    """按登记编号逐项读取，保留多个编号共用一份脚本的情况。"""
    path = f"{kind}/{kind}.lst"
    lines = pvf.read(path).decode("cp949").splitlines()
    return {int(i): relative(path, p.strip("`")) for i, p in zip(lines[::2], lines[1::2], strict=True)}


def original_monster_archive():
    """工厂证据使用原版归档的摘要。项目 PVF 的地图修订不改变怪物表，逐份核对 MOB 正文。"""
    from version_manifest import load_sources
    original = Archive.open(load_sources()['client'] / 'Script.pvf')
    local = Archive.open(CLIENT / 'Script.pvf')
    if local.read('monster/monster.lst') != original.read('monster/monster.lst'):
        raise ValueError('项目 monster.lst 与 Citris-60 不一致')
    for index, path in registry(original, 'monster').items():
        if local.read(path) != original.read(path):
            raise ValueError(f'项目 MOB 与 Citris-60 不一致 {index} {path}')
    return original


def placements(text):
    """依照 dungeon_map.rs 跳过精英属性、箱内记录和地狱派对，只返回实际摆放的主体。"""
    for tag, block in BLOCK.findall(text):
        fields = block.splitlines()
        row = 0
        while row < len(fields):
            mob = tag.startswith("monster")
            yield "monster" if mob else "passiveobject", int(fields[row])
            if mob:
                kind = fields[row + 9]
                row += 10
                if kind in ("`[champion]`", "`[super champion]`"):
                    row += 1 + int(fields[row])
                elif kind not in ("`[normal]`", "`[boss]`"):
                    raise ValueError(kind)
            elif tag == "passive object":
                row += 4
            else:
                count = int(fields[row + 4])
                row += 5
                for _ in range(count):
                    if fields[row] == "`[hellparty]`":
                        row = fields.index("`[/hellparty]`", row + 1) + 1
                    else:
                        row += 6
        if row != len(fields):
            raise ValueError((tag, row, len(fields)))


def audit():
    """查找末动作和倒地动作中直接或经被动对象引用的召唤，并对照原档已复核的路径。"""
    pvf = Archive.open(CLIENT / "Script.pvf")
    print("PVF", pvf.version, hashlib.sha256(pvf.data).hexdigest())
    catalogs = {kind: registry(pvf, kind) for kind in ("monster", "passiveobject", "map")}

    @cache
    def script(path):
        """保留 PVF 原始行序，复用重复出现的 ACT。"""
        return pvf.read(path).decode("cp949", "replace")

    names = {}
    for kind in ("monster", "passiveobject"):
        lines = (CLIENT / "Strings" / f"{kind}.txt").read_text(encoding="gb18030", errors="replace")
        names[kind] = dict(line.split(">", 1) for line in lines.splitlines() if ">" in line)

    def label(kind, index):
        """从原版 Strings 解析名称，缺少名称时仍显示登记编号。"""
        path = catalogs[kind][index]
        key = re.search(r"\[name\]\s*<\d+::([^>]+)>", script(path))
        return f"{index} {names[kind].get(key[1], key[1])}" if key else str(index)

    locations = defaultdict(Counter)
    for index, path in catalogs["map"].items():
        if path.endswith(".map"):
            for key in placements(script(path)):
                locations[key][index] += 1

    acts = [p for p in pvf.by_path if p.endswith(".act")]
    summons = sum(pvf.read(p).upper().count(b"[SUMMON MONSTER]") for p in acts)
    print("ACT 总数", len(acts), "召唤声明", summons)
    missing = set()

    def trace(path, visited):
        """只追固定编号的创建指令，按当前路径防止循环，列出子对象引用的全部 ACT。"""
        if path in visited:
            return
        if path not in pvf.by_path:
            missing.add(path)
            return
        text = script(path)
        commands = COMMAND.findall(text)
        if len(commands) != len(re.findall(r"(?mi)^\[(?:CREATE PASSIVEOBJECT|SUMMON MONSTER)\]", text)):
            raise ValueError(f"需复核指令参数 {path}")
        for command, number in sorted(set(commands)):
            index = int(number)
            if command.upper() == "SUMMON MONSTER":
                yield (path, label("monster", index)), index
            else:
                obj = catalogs["passiveobject"].get(index)
                if obj not in pvf.by_path:
                    missing.add(f"{path} → OBJ {index}")
                    continue
                for name in re.findall(r"(?i)`([^`]+\.act)`", script(obj)):
                    for route, target in trace(relative(obj, name), visited | {path}):
                        yield (path, str(index), obj, *route), target

    found = set()
    for kind, rows in catalogs.items():
        absent = sorted(i for i, path in rows.items() if path not in pvf.by_path)
        print(kind, "登记", len(rows), "无对应文件", absent)
        if kind == "map":
            continue
        counts = Counter()
        for index, path in sorted(rows.items()):
            if index in absent:
                continue
            entries = ENTRY.findall(script(path))
            counts.update(set(tag for tag, _ in entries))
            for tag, name in entries:
                for route, target in sorted(trace(relative(path, name), set())):
                    print(kind, label(kind, index), path, f"[{tag}]", " → ".join(route))
                    print("  MAP", dict(locations[kind, index]))
                    found.add((kind, index, tag, target))
        print("按编号统计", dict(counts))
    print("找不到引用文件", sorted(missing))
    print(label("monster", 1093), catalogs["monster"][1093], "MAP", dict(locations["monster", 1093]))
    expected = {
        ("monster", 56408, "last action", 61423),
        ("monster", 61000, "last action", 61000),
        *(("monster", i, "last action", i) for i in (61347, 61348, 61349)),
        ("passiveobject", 8104, "last action", 56705),
        ("passiveobject", 8090, "last action", 601),
    }
    if found != expected or (len(acts), summons) != (7568, 383):
        raise ValueError(f"ACT 或末动作召唤已变化，需复核 {found ^ expected}")
    for key, counts in {
        ("monster", 1093): {6206: 1},
        ("monster", 56408): {7106: 1},
        ("monster", 61000): {7104: 6},
        ("monster", 61347): {16205: 1},
        ("monster", 61348): {16205: 1},
        ("monster", 61349): {16205: 1},
        ("passiveobject", 8104): {9001: 2, 9005: 4},
        ("passiveobject", 8090): {},
    }.items():
        if locations[key] != counts:
            raise ValueError(f"MAP 摆放已变化，需复核 {key} {locations[key]}")


if __name__ == "__main__":
    audit()
