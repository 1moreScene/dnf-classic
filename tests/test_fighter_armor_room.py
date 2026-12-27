"""执行格斗家入场和 4E5DA6 的四槽循环。另行保留旧测试对反编译文本的全量核验。"""
import json
import struct
import unittest
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_super_armor_lifecycle_exe import ROOT, LifecycleOracle, execution_evidence


class FighterRoom(LifecycleOracle):
    """执行 6D8A80 → 4D3CE0 → 4E5C50，在原附加管理器检查实例存活与解除次序。"""

    def __init__(self, preparing=False):
        """补齐原入场所需角色外部接口，保留 4BDB60 → 4FC320 对 +2FC 的真实调用。"""
        super().__init__()
        m, actor = self.m, self.actor
        self.events = []
        self.visits = []
        self.state = 14 if preparing else 0
        self.skill = m.manager + 0x2a000
        self.duration[actor + 0x1e20] = self.state
        self.starts[actor + 0x80] = 0
        m.write(actor + 0x1b90, self.manager)
        m.write(actor + 0x2db8, 20 if preparing else -1)
        m.write(actor + 0x398d, 1)
        # 原 578450 访问空链表，原数值副本写入端使用私有表。
        node, buffers, motion = [m.manager + v for v in (0x21000, 0x22000, 0x25000)]
        m.write(node, node, node)
        m.write(actor + 0x1e10, node)
        m.write(0x1298bc8, buffers, 0)
        m.write(buffers + 0x44, buffers + 0x1000, buffers + 0x2000)
        m.write(actor + 0xc8, motion)
        m.write(motion, motion + 0x100)
        m.write(motion + 0x100, self.table)
        for slot, count in ((0x34, 0), (0xc, 2), (0x52c, 1), (0x714, 1), (0x71c, 2),
                            (0x724, 1), (0x1ac, 0), (0x2ac, 0), (0x2ec, 1), (0x2f4, 1),
                            (0x214, 0), (0x494, 1), (0x118, 4), (0x238, 4), (0x360, 0),
                            (0x500, 0), (0x5c0, 0), (0x6a0, 1), (0x670, 1), (0x7b8, 2)):
            addr = m.stop + 0x1000 + slot
            self.virtual[addr] = (slot, count)
            m.write(self.table + slot, addr)
            m.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', count * 4))
        # 非 APC、非本机操控分支；外部资源、图形、运动及计时器重置不涉及附加状态管理器。
        for addr, code in ((0x473460, 'c3'), (0x4a8e70, '31c0c3'), (0x4a6df0, 'c3'),
                           (0x43b330, 'c3'), (0x522710, 'c3'), (0xbc3cb0, 'c20400')):
            m.cpu.mem_write(addr, bytes.fromhex(code))

    def record(self, cpu, address, size, user):
        """记录原指令读入管理器的指针和实际撤销的实例，不改 579650、579D00 函数。"""
        super().record(cpu, address, size, user)
        if address in self.virtual and address >= self.m.stop + 0x1000:
            slot, _ = self.virtual[address]
            value = {0x6a0: self.skill, 0x670: 1}.get(slot, 0)
            cpu.reg_write(UC_X86_REG_EAX, value)
        if address in (0x6d8a80, 0x4d3ce0, 0x4e5c50, 0x4bdb60, 0x4fc320, 0x4e5da6):
            self.visits.append(address)
        if address in (0x579650, 0x579d00):
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if self.m.read(sp) in (0x4e5e28, 0x4e5e65):
                assert cpu.reg_read(UC_X86_REG_ECX) == self.manager
                self.events.append((address, self.m.read(sp + 4)))

    def cache(self, index, active=True):
        """4E2A75、4E2AEF、4E2B66、4E2BDD 选用 D28BBC 和 D2819C，直接提供构造后的空对象。"""
        app = self.m.manager + 0x30000 + index * 0x200
        table = 0xd28bbc if index == 0 else 0xd2819c
        self.m.write(app, table)
        self.duration[app + 0x40] = 0
        if active:
            self.call(self.m.read(table + 0x50), app, self.actor, self.actor, 0, 0, 0, -1, 0)
            assert app in self.instances()
        return app

    def enter(self):
        """按同版本格斗家虚表 +10 入场，确认尾跳、公共重置和职业收尾均已执行。"""
        self.visits.clear()
        self.events.clear()
        self.calls.clear()
        self.call(self.m.read(0xdf2044 + 0x10), self.actor)
        assert self.visits == [0x6d8a80, 0x4d3ce0, 0x4e5c50, 0x4bdb60, 0x4fc320, 0x4e5da6]
        assert bytes(self.m.cpu.mem_read(self.actor + 0x398d, 1)) == b'\0'


