"""复核登记怪物 +168 与已放置 OBJ 的受击、动作和移除回调到 4FAB70 的直接调用候选。"""
from collections import defaultdict
from functools import cache
import csv
import hashlib
import re

from monster_reaction_evidence import Archive, Constructors, ROOT


def table(machine, entry):
    """从构造器第一次写入的主虚表反查 MSVC 类型名。"""
    for _, op, args in machine.code(entry):
        match = re.fullmatch(r'dword ptr \[e\w\w\], (0x[def][0-9a-f]{5})', args)
        if op != 'mov' or not match:
            continue
        address = int(match[1], 16)
        locator = machine.read(address - 4)
        if not 0xd00000 < locator < 0x1000000 or machine.read(locator + 4):
            continue
        start = machine.read(locator + 12) + 8
        name = bytes(machine.cpu.mem_read(start, 100)).split(b'\0')[0]
        if name.startswith(b'.?AV') and name.endswith(b'@@'):
            return address, name.decode()[4:-2]
    raise ValueError(f'构造器 {entry:X} 未识别主虚表')


def scan():
    """按实际模板执行分派，保留完整的模板组和回调地址。"""
    pvf = ROOT / 'dnf-client/Script.pvf'
    assert hashlib.sha256(pvf.read_bytes()).hexdigest() == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
    indices = set(map(int, re.findall(rb'(?m)^\s*(\d+)\s+`', Archive.open(pvf).read('monster/monster.lst'))))
    machine = Constructors()
    groups = defaultdict(list)
    for index in sorted(indices):
        machine.selected = None
        machine.call(0x7c22c0, 0, index, 18, 0, 0)
        if not machine.selected:
            raise ValueError(f'MOB {index} 无构造入口')
        groups[machine.selected[1]].append(index)

    @cache
    def direct(entry):
        """按分支展开局部基本块。间接跳转、虚调用和超出窗口的路径不作否定结论。"""
        todo, seen, calls = [entry], set(), set()
        while todo:
            start = todo.pop()
            if not entry - 32 <= start < entry + 0x3500:
                continue
            code = bytes(machine.cpu.mem_read(start, 0x3000))
            for pc, _, op, arg in machine.decoder.disasm_lite(code, start):
                if pc in seen:
                    break
                seen.add(pc)
                if arg.startswith('0x') and op == 'call':
                    calls.add(int(arg, 16))
                if op.startswith('j') and arg.startswith('0x'):
                    target = int(arg, 16)
                    if op == 'jmp' and not entry <= target <= pc + 0x500:
                        calls.add(target)
                    else:
                        todo.append(target)
                if op in ('jmp', 'int3', 'ret'):
                    break
        return calls

    def walk(entry, bounds, path=()):
        """仅在相应的代码段内追踪最多五条直接边，目标是 4FAB70。"""
        if entry == 0x4fab70:
            yield (*path, entry)
        elif entry not in path and len(path) < 5:
            for addr in sorted(direct(entry)):
                if addr == 0x4fab70 or bounds[0] <= addr < bounds[1]:
                    yield from walk(addr, bounds, (*path, entry))

    slots = set()
    for ctor, ids in groups.items():
        vtable, name = table(machine, ctor)
        callback = machine.read(vtable + 0x168)
        slots.add(callback)
        for path in walk(callback, (0x7a0000, 0x880000)):
            print(ids, name, f'{ctor:X}', f'{vtable:X}', ' → '.join(f'{a:X}' for a in path))
    print(f'MOB {len(indices)}，构造入口 {len(groups)}，不同 +168 入口 {len(slots)}')

    # 复用地下城 OBJ 工厂审计表，先用实际映像对照三个已知虚函数槽。
    placed = defaultdict(list)
    with (ROOT / 'docs/pvf-script/evidence/dungeon-objects.tsv').open(encoding='utf8') as stream:
        for row in csv.DictReader(stream, delimiter='\t'):
            vt = int(row['主虚表'], 16)
            for offset in (0x194, 0x274, 0x368):
                if machine.read(vt + offset) != int(row[f'+{offset:X}'], 16):
                    raise ValueError(f"OBJ {row['OBJ']} 虚表与本版证据不符")
            placed[vt, row['RTTI']].append(int(row['OBJ']))
    for (vt, name), ids in placed.items():
        for slot in (0x64, 0x168, 0x194, 0x238, 0x274, 0x368):
            for path in walk(machine.read(vt + slot), (0x5e0000, 0x700000)):
                print(ids, name, f'{vt:X}+{slot:X}', ' → '.join(f'{a:X}' for a in path))
    print(f'放置 OBJ {sum(map(len, placed.values()))}，主虚表 {len(placed)}')


if __name__ == '__main__':
    scan()
