"""隔离执行本地 Citris-60 干涸之泉、泯灭神击的 x86 分支，供 Rust 差分验证。"""
import hashlib
import json
import re
import struct
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_pvf import Archive
from item_script_research import decode, registry

OUT = ROOT / 'docs/pvf-script/evidence/monk-awakening.json'


def values(text, key):
    """读取 SKL 无嵌套的整数列。"""
    return list(map(int, re.search(r'\['+key+r'\]([\s\d-]+)', text)[1].split()))


def table(text):
    """保留 SKL 原列序，对比实际释放取值。"""
    w, *nums = values(text, 'level info')
    assert len(nums) % w == 0
    return [nums[i:i+w] for i in range(0, len(nums), w)]


def availability(m, source_ids, pairs):
    """执行 75C2F0 → 77B770 和 4974D0，替换外部状态值、技能等级及冷却查询。"""
    actor, vt = m.manager, m.manager+0x5000
    c = m.cpu
    for table_addr, pool, records in ((0x10DD840, actor+0x8000, pairs),
                                      (0x10DD868, actor+0x9000, [(x,x) for x in source_ids])):
        # 用原哈希表的单桶布局提供排序后的节点，查找、等值判断与比较均走原 4974D0。
        head = pool+0x20+len(records)*16
        m.write(table_addr+8, head)
        m.write(table_addr+0x14, pool)
        m.write(table_addr+0x20, 0, 1)
        m.write(pool, pool+0x20, head)
        for i, (key, val) in enumerate(sorted(records)):
            ptr = pool+0x20+i*16
            m.write(ptr, ptr+16, ptr-16, key, val)
    m.write(vt+0x670, m.stop+0x200)
    m.write(vt+0x6a0, m.stop+0x210)
    c.mem_write(m.stop+0x200, b'\x8b\x81\x00\x77\x00\x00\xc2\x04\x00')
    c.mem_write(m.stop+0x210, b'\x8b\xc1\xc2\x04\x00')
    c.mem_write(0x561440, b'\x8b\x81\x04\x77\x00\x00\xc3')
    c.mem_write(0x402180, b'\x8b\x01\xc3')
    m.write(actor+0x7700, 1, 0)
    for source in range(52):
        assert m.call(0x77B770, actor, source, source) == 0
        assert bool(m.call(0x77B770, actor, source, -1)) == (source in source_ids)
    m.write(actor+0x1E20, source_ids[0])
    result = []
    for placed in (False, True):
        m.write(actor+0x333C, int(not placed))
        m.write(actor+0x3A04, -1)
        result.append([k for k in range(100) if m.call(0x75C2F0, actor, k) & 255])
        for k in result[-1]:
            m.write(actor+0x3A04, k)
            assert m.call(0x75C2F0, actor, k) & 255 == 0
    for level, cool in ((0, 0), (1, 1)):
        m.write(actor+0x7700, level, cool)
        assert m.call(0x77B770, actor, source_ids[0], -1) == 0
    return result


def weapon_costs(m, pvf, skill, rates):
    """执行 5631F0 → 566160 → 4974D0 与 C5C294，取无额外修正的一级 61 实际 MP。"""
    actor, vt, recipient = m.manager, m.manager + 0x5000, m.manager + 0xA000
    bucket, row = recipient + 0x500, recipient + 0x600
    text = decode(pvf.read("character/priest/priest.chr"))[1]
    weapons = list(map(float, text.partition("[weapon skill info]")[2]
                       .partition("[/weapon skill info]")[0].split()))
    assert "[physical]" in skill and len(weapons) % 4 == 0
    m.write(recipient + 8, 61)
    m.write(recipient + 0x184, row, row + 8)
    m.write(row, values(skill, "consume MP")[0])
    m.write(recipient + 0x208, 1)
    m.write(actor + 0x2A34, bucket + 0x40)
    m.write(actor + 0x2A40, bucket)
    m.write(actor + 0x2A4C, 0, 1)
    m.write(bucket, bucket + 0x20, bucket + 0x40)
    m.write(bucket + 0x20, bucket + 0x40, bucket + 0x40, 61)
    # 加密参数读端接收测试中的已解码值。武器 getter 由本机 CHR 行提供，末端 562450 无附加项。
    m.cpu.mem_write(0x438B60, b'\xd9\x01\xc3')
    m.cpu.mem_write(0x562450, b'\x8b\x44\x24\x08\xc2\x14\x00')
    m.write(vt + 0x6D4, m.stop + 0x220)
    m.cpu.mem_write(m.stop + 0x220, b'\xd9\x81\x08\x77\x00\x00\xc2\x04\x00')
    costs = []
    for value in weapons[::4]:
        m.cpu.mem_write(actor + 0x7708, struct.pack("<f", value))
        vals = []
        for rate in [0x3F800000, *[r[1] for r in rates]]:
            m.write(bucket + 0x2C, rate)
            vals.append(m.call(0x5631F0, recipient, actor, 1))
        assert vals[0] > 0 and vals[-1] == 0 and vals == sorted(vals, reverse=True)
        costs.append(vals)
    return costs


