"""在原映像中写出并读取 16，与 Rust 的真实 MOB、选人、命中和回收测试共享样本。"""
import json
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from test_monster_control import DATA, OriginalMaster
from reference_nudp_exe import OriginalNudp


def summon_packet():
    """从 4FAC94 执行到写完最后一个短整数。替换角色标识、席位查询和 CRT 分配。"""
    u = OriginalMaster()
    c = u.cpu
    mod, buf, args, table = 0x2200000, 0x2056000, 0x2057000, u.module + 0x100
    c.mem_map(mod, 0x110000)
    u.write(0x108c6e8, mod)
    u.write(mod, table)
    for offset in (0x20, 0x24, 0x2c, 0x34, 0x50, 0x54, 0x5c, 0x64):
        u.write(table + offset, u.read(0xd1cb34 + offset))
    u.write(mod + 0x100058, buf)
    u.write(u.obj + 12, 0x111, 0, 11)
    u.write(0x10dc134, u.obj)
    u.write(u.table + 0x708, args + 0x100)
    c.mem_write(args + 0x100, bytes.fromhex('b800f00000c3'))
    c.mem_write(args, struct.pack('<BBBi', 1, 2, 0, 2000))
    movement = struct.pack('<hhhBB', 100, 50, 120, 1, 4)
    c.mem_write(args + 16, movement)
    u.write(u.stack + 8, 1, 0, 1, 500, 180, 0, 1, 1, args + 16, 8, 10000, 0, 1, args, 0, 0)
    c.reg_write(UC_X86_REG_EBP, u.stack)
    c.reg_write(UC_X86_REG_ESP, u.stack - 0x400)
    c.reg_write(UC_X86_REG_EBX, u.obj)
    c.emu_start(0x4fac94, 0x4faf13, count=5000)
    assert c.reg_read(UC_X86_REG_EIP) == 0x4faf13
    body = bytes(c.mem_read(buf, u.read(mod + 0x100058) - buf))
    # 接收端跳过场景存在性检查，继续执行原来的可变长读取和有符号三轴转换。
    c.mem_write(0xc487f8, bytes.fromhex('e9d7ffffff'))
    u.write(mod + 0x10a05c, buf)
    c.reg_write(UC_X86_REG_ESI, mod)
    c.emu_start(0x945597, 0x9455f5, count=5000)
    assert c.reg_read(UC_X86_REG_EIP) == 0x9455f5
    c.emu_start(0x94564c, 0x945779, count=5000)
    assert c.reg_read(UC_X86_REG_EIP) == 0x945779
    assert u.read(mod + 0x10a05c) == buf + len(body)
    assert [u.read(u.stack - i) for i in (0x40, 0x3c, 0x10, 0x6c, 0x70, 0x2c, 0x1c, 0x58)] == [
        0x111, 11, 1, 0xf000, 10000, 500, 180, 0]
    assert c.mem_read(u.read(u.stack - 0x24), 8) == movement
    params = u.read(u.stack - 0x34)
    assert c.mem_read(params, 7) == c.mem_read(args, 7)
    u.write(u.obj + 0x2924, u.obj)
    u.call(0x500ae0, u.obj, params, -2)
    assert u.read(u.obj + 0x2928) == 0xfffffffe
    u.call(0x7aea30, u.obj)
    from unicorn.x86_const import UC_X86_REG_EAX
    assert c.reg_read(UC_X86_REG_EAX) == 2000
    return list(OriginalNudp().message(2, 0x16, body))


def original_rates(values, rates, skill, inherited, level):
    """原 502F70 和 4C42F0 读取两组倍率。只替换属性指针与保护浮点读取，不替换整数乘法及转换。"""
    u = OriginalMaster()
    c = u.cpu
    attr, mob, params, manager, a, b = (0x2060000 + n * 0x1000 for n in range(6))
    u.write(0x1298bc8, manager, 0)
    u.write(manager + 0x44, a, b)
    u.write(u.obj + 0x2928, inherited, params)
    c.mem_write(params + 2, bytes([level]))
    u.write(u.table + 0x368, params + 8)
    c.mem_write(params + 8, bytes.fromhex('b8') + struct.pack('<I', attr) + bytes.fromhex('c20400'))
    c.mem_write(0x438b60, bytes.fromhex('d901c3'))
    c.mem_write(0x108c9a8, struct.pack('<f', 100))
    for base, row in [(0x10a2b08, rates), (mob + 0x3f4, skill)]:
        for i, v in enumerate(row):
            c.mem_write(base + i * 8, struct.pack('<f', v))
    for i, offset in enumerate([0x28, 0x38, 0x48, 0x58, 8, 0x18, 0x2a8, 0x2b8, 0x2c8, 0x2d8]):
        u.write(attr + offset + 4, i)
        for table in [a, b]:
            p = table + i * 4
            u.write(p, p ^ values[i])
    u.call(0x502f70, u.obj, mob)
    return [u.read(a + i * 4) ^ (a + i * 4) for i in range(10)]


def sandor():
    """MOB 901 选择召唤表。依次执行原继承、技能倍率和能力类别。"""
    from test_monster_health import OriginalHealth, abilities
    from test_dungeon import Archive, PVF
    archive = Archive.open(PVF)
    raw = archive.read('monster/soldier/sandorexpeller.mob')
    skill = list(map(float, raw.split(b'[summon skill status up rate]')[1].split()[:10]))
    rates = list(map(float, archive.read('etc/etcparameter.etc').split(b'[summoned monster status up rate]')[1].split()[:4]))
    assert int(raw.split(b'[ability table]')[1].split()[0]) == 1
    row = list(map(int, archive.read('monster/summonmonsterbaseparameter.tbl').split()))[18*11:19*11]
    assert row[0] == 19
    values = original_rates(row[1:], rates, skill, 100, 6)
    s = OriginalHealth()
    s.base([row], 1, 19, [19, 29])
    offsets = [0x28, 0x38, 0x48, 0x58, 8, 0x18, 0x2a8, 0x2b8, 0x2c8, 0x2d8]
    for offset, value in zip(offsets, values, strict=True):
        s.field(s.attr + offset, value)
    s.modify(abilities(raw.decode('cp949', 'replace')), False)
    return [s.call(0x402180, s.attr + offset) for offset in offsets]


class Summon(unittest.TestCase):
    """发包、接收与 Rust 共用一个真实指令产生的对等包。"""

    def test_sandor(self):
        """原始属性链的计算结果必须和 Rust 使用的十个样本相同。"""
        self.assertEqual(sandor(), json.loads(DATA.with_name('summon-attributes.json').read_text('utf8')))

    def test_summon(self):
        """七字节头、原变换和可选参数按字节比较。"""
        self.assertEqual(summon_packet(), json.loads(DATA.with_name('summon.json').read_text('utf8')))
