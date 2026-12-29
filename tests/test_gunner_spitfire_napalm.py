"""原映像 724DF6、71B232 和 67DB90 对地狱烈炎的状态、时钟和附加包。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EBX,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
import test_gunner_spitfire_grenades as grenade


class SpitfireNapalm(unittest.TestCase):
    """仅读取本地原始 PVF 和原 EXE。外部调用的替身保留原函数的参数个数。"""

    @classmethod
    def setUpClass(cls):
        """分开装入地下城和决斗场表。"""
        archive = Archive.open(grenade.ROOT / "dnf-client/Script.pvf")
        cls.data = archive.read("skill/gunner/napalmbomb.skl").decode("cp949").split("[pvp]")

    @staticmethod
    def setup(vtable=0xDF2844):
        """准备一份独立的原类虚表、控制者、技能缓冲区和调用栈。"""
        m = PassiveActionMachine()
        actor = m.obj + 0x10000
        frame = m.stack + 0x100
        m.write(actor, vtable)
        m.write(0xFC5CAC, 128, m.slots, 0)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_EBP, frame)
        m.cpu.reg_write(UC_X86_REG_ESI, actor)
        return m, actor, frame

    def test_release(self):
        """执行 724DF6 的发动键组查询、松手最早时刻、整段保持和超时强制出手。"""
        for mode in self.data:
            static = grenade.SpitfireGrenades.section(mode, "static data")
            draw = 156
            limit = draw + static[1] + static[2]
            for t, held, result in [(0, False, draw), (draw+1, False, draw+1),
                                     (limit-1, True, None), (limit, True, limit)]:
                m, actor, _ = self.setup()
                m.write(actor+0x3414, 53)
                m.write(actor+0x3448, 3)
                m.write(actor+0x3450, -1)
                m.write(actor+0x3A48, draw, static[1], static[1]+static[2])
                m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
                m.stub(0xBC3B90, 0, result=t)
                mgr = m.obj + 0x19000
                m.stub(m.read(0xDF2844+0x75C), 0, result=mgr)
                m.write(mgr, mgr+0x100)
                m.write(mgr+0x138, m.stop+0x300)
                m.stub(m.stop+0x300, 1, 1, result=int(held))
                m.stub(0x5C37C0, 4, 4)
                m.cpu.reg_write(UC_X86_REG_EAX, 8)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.run(0x724DF6, 0x724EDC)
                group = [args for pc, _, args in m.log if pc == m.stop+0x300]
                self.assertEqual(group, [[actor+0x2EA0]])
                notices = [args for pc, _, args in m.log if pc == 0x5C37C0]
                if result is None:
                    self.assertEqual(notices, [])
                else:
                    self.assertEqual(notices, [[53, m.slots, 4, 1]])
                    self.assertEqual(m.read(m.slots), result)

    def test_payload(self):
        """保留原 43F720 和 x87 的截断。测试等级一尺寸分母与当前等级各自的读取。"""
        for i, mode in enumerate(self.data):
            static = grenade.SpitfireGrenades.section(mode, "static data")
            width, *levels = grenade.SpitfireGrenades.section(mode, "level info")
            rows = list(zip(*[iter(levels)]*width))
            for level, age in [(1, 0), (7, static[1]//2), (20, static[1]+1)]:
                with self.subTest(mode=i, level=level, elapsed=age):
                    self.payload(static, rows, level, age)

    def payload(self, static, rows, level, age):
        """只替换技能读取、查角色等级和网络出口，保留原整数列选择和写入指令。"""
        m, actor, frame = self.setup()
        row = rows[level-1]
        draw = 177
        m.write(actor+0x3A48, draw, static[1], static[1]+static[2])
        m.write(actor+0x342C, draw+age)
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        m.stub(0x562570, 2, 2, result=dict(enumerate(static)))
        m.stub(0x4D9B00, 5, 5, result=dict(enumerate(row)))
        m.stub(m.read(0xDF2844+0x1DC), 0, result=60)
        m.stub(m.read(0xDF2844+0x2D4), 1, 1, result=m.obj+0x19000)
        m.stub(m.read(0xDF2844+0xCC), 0, result=0)
        m.stub(0x4FA610, 0, 10)
        reads = []

        def query(cpu, pc, size, data):
            """让 562690 依实参选行，避免等级一分母被错误替换为当前等级。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            col, rank = m.read(sp+4), m.read(sp+8)
            reads.append((col, rank))
            cpu.reg_write(UC_X86_REG_EAX, rows[rank-1][col])
            cpu.reg_write(UC_X86_REG_ESP, sp+36)
            cpu.reg_write(UC_X86_REG_EIP, m.read(sp))
        m.cpu.hook_add(UC_HOOK_CODE, query, begin=0x562690, end=0x562690)
        m.cpu.reg_write(UC_X86_REG_EAX, level)
        m.cpu.reg_write(UC_X86_REG_EDI, m.obj+0x18000)
        m.run(0x71B232, 0x71B500)
        self.assertEqual(reads, [(1, level), (2, level), (3, level), (4, level), (1, 1), (6, level)])
        self.assertEqual([args[0] for pc, _, args in m.log if pc == 0x562570], [3, 4, 5, 0])
        self.assertEqual([(args[0], args[4]) for pc, _, args in m.log if pc == 0x4D9B00], [(0, 13), (5, 0)])
        rates = [100+(v-100)*min(age, static[1])//static[1] for v in static[3:6]]
        power, burst, zone = [v*r//100 for v, r in zip(row, rates)]
        packed = struct.pack("<HHHHHIHH", power-100, burst, zone, row[3], row[4], row[5], static[0], rows[0][1])
        self.assertEqual(m.read(0xFC5CB4), len(packed))
        self.assertEqual(bytes(m.cpu.mem_read(m.slots, len(packed))), packed)
        call = next(args for pc, _, args in m.log if pc == 0x4FA610)
        self.assertEqual(call[:3], [actor, 22209, row[6]])
        self.assertEqual(call[6:8], [18, m.slots])

    def test_child(self):
        """只允许控制席执行 67DB90 对应的两字节子爆炸创建，物件编号来自原分支。"""
        for local in [True, False]:
            m, actor, _ = self.setup(0xD6654C)
            m.write(actor+0x888, 817, 304)
            m.stub(0x4A8E70, 0, result=int(local))
            create = m.read(0xD6654C+0x2CC)
            m.stub(create, 13, 13)
            m.run(0x67DB85, 0x67DBF4)
            children = [args for pc, _, args in m.log if pc == create]
            if not local:
                self.assertEqual(children, [])
                continue
            self.assertEqual(children, [[22210, 817, 0, 0, 0, 0, 0, 4, 0, 2, m.slots, 0, 0]])
            self.assertEqual(bytes(m.cpu.mem_read(m.slots, 2)), struct.pack("<H", 304))


if __name__ == "__main__":
    unittest.main()
