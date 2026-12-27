"""隔离执行第二脊椎雷沃斯的投射物选择、运动转交、15h 和固定攻击力倍率。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills


WISP, FLUORESCENT, THUNDER, PARTICLE = 0xe3405c, 0xd64494, 0xd50e0c, 0xd22d94
POS = (520, 170, 40)


class Wisp(OriginalGameWindows):
    """保留原类虚表、RTTI、平面距离、粒子活性和复制、压缩以及发送参数。"""

    def __init__(self):
        """提供房间表、控制者和网络写接口。只在 8272D0 的基类边界结束本次更新。"""
        super().__init__()
        self.wisp, self.world, self.rows = self.manager, 0x2020000, 0x2021000
        self.control = 0x2022000
        self.write(self.wisp, WISP, *POS)
        self.write(self.wisp + 0xb8, 0x211, 10001)
        self.write(self.wisp + 0xd4, self.world)
        self.write(self.wisp + 0x158, 1)
        self.write(self.wisp + 0xc8, self.world + 0x100)
        self.write(self.wisp + 0x47c, 100)
        self.write(self.control, 1)
        self.cpu.mem_write(0x4a8e70, struct.pack('<BIB', 0xa1, self.control, 0xc3))
        # +94 只提供测试对象的整数位置。+8、+98、+9C、+A0、+CC 都执行原函数。
        self.cpu.mem_write(0x4a5d60, bytes.fromhex('8b442404 8b448104 c20400'))
        self.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        self.cpu.mem_write(0xb8e410, bytes.fromhex('c21000'))
        self.cpu.mem_write(0x8272d0, b'\xc3')
        self.messages, self.requests, self.calls = [], [], []
        net, table = 0x2024000, 0x2025000
        self.write(0x108c6e8, net)
        self.write(0x114f928, net)
        self.write(0x10dc134, net)
        self.write(net, table)
        self.write(0x1091f90, 0)
        for slot, argc in [(8, 2), (0x20, 1), (0x24, 1), (0x2c, 1), (0x34, 2), (0x38, 2),
                           (0x44, 4), (0x8c, 0), (0x708, 0)]:
            pc = table + 0x1000 + 8*slot
            self.write(table + slot, pc)
            result = {0x708: 0xf001, 0x8c: self.world}.get(slot, 0)
            self.cpu.mem_write(pc, struct.pack('<BIBH', 0xb8, result, 0xc2, argc*4))
            self.cpu.hook_add(UC_HOOK_CODE, self.net_write, slot, begin=pc, end=pc)
        self.cpu.mem_write(0x51e7f0, bytes.fromhex('b871000000 c3'))
        for pc in (0x828090, 0x824b00, 0x93cd10, 0x4fa8f0, 0x4fa610, 0x93cfe0, 0x8272d0):
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=pc, end=pc)

    def record(self, cpu, pc, size, data):
        """直接读取 +2CC 的十三个参数。地址所指的临时块须在 4FA8F0 覆盖之前取样。"""
        self.calls.append(pc)
        if pc == 0x4fa8f0:
            sp = cpu.reg_read(UC_X86_REG_ESP)
            args = struct.unpack('<13I', cpu.mem_read(sp + 4, 52))
            self.requests.append((args, bytes(cpu.mem_read(args[2], 103)), self.read(args[-1])))

    def net_write(self, cpu, pc, size, slot):
        """保留 4FA610 选定的实际接口宽度、字节块和发包模式，避免访问网络。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        a, b = self.read(sp + 4), self.read(sp + 8)
        if slot == 8:
            self.begin, self.body = (a, b), bytearray()
        elif slot in (0x20, 0x24, 0x2c):
            self.body.extend(struct.pack('<I', a)[:{0x20: 1, 0x24: 2, 0x2c: 4}[slot]])
        elif slot == 0x34:
            self.body.extend(cpu.mem_read(a, b))
        elif slot == 0x38:
            self.body.extend(struct.pack('<I', b))
            if b:
                self.body.extend(cpu.mem_read(a, b))
        elif slot == 0x44:
            tail = struct.unpack('<4I', cpu.mem_read(sp + 4, 16))
            self.messages.append((self.begin, bytes(self.body), tail))

    def candidate(self, n, index, dx, dy=0, *, table=FLUORESCENT, flags=0x21, level=7,
                  particle=True, active=True, template=None):
        """安装对象头、+874 选取编号、+1D8 模板编号、+53C 生成等级和一份独立的运动块。"""
        obj = 0x2030000 + n*0x2000
        world, motion = obj + 0x1000, obj + 0x1200
        self.write(obj, table, POS[0]+dx, POS[1]+dy, 500)
        self.write(obj + 0xb4, flags)
        self.write(obj + 0x874, index)
        self.write(obj + 0x1d8, index if template is None else template)
        self.write(obj + 0x53c, level)
        self.write(obj + 0xc8, world)
        self.write(world + 0x78, motion if particle else 0)
        self.write(motion, PARTICLE)
        self.cpu.mem_write(motion + 4, struct.pack('<3i3H12iiH4iBiH2i',
            470, 222, 60, 2, 3, 0, 50, 100, 50, 100, 0, 0, 1500, 3000, 1500, 3000, 0, 0,
            5000, 0, 0, 120, 0, 0, 0, 2211, 0, 100, 100))
        self.write(motion + 0x9c, 533, POS[0]+dx)
        self.write(motion + 0xb0, int(active))
        return obj

    def run(self, *rows):
        """逐帧沿 +194 进入，不重置 +30E4。"""
        self.write(self.world + 0x10, self.rows, self.rows + 4*len(rows))
        self.write(self.rows, *rows)
        self.calls.clear()
        self.call(self.read(WISP + 0x194), self.wisp)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        assert self.calls[0] == 0x828090 and self.calls[-1] == 0x8272d0
        return self.read(self.wisp + 0x30e4) & 255

    def receive(self, target, body):
        """从已创建物件后的 944EB2 继续，交由原接收分支解析 15h 的压缩运动、附加数据和倍率。"""
        net, motion = self.read(0x108c6e8), 0x2051000
        table, parts = self.read(net), []
        cursor = struct.calcsize('<B6Hi2H')

        def take(cpu, pc, size, slot):
            """每次按原虚调用给出的数据类型、长度从发射端生成的同一份包体读取。"""
            nonlocal cursor
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if slot == 0x68:
                width, = struct.unpack_from('<I', body, cursor)
                cursor += 4
            else:
                width = {0x50: 1, 0x54: 2, 0x5c: 4, 0x64: self.read(sp + 8)}[slot]
            assert cursor + width <= len(body)
            if width:
                cpu.mem_write(self.read(sp + 4), body[cursor:cursor + width])
            cursor += width
            cpu.reg_write(UC_X86_REG_EAX, width)

        def argument(cpu, pc, size, _):
            """记录物理安装、计时器起点、职业回调及 4AA510 的实参。"""
            arg = self.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            parts.append((pc, cpu.reg_read(UC_X86_REG_ECX), self.read(arg) if pc == 0x4aa510 else arg))

        for slot in (0x50, 0x54, 0x5c, 0x64, 0x68):
            pc = 0x2052000 + 8*slot
            self.write(table + slot, pc)
            self.cpu.mem_write(pc, struct.pack('<BH', 0xc2, 8 if slot == 0x64 else 4))
            self.cpu.hook_add(UC_HOOK_CODE, take, slot, begin=pc, end=pc)
        self.write(motion, PARTICLE)
        self.cpu.mem_write(0x401e80, struct.pack('<BIB', 0xb8, motion, 0xc3))
        self.cpu.mem_write(0x4a22d0, bytes.fromhex('8bc1 c3'))
        for pc in (0x521f20, 0x93c890, 0x4aa510, 0x5f4aa0):
            self.cpu.hook_add(UC_HOOK_CODE, argument, begin=pc, end=pc)
        for pc in (0x521f20, 0x93c890, 0x4aa510, 0x522c60, 0x521b70):
            self.cpu.mem_write(pc, bytes.fromhex('c20400'))
        self.write(self.stack - 0x40, target)
        for reg, value in [(UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 0x200),
                           (UC_X86_REG_EDI, target), (UC_X86_REG_ESI, net), (UC_X86_REG_EBX, 0)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0x944eb2, 0x945062, count=30000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x945062
        assert cursor == len(body)
        return motion, parts


class SpineWisp(unittest.TestCase):
    """核对 8289D0、824B00、828090 的筛选，4FA8F0、4FA610 和 4AA510 的真实读写。"""

    def test_candidates(self):
        """逐项送进 824B00。未接入角色技能的编号只验证原程序的白名单。"""
        m = Wisp()
        self.assertEqual(m.read(WISP + 0x194), 0x8289d0)
        self.assertEqual(m.read(WISP + 0x2cc), 0x4fa8f0)
        self.assertEqual(m.read(FLUORESCENT + 0x35c), 0x43ed10)
        self.assertEqual(m.read(PARTICLE + 0x14), 0x93cd10)
        self.assertEqual(m.read(PARTICLE + 0x34), 0x4a23f0)
        for index in (21002, 22220, 23010, 24005):
            for value in (index - 1, index, index + 1):
                target = m.candidate(0, value, 20)
                self.assertEqual(m.call(0x824b00, 0, target) & 255, int(value == index))
        for table, accepted in [(THUNDER, 1), (FLUORESCENT, 0)]:
            target = m.candidate(1, 30070, 30, table=table)
            self.assertEqual(m.call(0x824b00, 0, target) & 255, accepted)
        self.assertEqual(bytes(m.cpu.mem_read(0xfe29f8, 19)), b'.?AVCNThunderBolt@@')

    def test_closest_and_authority(self):
        """控制端才置位。距离 500、错误对象位或错误 RTTI 均不合格，等距时保留先登记对象。"""
        m = Wisp()
        invalid = [m.candidate(0, 23010, 500), m.candidate(1, 23010, 1, flags=0x11),
                   m.candidate(2, 23010, 2, table=WISP), m.candidate(3, 23008, 3),
                   m.candidate(4, 23010, 0, dy=145)]
        self.assertEqual(m.run(*invalid), 0)
        first = m.candidate(5, 30073, 499, table=THUNDER, level=3)
        near = m.candidate(6, 23010, -54, level=15)
        tie = m.candidate(7, 30074, 54, table=THUNDER, level=10)
        m.write(m.control, 0)
        self.assertEqual(m.run(first), 0)
        self.assertFalse(m.requests)
        m.write(m.control, 1)
        self.assertEqual(m.run(*invalid, first, near, tie), 1)
        self.assertEqual(m.requests[0][0][:2], (23010, 15))
        self.assertEqual(m.run(tie), 1)
        self.assertNotIn(0x824b00, m.calls)
        self.assertEqual(len(m.messages), 1)
        m = Wisp()
        self.assertEqual(m.run(m.candidate(0, 30074, 499, table=THUNDER, level=10)), 1)
        self.assertEqual(m.requests[0][0][:2], (30074, 10))

    def test_missing_particle(self):
        """优先确定最近对象，再检查粒子。缺失或失活都置一次门，不改用第二近的对象。"""
        for particle, active in [(False, False), (True, False)]:
            m = Wisp()
            near = m.candidate(0, 30073, 10, table=THUNDER, particle=particle, active=active)
            far = m.candidate(1, 23010, 100)
            self.assertEqual(m.run(far, near), 1)
            self.assertEqual(m.run(far), 1)
            self.assertFalse(m.requests or m.messages)

    def test_launch_gate(self):
        """选中活动物件后，+2CC 内的发射者检查仍可拦下发包，返回时雷沃斯已经用过本次机会。"""
        for flag, value in ((0x1bc, 1), (0x158, 0), (None, 0)):
            m = Wisp()
            self.assertEqual((m.read(WISP + 0x174), m.read(WISP + 0x68)), (0x408830, 0x408400))
            if flag is not None:
                m.write(m.wisp + flag, value)
            else:
                def change_control(cpu, pc, size, data):
                    """只在 828090 已通过第一次 4A8E70 后撤销控制权。"""
                    m.write(m.control, 0)
                m.cpu.hook_add(UC_HOOK_CODE, change_control, begin=0x4fa8f0, end=0x4fa8f0)
            target = m.candidate(0, 23010, 100)
            self.assertEqual(m.run(target), 1)
            self.assertEqual(len(m.requests), 1)
            self.assertNotIn(0x4fa610, m.calls)
            self.assertFalse(m.messages)

    def test_motion_and_packet(self):
        """检查 +47C 两个队伍边界、原方向 4、零偏移、粒子完整寿命和原 15h 非空倍率尾部。"""
        for team in (-1, 0, 11, 12, 100):
            for right in (0, 1):
                m = Wisp()
                m.write(m.wisp + 0x47c, team)
                m.write(m.world + 0x100 + 0x3c, right)
                # 特意区分 +874 和 +1D8，确认筛选与实际发射读取不同字段。
                target = m.candidate(0, 23010, 60, template=30074, level=17)
                self.assertEqual(m.run(target), 1)
                self.assertEqual(m.calls[-5:], [0x93cd10, 0x4fa8f0, 0x4fa610, 0x93cfe0, 0x8272d0])
                args, motion, factor = m.requests[0]
                self.assertEqual(args[:2], (30074, 17))
                self.assertEqual(args[3:12], (0, 0, 0, 0, 4, 0, 0, 0, 0))
                # 93CD10 先把原初始 X 绕现 X 镜像并翻转方向，4FA8F0 再用雷沃斯的坐标和朝向覆盖。
                self.assertEqual(struct.unpack_from('<3i', motion), (2*(POS[0]+60)-470, 222, 60))
                self.assertEqual(motion[0x58], 1)
                self.assertEqual(factor, 0x3f000000 if 0 <= team <= 11 else 0x3cf5c28f)
                begin, body, tail = m.messages[0]
                self.assertEqual((begin, tail), ((0x15, 2), (1, 0xffffffff, 0, 3)))
                self.assertEqual(struct.unpack_from('<B6Hi2HB', body),
                                 (0, 0x211, 10001, 0xffff, 0, 1, 30074, 17, 0xf001, 113, 1))
                mask, x, y, z = struct.unpack_from('<I3i', body, 22)
                self.assertEqual((x, y, z), POS)
                self.assertEqual((mask >> 26, mask >> 4 & 1), (2 + 3*4, 1-right))
                self.assertEqual(body[38:], struct.pack('<9ihibbiiHBI',
                    50, 100, 50, 100, 1500, 3000, 1500, 3000, 5000, 120, 2211, 100, 100,
                    0, 0, 0, 1, factor))

    def test_receive(self):
        """实发 23010 后在另一份对象上收取同一包，确认左右向、时间零和额外字段的实际分派。"""
        for team, right, factor in [(100, 0, 0x3cf5c28f), (0, 1, 0x3f000000)]:
            m = Wisp()
            m.write(m.wisp + 0x47c, team)
            m.write(m.world + 0x100 + 0x3c, right)
            self.assertEqual(m.run(m.candidate(0, 23010, 60, level=17)), 1)
            body = m.messages[0][1]
            self.assertEqual(struct.unpack_from('<Hi', body, 11), (23010, 17))
            target = m.candidate(1, 23010, 60, particle=False, level=17)
            physics = m.read(target + 0xc8)
            m.write(physics + 0x3c, 1 - right)
            m.write(target + 0x878, 42)
            self.assertEqual(m.read(FLUORESCENT + 0x374), 0x5f4aa0)
            motion, calls = m.receive(target, body)
            self.assertEqual(calls, [(0x521f20, physics, motion), (0x93c890, motion, 0),
                                     (0x4aa510, target, factor)])
            self.assertEqual((m.read(physics + 0x3c), m.read(target + 0x878)), (right, 42))
            expected = bytearray(m.requests[0][1])
            struct.pack_into('<3i', expected, 0, *POS)
            expected[0x58] = 1 - right
            self.assertEqual(m.cpu.mem_read(motion + 4, 103), expected)

    def test_damage_ratio(self):
        """4AA510 实际执行浮点乘法，核对主 ATK、两个附加 ATK 的固伤和未变的百分比。"""
        m = OriginalSkills()
        # OriginalSkills 替换了受保护 float 读取，此处还原为同版 EXE 原函数。
        m.cpu.mem_write(0x438b60, bytes(OriginalGameWindows().cpu.mem_read(0x438b60, 96)))
        for factor in (0.5, 0.03):
            m.reset()
            base, rows, ratio = m.actor, m.actor + 0x2000, m.actor + 0x3000
            m.write_i(base + 0x42c, rows)
            m.write_i(base + 0x430, rows + 2*0x1c8)
            m.cpu.mem_write(ratio, struct.pack('<f', factor))
            attacks = [(base + 0x5d8, 1234.5), (rows, 0.), (rows + 0x1c8, 187.)]
            for addr, damage in attacks:
                m.protect(addr, struct.unpack('<I', struct.pack('<f', damage))[0])
                m.protect(addr + 16, 135)
            m.call(0x4aa510, [ratio], receiver=base)
            for addr, damage in attacks:
                scale = struct.unpack('<f', struct.pack('<f', factor))[0]
                value = m.call(0x402180, [], receiver=addr) & 0xffffffff
                self.assertEqual(struct.pack('<I', value), struct.pack('<f', damage*scale))
                self.assertEqual(m.call(0x402180, [], receiver=addr + 16), 135)

    def test_sources(self):
        """两份原档的 23010、ATK、PTL 和技能表对应同一组资源。"""
        from audio_resources import load_sources
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        for path in ('character/mage/particle/launchfluorescent.ptl',
                     'passiveobject/character/mage/launchfluorescent.obj',
                     'passiveobject/character/mage/attackinfo/launchfluorescent.atk',
                     'skill/mage/launchfluorescent.skl'):
            self.assertEqual(pvf.read(path), original.read(path), path)


if __name__ == '__main__':
    unittest.main()
