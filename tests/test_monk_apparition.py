"""隔离执行 Citris-60 中幻影的写回与天谴飓风的追踪计算，给 Rust 提供同版对照。"""
import hashlib
import json
import re
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_pvf import Archive
from item_script_research import decode, registry

OUT = ROOT / 'docs/pvf-script/evidence/monk-apparition.json'


def numbers(text, label):
    """按未嵌套的 SKL 标签读取整数序列。"""
    return [int(s) for s in re.search(r'\[' + label + r'\]([\s\d-]+)', text)[1].split()]


def rows(text):
    """按 level info 第一项还原各级列。"""
    width, *values = numbers(text, 'level info')
    assert len(values) % width == 0
    return [values[i:i+width] for i in range(0, len(values), width)]


def original():
    """保留原乘除、计时和绘制运算，只提供 SKL 值以及坐标与距离虚函数。"""
    raw, _, _, at = load_pe(ROOT / 'raw-exe/DNF.exe')
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    skills = {row['id']: decode(pvf.read(row['path']))[1]
              for row in registry(pvf, 'skill/priestskill.lst') if row['id'] in (16, 35, 36, 37)}
    m = OriginalGameWindows()
    c, actor, bp = m.cpu, m.manager, m.stack + 0x400
    target, vt = actor + 0x1800, actor + 0x3000
    m.write(actor, vt)
    m.write(target, vt)
    # 让 +98/+9C 返回 [this+4] 和 [this+8]。+D0/+D4 从输入参数的两轴坐标计算距离。
    for axis in range(2):
        entry = m.stop + 0x100 + 0x40 * axis
        m.write(vt + 0x98 + axis * 4, entry)
        m.write(vt + 0xD0 + axis * 4, entry + 0x10)
        c.mem_write(entry, bytes((0x8B, 0x41, 4 + axis * 4, 0xC3)))
        c.mem_write(entry+0x10, b'\x8b\x44\x24\x04\x8b\x40' + bytes([4+axis*4])
                    + b'\x2b\x41' + bytes([4+axis*4]) + b'\x99\x31\xd0\x29\xd0\xc2\x04\x00')

    def run(start, end, eax=0):
        """给原片段设置调用现场，必须准确抵达结束位置。"""
        for k, v in [(UC_X86_REG_EAX, eax), (UC_X86_REG_ESI, actor),
                     (UC_X86_REG_EBP, bp), (UC_X86_REG_ESP, m.stack)]:
            c.reg_write(k, v)
        c.emu_start(start, end, count=240)
        assert c.reg_read(UC_X86_REG_EIP) == end

    def read(addr):
        """读取栈槽的有符号 32 位数。"""
        return struct.unpack('<i', c.mem_read(addr, 4))[0]

    results = {}
    for label, part in zip(('dungeon', 'pvp'), (0, 1)):
        boxer = skills[35].split('[pvp]')[part]
        hurricane = skills[37].split('[pvp]')[part]
        extra_n, extra_pct = rows(skills[36])[0]
        hits = []
        for duration, damage, percent in rows(boxer):
            m.write(bp + 0x14, percent)
            run(0x7765A4, 0x7765B3, damage)
            run(0x776620, 0x77664B, extra_pct)
            hits.append([duration, read(bp + 0x10), percent-100, read(bp + 0xC)])
        results[label] = dict(boxer=numbers(boxer, 'static data'), strikes=hits, extra_n=extra_n,
                              hurricane=numbers(hurricane, 'static data'), wind=rows(hurricane))
    alpha = []
    for start, end in ((0x5E0A3F, 0x5E0A64), (0x5E09FC, 0x5E0A1E)):
        row = []
        for index in (0, 1):
            m.write(actor + 0x1C, index)
            run(start, end)
            row.append(c.mem_read(c.reg_read(UC_X86_REG_ESP) + 3, 1)[0])
        alpha.append(row)
    movement = []
    sx, sy = results['dungeon']['hurricane'][1:3]
    for dx, dy, mx, my in [(0, 0, sx, sy), (21, -67, sx, sy), (-67, 21, sx, sy),
                           (12, 0, sx, sy), (0, -8, sx, sy), (100, 38, 0, sy),
                           (-34, 32, sx, 0), (126, -111, 157, 93)]:
        m.write(actor + 4, 400, 230)
        m.write(target + 4, 400+dx, 230+dy)
        m.write(actor + 0x8E0, target)
        m.write(actor + 0x8B4, mx, my)
        run(0x6A8E96, 0x6A8FC5)
        movement.append([dx, dy, mx, my, m.read(bp-8), m.read(bp-12)])
    rotations = []
    for phase in (0, 1, 2):
        samples = []
        for roll in range(40):
            m.write(bp + 8, phase)
            run(0x75F25C, 0x75F27F)
            run(0x75F284, 0x75F2AA, roll)
            samples.append(m.read(bp + 8))
        rotations.append(samples)

    # 只数 +264、+26C 对浮点操作的调用。原分类函数 6A83B0、470BD0 保留完整，S4 关闭。
    seen = []

    def record(cpu, address, size, user):
        """记录乘法、还原入口及操作数地址，不模拟通用数值包装器。"""
        seen.append((address, m.read(cpu.reg_read(UC_X86_REG_ESP) + 4) - actor))

    for entry in (0x4AE1F0, 0x5151A0):
        c.mem_write(entry, b'\xc2\x04\x00')
        c.hook_add(UC_HOOK_CODE, record, begin=entry, end=entry)
    m.write(actor + 0x8BC, 0)
    categories = []
    for group in ([], [7], [8], [9], [6, 7, 8, 9, 10], [6, 10]):
        if group:
            m.write(target + 0x400, *group)
        m.write(target + 0x1F8, target + 0x400, target + 0x400 + 4 * len(group))
        seen.clear()
        m.call(0x6A9340, actor, target, 0, 0)
        m.call(0x6A93B0, actor, target, 0, 0)
        assert seen in ([], [(0x4AE1F0, 0x8B0), (0x5151A0, 0x8B0)])
        categories.append([group, len(seen) // 2])

    addresses = ((0x5E09B0, 0x5E19D0), (0x6AE800, 0x6AF205), (0x75EEAD, 0x75F3AC),
                 (0x6A83B0, 0x6A841C), (0x470BD0, 0x470BFE), (0x946C70, 0x946CF0),
                 (0x7762D1, 0x776847), (0x763379, 0x763510), (0x6A8DE0, 0x6A9920))
    return dict(exe=hashlib.sha256(raw).hexdigest(), pvf=hashlib.sha256(path.read_bytes()).hexdigest(),
                code={f'{a:x}-{b:x}': hashlib.sha256(raw[at(a):at(b)]).hexdigest() for a, b in addresses},
                alpha=alpha, movement=movement, categories=categories, rotations=rotations, **results)


class Apparition(unittest.TestCase):
    """对照机器指令计算结果和当前脚本。"""

    def test_original(self):
        """检查两种场景的攻击值、画质透明度和追踪速度。"""
        self.assertEqual(original(), json.loads(OUT.read_text()))


if __name__ == '__main__':
    if '--write' in sys.argv:
        OUT.write_text(json.dumps(original(), separators=(',', ':')) + '\n')
    else:
        unittest.main()
