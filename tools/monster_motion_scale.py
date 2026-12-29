"""按 Citris-60 工厂、构造链和最终虚表，生成 470DA0 的怪物动作倍率来源。"""
import re
import struct
from collections import defaultdict

from audit_monster_behavior import GAME, OUT, ROOT, collect, declarations, load_pe, registry, table
from monster_reaction_evidence import Archive, Constructors

OUTPUT = GAME / 'dungeon/battle/motion_scale/factory.rs'
REPORT = OUT / 'monster-motion-scale.tsv'

# 初始化函数、470DA0 调用点、参数来源和取参指令。槽号和倍率均从指令读取。
SOURCES = {
    0x7EB920: (0x7EB984, 'Health', 0x7EB931),
    0x7EE510: (0x7EE571, 'Percent', 0x7EE544),
    0x8035D0: (0x80365E, 'Fixed', 0x803648),
    0x808080: (0x8080AC, 'Fixed', 0x80809F),
    0x82AA70: (0x82ACB8, 'Percent', 0x82AC82),
    0x82E490: (0x82E4A2, 'Fixed', 0x82E495),
    0x83DA60: (0x83DD61, 'DefaultPercent', 0x83DD26),
    0x83E6E0: (0x83E9C7, 'Fixed', 0x83E9B2),
    0x83EFF0: (0x83F293, 'Fixed', 0x83F266),
    0x8422D0: (0x842684, 'Fixed', 0x842675),
    0x844A70: (0x844D2D, 'Percent', 0x844D04),
    0x84CE40: (0x84D048, 'Fixed', 0x84D039),
    0x84D0B0: (0x84D21A, 'Fixed', 0x84D20B),
    0x869270: (0x86961C, 'Fixed', 0x86960D),
    0x7D4010: (0x7D4097, 'Summon', 0x7D4035),
    0x7F3680: (0x7F3708, 'Summon', 0x7F36A6),
    0x80DA00: (0x80DA88, 'Summon', 0x80DA26),
    0x83B470: (0x83B4F8, 'Summon', 0x83B496),
    0x848FA0: (0x849028, 'Summon', 0x848FC6),
}
# 45E4E4 为装备转发，83DDA0 是 83DD61 的零值分支，其余为实例状态变化。
OTHER = {0x45E4E4, 0x83DDA0, 0x80D11D, 0x80F6AE, 0x822BE6, 0x822D26, 0x838982, 0x8466F6}
EQU = """
50E831 7F372B 80810C 80D135 80DAAB 80F6D5 822C0D 822D4D 83B51B 83DD7B 83DDAC 83DDB8
83E9D4 83E9E0 83F2A0 83F2AC 842691 84269E 8426AB 8426B8 8426C4 8426D0 844D36 844D3E
84671D 84904B 84D055 84D062 84D06F 84D07C 84D088 84D094 84D227 84D234 84D240 84D24C 869647
"""


def check_calls():
    """重新扫描代码段，发现未归类的直接调用或尾跳时停止。"""
    raw, base, sections, _ = load_pe(ROOT / 'raw-exe/DNF.exe')
    _, _, va, size, start = sections[0]
    expected = {0x470DA0: OTHER | {s[0] for s in SOURCES.values()},
                0x45E4C0: {int(a, 16) for a in EQU.split()}}
    actual = defaultdict(set)
    for match in re.finditer(rb'[\xe8\xe9]', raw[start:start + size - 4]):
        addr = base + va + match.start()
        target = addr + 5 + struct.unpack_from('<i', raw, start + match.start() + 1)[0]
        if target in expected:
            actual[target].add(addr)
    assert actual == expected, actual


def entries(machine, row):
    """沿实际基类构造和相应虚方法找初始化函数，避免把相邻虚表的数据当作方法。"""
    seen = set()
    pending = [int(row['constructor'], 16)]
    while pending:
        entry = pending.pop()
        if entry in seen:
            continue
        seen.add(entry)
        for _, op, arg in machine.code(entry):
            if op == 'call' and arg.startswith('0x'):
                dest = int(arg, 16)
                if dest in SOURCES:
                    yield dest
                elif 0x7B0000 <= dest < 0x7C22C0:
                    pending.append(dest)
    vt = int(row['vtable'], 16)
    for slot, targets in (
        (0x6ec, (0x7D4010, 0x808080, 0x82E490, 0x84CE40, 0x84D0B0)),
        (0x6f0, (0x82AA70, 0x83B470, 0x848FA0)),
    ):
        addr = machine.read(vt + slot)
        if addr in targets:
            yield addr
    for slot, method, init in [(0x164, 0x80D920, 0x80DA00), (0x194, 0x7F3DC0, 0x7F3680)]:
        if machine.read(vt + slot) == method:
            yield init


