"""用 Citris-60 原指令复核多尼尔投放方式、抽取门槛、召唤参数及剩余次数。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_attack_info_exe import OriginalAttackInfo


class ZepplinUnload(unittest.TestCase):
    """隔离运行两个真实虚表，仅提供外部时钟、随机序列，截取发包及音效调用。"""

    def setUp(self):
        """保留 835D20 的字段安装和 4BACF0 的计时，跳过两个派生类的附层初始化。"""
        self.exe = m = OriginalAttackInfo()
        m.cpu.mem_write(0x438B60, b'\xd9\x05' + struct.pack('<I', m.vector + 0x100) + b'\xc3')
        self.random = []
        self.events = []
        for address, pop in ((0x92B830, 0), (0x4FAB70, 64), (0x4FC5B0, 20), (0x4A5F60, 16)):
            m.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            m.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=address, end=address)
        for address in (0x837690, 0x837510):
            m.cpu.mem_write(address, b'\xc3')
        m.cpu.mem_write(0x50A220, b'\xc2\x0c\x00')

    def capture(self, cpu, address, size, context):
        """在 4FAB70 返回前复制栈内八字节，分别记录 05 请求和状态 20 的播放实参。"""
        start = cpu.reg_read(UC_X86_REG_ESP) + 4
        if address == 0x92B830:
            cpu.reg_write(UC_X86_REG_EAX, self.random.pop(0))
        elif address == 0x4FAB70:
            args = list(struct.unpack('<16i', cpu.mem_read(start, 64)))
            args[8] = bytes(cpu.mem_read(args[8], args[9])) if args[9] else b''
            self.events.append(args)
        elif address == 0x4FC5B0:
            self.events.append(struct.unpack('<5i', cpu.mem_read(start, 20)))
        else:
            tag = self.exe.read_i(start)
            self.events.append(bytes(cpu.mem_read(tag, 28)).decode('utf-16le'))

    def install(self, table, duration):
        """给原 43E640、4A8E70、7A6880 和 4084A0 提供实际字段，不替换这些读取函数。"""
        m = self.exe
        m.reset()
        self.events.clear()
        self.random.clear()
        obj, axis = m.actor, m.obj
        m.write_i(obj, table)
        m.write_i(obj + 0x1F0, 170)
        m.write_i(obj + 0x208, m.owner)
        m.write_i(obj + 0x20C, m.owner + 4)
        m.write_i(m.owner, duration)
        m.write_i(obj + 0x2430, m.table)
        m.write_i(obj + 0x4C8, obj)
        m.write_i(0x10DC134, obj)
        m.write_i(obj + 0x47C, 100)
        m.write_i(obj + 0xC8, axis)
        m.write_i(axis + 8, 0xD23820)
        m.write_i(axis + 0x3C, 1)
        m.cpu.mem_write(axis + 12, struct.pack('<3f', 557., 173., 169.5))
        m.protect(obj + 0x1E20, 0)
        m.protect(obj + 0x1ED4, 1000)
        m.protect(obj + 0x524 + 3 * 0x570, 50)
        m.protect(0x1092204, 4)
        self.assertEqual(m.read_i(table + 0x6F8), 0x836F90)
        m.call(0x835D20, [], obj)
        self.assertEqual(m.read_i(obj + 0x3054), 5)
        self.assertEqual(m.read_i(obj + 0x305C), duration)

    def update(self):
        """从公共 50D200 返回处执行，止于下压动作分派之前。"""
        m = self.exe
        m.cpu.reg_write(UC_X86_REG_EBP, 0x20A0000)
        m.cpu.reg_write(UC_X86_REG_ESP, 0x209FF00)
        m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
        m.cpu.emu_start(0x836ADF, 0x836C6B, count=4000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x836C6B)

    def test_gate_and_hit(self):
        """五只在场不取随机，余数十不投放。重复启动会改方式和起点，受击立即取消。"""
        m = self.exe
        for table in (0xE2837C, 0xE27C74):
            self.install(table, 1234)
            m.protect(0x1092204, 5)
            m.call(0x836F90, [], m.actor)
            m.protect(0x1092204, 4)
            self.random = [10, 9, 1, 0, 0]
            m.call(0x836F90, [], m.actor)
            self.assertEqual(m.read_i(m.actor + 0x3058), 0)
            for tick, index in ((100, 1), (300, 2)):
                m.write_i(0x20C7020, tick)
                m.call(0x836F90, [], m.actor)
                self.assertEqual(m.read_i(m.actor + 0x3058), index)
                self.assertEqual(m.read_i(m.actor + 0x2128), tick)
                self.assertEqual(m.read_i(m.actor + 0x212C), 1234)
                self.update()
            m.call(0x836050, [0, 0, 1], m.actor)
            self.assertEqual(m.read_i(m.actor + 0x3058), 0)
            self.assertEqual(m.read_i(m.actor + 0x2128), -1)
            self.update()
            self.assertEqual(self.events, [])

    def test_press_gate(self):
        """执行两套 +6F0，核对左右距离、纵深、高度取整、取余边界和状态 17 的参数。"""
        m = self.exe
        for table, entry, reach, chance in (
            (0xE2837C, 0x8367F0, 90, 15), (0xE27C74, 0x835E60, 200, 50),
        ):
            self.install(table, 2000)
            self.assertEqual(m.read_i(table + 0x6F0), entry)
            m.write_i(m.actor + 0xD4, m.owner)
            m.write_i(m.owner + 0x114, m.table)
            m.write_i(m.table + 0x7C0, 0)
            m.protect(m.actor + 0x1EF0, 0)
            target, axis = m.allocate(0x100), m.allocate(0x100)
            m.write_i(target, table)
            m.write_i(target + 0xC8, axis)
            m.write_i(axis + 8, 0xD23820)
            m.write_i(m.actor + 0x2430, target)
            for sign in (-1, 1):
                for dx, dy, z, roll, sampled, requested in (
                    (reach, 0, 170, 0, False, False),
                    (0, 30, 170, 0, False, False),
                    (0, 0, 169.499, 0, False, False),
                    (0, 0, 169.5, 300, True, True),
                    (reach - 1, 29, 170, chance, True, False),
                    (reach - 1, 29, 170, 300 + chance - 1, True, True),
                ):
                    with self.subTest(entry=entry, sign=sign, dx=dx, dy=dy, z=z, roll=roll):
                        self.events.clear()
                        self.random = [roll]
                        m.cpu.mem_write(m.obj + 20, struct.pack('<f', z))
                        m.cpu.mem_write(axis + 12, struct.pack('<3f', 557 + sign*dx, 173 + sign*dy, 0))
                        m.call(entry, [], m.actor)
                        self.assertEqual(self.random, [] if sampled else [roll])
                        self.assertEqual(self.events, [(17, 0, 0, 0, 0)] if requested else [])

    def test_delivery(self):
        """两种投放都走真实 +194 片段。停止读条模拟 4C2A33，不运行游戏绘制器。"""
        m = self.exe
        for table in (0xE2837C, 0xE27C74):
            self.install(table, 2000)
            for i in range(5):
                jump = i % 2
                self.random = [9, jump] + ([199, 99, 1, 0, 59] if jump else [])
                start = i * 3000
                m.write_i(0x20C7020, start)
                m.call(0x836F90, [], m.actor)
                # 4BC220 一定读取动作速率，+2130 为零时不按速率折算投放时长。
                m.protect(m.actor + 0x1ED4, 1000 if jump else 1500)
                for elapsed, width in ((0, 0), (1000, 25), (1999, 49), (2000, 50)):
                    m.write_i(0x20C7020, start + elapsed)
                    self.assertEqual(m.call(0x4BAD20, [], m.actor), width)
                    self.update()
                    self.assertEqual(self.events, [])
                m.call(0x7A6B10, [], m.actor)
                self.update()
                self.update()
                data = struct.pack('<3h2B', 299, 149, 99, 0, 3) if jump else b''
                self.assertEqual(self.events, [
                    [260, 100, 50, 557, 173, 170 + 10 * jump, 1, jump, data,
                     len(data), 65535, 0, 0, 0, 0, 0],
                    (20, 0, 0, 0, 0),
                ])
                m.call(m.read_i(table + 0x238), [20, 0, 0, 0], m.actor)
                self.assertEqual(self.events[-1], 'AIRSHIP_UNLOAD')
                self.assertEqual(m.read_i(m.actor + 0x3054), 4 - i)
                self.events.clear()
            m.call(0x836F90, [], m.actor)
            self.assertEqual(m.read_i(m.actor + 0x3058), 0)


if __name__ == '__main__':
    unittest.main()