def original():
    """只隔离动画入队与播放声音虚调用，不改输入比较、状态写回或选列指令。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    file = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(file)
    skl = {x['id']: decode(pvf.read(x['path']))[1] for x in registry(pvf, 'skill/priestskill.lst')
           if x['id'] in (61, 87, 90)}
    s87, p87 = skl[87].split('[pvp]')
    s90, p90 = skl[90].split('[pvp]')
    funcs = [(0x5631F0, 0x56333B), (0x566160, 0x5661A2), (0xC5C294, 0xC5C309),
             (0x72B3F0, 0x72B444), (0x757320, 0x75737D), (0x75C250, 0x75C36F), (0x761B00, 0x761C16), (0x77B770, 0x77B7D3),
             (0x76A3DE, 0x76A690), (0x7729F3, 0x773197), (0x76C399, 0x76C436),
             (0x764EEC, 0x76571A), (0x75A7F9, 0x75A951), (0x77A9F8, 0x77AA9E)]
    m = OriginalGameWindows()
    c, actor, bp = m.cpu, m.manager, m.stack + 0x400
    vt, motion, node = actor+0x5000, actor+0x6000, actor+0x7000
    m.write(actor, vt)
    m.write(actor+0xD8, motion)
    for n, (slot, pop) in enumerate(((0x104, 40), (0x118, 16))):
        ret = m.stop + 0x100 + n*0x20
        m.write(vt + slot, ret)
        c.mem_write(ret, bytes([0xC2, pop, 0]))

    def run(start, end, eax=0, ebx=4):
        """给定原调用点寄存器，要求执行到目标指令。"""
        for reg, val in [(UC_X86_REG_EAX, eax), (UC_X86_REG_EBP, bp), (UC_X86_REG_EBX, ebx),
                         (UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, 0), (UC_X86_REG_ESP, m.stack)]:
            c.reg_write(reg, val)
        c.emu_start(start, end, count=120)
        assert c.reg_read(UC_X86_REG_EIP) == end

    timing, success, columns, modes, mp = [], [], [], [], []
    for phase in range(4):
        row = []
        for frame in range(12):
            m.write(actor+0x36C8, phase, 0)
            m.write(motion+0xF8, frame)
            run(0x76A504, 0x76A5C9)
            row.append(struct.unpack('<i', c.mem_read(actor+0x36CC, 4))[0])
        timing.append(row)
        success.append(struct.unpack('<ii', c.mem_read(m.stack-32, 8)))
    for phase in range(1, 5):
        row = []
        for mask in range(16):
            m.write(actor+0x36C8, phase)
            c.mem_write(actor+0x36D0, bytes((mask >> i) & 1 for i in range(4)))
            run(0x7730CC, 0x773164)
            row.append(c.reg_read(UC_X86_REG_EDI))
        columns.append(row)
    for mode in range(-1, 3):
        result = []
        for placed in (False, True):
            m.write(node+0xC, mode)
            m.write(actor+0x333C, int(not placed))
            m.write(bp, 0, m.stop)
            run(0x75C338, m.stop, node)
            result.append(bool(c.reg_read(UC_X86_REG_EAX) & 255))
        modes.append(result)
    for reduction, in table(s87):
        row = [reduction]
        for rate in (1.0, 0.82):
            c.mem_write(bp-8, struct.pack('<f', rate))
            run(0x761BC0, 0x761BDC, reduction)
            row.append(m.read(m.stack-4))
        mp.append(row)
    for percent, result in ((99, True), (100, False), (101, False)):
        m.write(bp-8, 0x3F800000)
        run(0x761BC0, 0x761BDC, percent)
        m.write(bp+12, m.read(m.stack-4))
        run(0x72B425, 0x72B444)
        assert (m.read(bp+12) != 0) == result
    gauge = []
    duration = values(s87, 'cool time')[0]
    for remaining in (duration, 1, 0, -10):
        run(0x75735D, 0x757372, remaining, duration)
        gauge.append(struct.unpack('<8i', c.mem_read(m.stack-32, 32)))
    flashes = []
    for start, end in ((0x765701, 0x765716), (0x765697, 0x7656B4),
                       (0x765460, 0x765480), (0x76502F, 0x765056)):
        run(start, end, ebx=-1)
        flashes.append(struct.unpack('<7i', c.mem_read(m.stack-28, 28)))
    sources = struct.unpack_from('<12i', raw, offset(0xDE3C78))
    targets = struct.unpack_from('<28i', raw, offset(0xDE3C08))
    enabled = availability(m, sources, list(zip(targets[::2], targets[1::2])))
    weapon_mp = weapon_costs(m, pvf, skl[61], mp)
    return dict(exe=hashlib.sha256(raw).hexdigest(), pvf=hashlib.sha256(file.read_bytes()).hexdigest(),
                code={f'{a:x}-{b:x}': hashlib.sha256(raw[offset(a):offset(b)]).hexdigest()
                      for a, b in funcs}, sources=sources, targets=targets, enabled=enabled,
                modes=modes, mp=mp, weapon_mp=weapon_mp, flashes=flashes, gauge=gauge, timing=timing, success=success, columns=columns,
                damage=table(s90), pvp_damage=table(p90), speed=values(s90, 'static data'),
                cool87=values(s87, 'cool time'), pvp_cool87=values(p87, 'cool time'),
                pvp_start87=values(p87, 'start cool time'), pvp_start90=values(p90, 'start cool time'),
                requirements=values(s90, 'pre required skill'), items=values(s90, 'consume item'))


class Awakening(unittest.TestCase):
    """同版脚本和原机写回数据必须与 Rust 使用的基准一致。"""

    def test_dryout_consumers(self):
        """核查 566160 直接调用点，并排查内联用常量 +2A2C 直接寻址该表的指令。"""
        raw, base, sections, _ = load_pe(ROOT / 'raw-exe/DNF.exe')
        direct, table = [], []
        for name, _, rva, size, offset in sections:
            if not name.startswith(b'.text'):
                continue
            text = raw[offset:offset + size]
            for hit in re.finditer(b'\xe8', text):
                site = base + rva + hit.start()
                if site + 5 + struct.unpack_from('<i', text, hit.start() + 1)[0] == 0x566160:
                    direct.append(site)
            for hit in re.finditer(re.escape(struct.pack('<I', 0x2A2C)), text):
                index = hit.start() - 2
                self.assertIn(text[index:index + 2].hex(), ('8d8e', '8d8f', '81c1'))
                table.append(base + rva + index)
        self.assertEqual(direct, [0x56328C, 0x5633E0])
        self.assertEqual(table, [0x4F0F2F, 0x56616F, 0x70B4C9, 0x72B416, 0x72B449,
                                 0x754343, 0x761B66, 0x7A7980, 0xCCA4B1])

    def test_original(self):
        """复跑两技能的所有判定帧、列、武器模式与 MP 等级。"""
        self.assertEqual(json.loads(json.dumps(original())), json.loads(OUT.read_text()))


if __name__ == '__main__':
    if '--write' in sys.argv:
        OUT.write_text(json.dumps(original(), ensure_ascii=False, separators=(',', ':'))+'\n')
    else:
        unittest.main()