class FighterArmorRoom(unittest.TestCase):
    """原附加管理器八组场景与另行实际执行的入场回调。"""

    def test_execution_evidence(self):
        """完整比较可由同版本 EXE 直接执行的字段，旧 17 个文本摘要仍由原测试逐个检查。"""
        stored = json.loads((ROOT/'docs/pvf-script/evidence/super-armor-lifecycle.json').read_text(encoding='utf8'))
        self.assertEqual(len(stored['room_function_sources']), 17)
        self.assertEqual(len(stored['scenarios']), 8)
        self.assertEqual(execution_evidence(), {k: v for k, v in stored.items() if k != 'room_function_sources'})

    def test_four_cached_slots(self):
        """四个已登记槽全撤销，前后相邻槽、+3624 霸体及管理器中的其他实例均保留。"""
        o = FighterRoom()
        m, actor = o.m, o.actor
        armor = o.create(0, 2000, 3, 10)
        m.write(actor + 0x3624, armor)
        self.assertTrue(o.tick(11)['armored'])
        o.departed(actor)
        before = bytes(m.cpu.mem_read(armor, 0x94))
        cache = [o.cache(i) for i in range(6)]
        m.write(actor + 0x2f28, cache[4], *cache[:4], cache[5])
        slots = bytes(m.cpu.mem_read(actor + 0x2f28, 24))
        o.now = 800
        o.enter()
        self.assertEqual(o.events, [(addr, app) for app in cache[:4] for addr in (0x579650, 0x579d00)])
        self.assertEqual(bytes(m.cpu.mem_read(actor + 0x2f28, 24)), slots)
        self.assertEqual(m.read(actor + 0x3624), armor)
        self.assertEqual(bytes(m.cpu.mem_read(armor, 0x94)), before)
        self.assertEqual(o.instances(), [armor, cache[4], cache[5]])
        self.assertIn(['0x2fc', [0, 0]], o.calls)
        self.assertFalse(o.override)
        self.assertEqual(o.starts[armor + 8], 10)
        self.assertTrue(o.tick(801)['armored'])
        self.assertTrue(o.tick(2009)['armored'])
        self.assertNotIn(armor, o.tick(2010)['instances'])
        self.assertFalse(o.override)

    def test_empty_stale_and_duplicate(self):
        """空槽不查，未登记和已移除的重复指针只查不撤，准备中的霸体只调用取消。"""
        o = FighterRoom(preparing=True)
        active, stale = o.cache(0), o.cache(1, active=False)
        o.m.write(o.actor + 0x2f2c, 0, stale, active, active)
        o.enter()
        self.assertEqual(o.events, [(0x579650, stale), (0x579650, active),
                                    (0x579d00, active), (0x579650, active)])
        self.assertFalse(o.instances())
        self.assertEqual(o.m.read(o.actor + 0x2db8), 0xffffffff)
        self.assertEqual([e for e in o.calls if e[0] in ('0x6a0', '0x670', '0x7b8')],
                         [['0x6a0', [20]], ['0x670', [20]], ['0x7b8', [o.skill, 1]]])


if __name__ == '__main__':
    unittest.main()
