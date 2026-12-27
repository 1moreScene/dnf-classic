"""隔离执行枪弹的 +268、贯穿判定和弩箭接触记录。复用固定散列的 Citris-60 映像。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP

from reference_game_windows_exe import OriginalGameWindows


class GunnerPiercing(unittest.TestCase):
    """保留 679B30 → 4AA6D0 → 4F97C0，只提供对象访问器、外部效果和随机输入。"""

    def setUp(self):
        """实际 +2C0 从无独立武器的父对象查询返回空，+35C 按原指令读 +530、+534。"""
        m = self.m = OriginalGameWindows()
        table, self.bullet, self.victim = m.manager, m.manager + 0x1000, m.manager + 0x3000
        m.write(self.bullet, table)
        m.write(self.victim, table)
        for slot, code in (
            (0x32C, "c20800"),  # 保持初始防御百分比 100
            (0x1A8, "31c0c3"),  # 贯穿完成后的攻击附加事件无额外 ATK
            (0x2B8, "31c0c3"),  # 不提供穿戴武器，跳过耐久回调
            (0x94, "8b4424048b848100010000c20400"),
            (0x9C, "8b8104010000c3"),
            (0x2C, "8b81000200003b4424040f94c0c20400"),
            (0x368, "8d8134050000c20800"),
            (0x170, "c20400"),
        ):
            stub = m.stop + 0x100 + slot * 8
            m.write(table + slot, stub)
            m.cpu.mem_write(stub, bytes.fromhex(code))
        for slot in (0x198, 0x2C0, 0x35C, 0x268):
            m.write(table + slot, m.read(0xD60034 + slot))
        self.assertEqual(m.read(table + 0x268), 0x679B30)
        self.destroy = m.read(table + 0x170)
        for addr, code in (
            (0x4498C0, "c3"), (0x402180, "8b01c3"), (0x438B60, "d901c3"),
            (0x4FF0B0, "b850000000c3"), (0x4FF050, "b86e000000c3"),
            (0x6769D0, "c21000"), (0xC5BA03, "31c0c3"), (0x4F9350, "c20c00"),
            (0x4A8E70, "8b8130020000c3"), (0x4C44B0, "8b01c3"), (0x92B830, "c3"),
        ):
            m.cpu.mem_write(addr, bytes.fromhex(code))
        for addr in (self.destroy, 0x6769D0, 0x92B830, 0x4F97C0, 0x4C44B0):
            m.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=addr, end=addr)

    def observe(self, cpu, address, size, user):
        """记录子弹坐标、贯穿输入和目标注销调用。随机数由测试提供，比较与取余使用原指令。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x92B830:
            cpu.reg_write(UC_X86_REG_EAX, self.draws.pop(0))
        elif address == 0x6769D0:
            self.events.append(tuple(self.m.read(sp + i) for i in (4, 8, 12)))
        elif address == 0x4F97C0:
            self.events.append(("power", self.m.read(sp + 4)))
        elif address == 0x4C44B0:
            self.events.append("active")
        elif address == self.destroy:
            self.events.append("stop")

    def contact(self, power, resistance, draws, *, active=True, local=True, silver=False, stuck=False):
        """按原 +268 接触一次，每次改变目标类别与抗性，检查普通手弩 +900、+904 的最后一次写入。"""
        m, o, t = self.m, self.bullet, self.victim
        self.draws, self.events = list(draws), []
        m.write(o + 0x230, local)
        m.write(o + 0x530, power)
        m.write(o + 0x880, 4)
        m.write(o + 0x890, 30 if silver else 0)
        m.write(o + 0x100, 112, 200, 81)
        m.write(o + 0x900, 0, 0, 0, 0)
        m.write(t + 0x104, 200)
        m.write(t + 0x200, 0x11 if active else 0x21)
        m.write(t + 0x534, resistance)
        m.call(0x679B30, o, t, m.manager + 0x5000, stuck)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), m.stack + 16)
        self.assertEqual([m.read(o + 0x900 + 4 * i) for i in range(4)], [t, 112, 200, 81])
        self.assertFalse(self.draws)
        return self.events

    def test_pierce_threshold(self):
        """活动和非活动物件两种抗性路径，边界相等即停止。零贯穿无需抽样。"""
        for active in (True, False):
            start = [("power", 25)] + (["active"] if active else [])
            self.assertEqual(self.contact(25, 10, [11499], active=active), start)
            self.assertEqual(self.contact(25, 10, [11500], active=active), start + ["stop"])
            self.assertEqual(self.contact(0, -5, [], active=active), [("power", 0), "stop"])
        self.assertEqual(self.contact(1000, 0, [9999]), [("power", 1000), "active"])

    def test_silver_order_and_stuck(self):
        """银弹占用前两次随机数，STUCK 仍进行贯穿。观察席记录弩箭但不进行贯穿抽样。"""
        self.assertEqual(self.contact(25, 0, [0, 59, 2500], silver=True),
                         [(139, 201, 50), ("power", 25), "active", "stop"])
        self.assertEqual(self.contact(25, 0, [2499], silver=True, stuck=True),
                         [("power", 25), "active"])
        self.assertEqual(self.contact(25, 0, [], local=False, stuck=True), [])
        self.assertEqual(self.contact(25, 0, [59, 0], local=False, silver=True),
                         [(80, 201, 109)])

    def test_silver_collision_object(self):
        """6BE9D0 查找 IRDCollisionObject。非活动物件走相同的银弹分支，贯穿读取 +534。"""
        m = self.m
        self.assertEqual(m.read(0x6BEA61), 0xFB461C)
        self.assertEqual(m.read(0x6BEA66), 0xFB2210)
        for address, name in ((0xFB461C, b".?AVIRDCollisionObject@@"), (0xFB2210, b".?AVCNRDObject@@")):
            self.assertEqual(bytes(m.cpu.mem_read(address + 8, 40)).split(b"\0", 1)[0], name)
        self.assertEqual(self.contact(25, 20, [0, 59, 500], silver=True, active=False),
                         [(139, 201, 50), ("power", 25), "stop"])


if __name__ == "__main__":
    unittest.main()