def rule(machine, entry, ints):
    """取原版 push 的单精度位串或整数列号，并列出这份 MOB 的实际取值。"""
    site, kind, arg = SOURCES[entry]
    op = machine.cpu.mem_read(arg, 1)[0]
    if kind == 'Fixed':
        assert op == 0x68
        bits = machine.read(arg + 1)
        return f'Fixed(f32::from_bits(0x{bits:08x}))', '常量', f'{struct.unpack("<f", struct.pack("<I",bits))[0]:g}'
    if arg == 0x82AC82:
        assert op == 0x57 and machine.cpu.mem_read(0x82AB26, 2) == b'\x33\xff'
        col = 0
    else:
        assert op == 0x6a
        col = machine.cpu.mem_read(arg+1, 1)[0]
    if kind == 'Health':
        assert machine.cpu.mem_read(0x7EB949, 1) == b'\x6a'
        floor = machine.cpu.mem_read(0x7EB94A, 1)[0]
        return f'{kind}({col}, {floor})', f'D{col}，图像下限 D{floor}', f'{int(ints[col]) * .01:g}'
    if kind == 'DefaultPercent':
        bits = machine.read(0x83DD92)
        value = int(ints[col]) if ints else 0
        rate = value * .01 if value else struct.unpack('<f', struct.pack('<I', bits))[0]
        return f'{kind}({col}, f32::from_bits(0x{bits:08x}))', f'D{col} 或 83DD91', f'{rate:g}'
    if kind == 'Summon':
        assert machine.cpu.mem_read(arg-17, 2) == bytes((0x6a, col+1))
        return f'{kind}({col})', f'召唤 D{col}…D{col+1}', f'{ints[col]}%…{ints[col+1]}%'
    return f'{kind}({col})', f'D{col}', f'{int(ints[col]) * .01:g}'


def generate():
    """重新执行所有登记，按真实入口分组。只生成参数来源，运行时仍读自己的 MOB。"""
    rows = collect()['monsters']
    check_calls()
    machine = Constructors()
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    paths = registry(pvf, 'monster')
    groups = defaultdict(list)
    report = []
    for index, row in rows.items():
        found = set(entries(machine, row))
        if not found:
            continue
        entry, = found
        doc = declarations(pvf.read(paths[index]))
        spec, origin, value = rule(machine, entry, doc.get('[int data]', [[]])[-1])
        groups[entry, spec].append(index)
        report.append((index, paths[index], row['type'][4:-2], row['constructor'], row['vtable'],
                       f'{entry:X}', f'{SOURCES[entry][0]:X}', origin, value))
    assert {e for e, _ in groups} == SOURCES.keys()
    lines = ['//! tools/monster_motion_scale.py 从原工厂和初始化调用生成。', 'use super::Source::{self, *};', '',
             '/// 保留派生构造继承的入口和最终虚表覆盖。', '#[rustfmt::skip]',
             'pub(super) fn source(index: u16) -> Option<Source> {', '    match index {']
    for (entry, spec), ids in groups.items():
        lines.append('        ' + ' | '.join(map(str, ids)) + f' => Some({spec}), // {entry:X}')
    lines.extend(['        _ => None,', '    }', '}', ''])
    grow = [str(i) for i, row in rows.items() if machine.read(int(row['vtable'], 16) + 0x60c) == 0x838A50]
    assert grow
    lines.extend(['/// 838A50 在父类模式检查后尾调 838860。', 'pub(super) fn grows(index: u16) -> bool {',
                  '    matches!(index, ' + ' | '.join(grow) + ')', '}', ''])
    return '\n'.join(lines), table(('MOB', 'PVF', 'RTTI', '构造', '虚表', '初始化', '调用', '来源', '倍率'), report)


if __name__ == '__main__':
    source, evidence = generate()
    OUTPUT.parent.mkdir(exist_ok=True)
    OUTPUT.write_text(source)
    REPORT.write_text(evidence)
