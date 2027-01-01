"""在隔离的 x86 映像中执行原 A43A30，记录主界面的耐久底图和部位叠加。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_FPCW

from reference_physics_exe import OriginalPhysics


class OriginalDurabilityHud(OriginalPhysics):
    """沿用同版本哈希和隔离映射，保留装备虚表、阈值、选帧、插值和原调用次序。"""

    def __init__(self):
        """仅提供本机穿戴查询、字段读取、时钟与外部绘图接口。"""
        super().__init__()
        self.lookup = self.code + 0x500
        self.clock = self.code + 0x520
        self.write_i(self.owner, self.owner_table)
        self.write_i(self.owner_table + 0x44c, self.lookup)
        self.write_i(0xd015f8, self.clock)
        self.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        for address, pop in ((self.lookup, 4), (self.clock, 0), (0xbac6e0, 4),
                             (0xbcbaf0, 12), (0xbcbbe0, 36), (0xba9e40, 0), (0xba9eb0, 0)):
            self.cpu.mem_write(address, b"\xc2" + struct.pack("<H", pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=address, end=address)

    def capture(self, cpu, address, _size, _data):
        """记录绘制参数并按原虚函数约定提供当前槽的装备实例。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        first = self.read_i(args)
        if address == self.lookup:
            self.slots.append(first)
            cpu.reg_write(UC_X86_REG_EAX, self.items.get(first, 0))
        elif address == self.clock:
            cpu.reg_write(UC_X86_REG_EAX, self.now)
        elif address == 0xbac6e0:
            cpu.reg_write(UC_X86_REG_EAX, first)
        elif address == 0xba9e40:
            self.effect = first
        elif address == 0xba9eb0:
            self.effect = 0
        else:
            color = 0xffffffff if address == 0xbcbaf0 else self.read_i(args + 24) & 0xffffffff
            self.calls.append((first, self.read_i(args + 4), self.read_i(args + 8), self.effect, color))

    def draw(self, items, now=0):
        """传入槽到最大和当前耐久的映射，None 表示本机角色对象尚未就绪。"""
        self.write_i(0x10dc134, self.owner if items is not None else 0)
        self.items, self.now = {}, now
        self.slots, self.calls, self.effect = [], [], 0
        for slot, (maximum, current) in (items or {}).items():
            item = 0x2070000 + slot * 0x1000
            self.items[slot] = item
            self.write_i(item, 0xd29dfc)
            self.write_i(item + 0x130, maximum)
            self.write_i(item + 0x700, current)
        self.write_i(0x200f000, self.stop)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x37f)
        self.cpu.emu_start(0xa43a30, self.stop, count=20000)
        if self.cpu.reg_read(UC_X86_REG_ESP) != 0x200f004 or self.effect != 0:
            raise AssertionError("耐久绘制未正常返回或未恢复绘图状态")
        return self.calls


class DurabilityHudTest(unittest.TestCase):
    """验证主界面消费者，不向外部进程或游戏服务器发送请求。"""

    @classmethod
    def setUpClass(cls):
        """按测试类复用只读原指令。"""
        cls.hud = OriginalDurabilityHud()

    def test_threshold_and_repair(self):
        """向下取整后临界值包含在内，修复、卸下和无最大耐久者不显示。"""
        self.assertEqual(self.hud.draw(None), [])
        self.assertEqual(self.hud.slots, [])
        self.assertEqual(self.hud.draw({9: (35, 4), 15: (0, 0)}), [])
        self.assertEqual(self.hud.slots, list(range(22, -1, -1)))
        self.assertEqual(self.hud.draw({9: (35, 3)}, 250), [
            (597, 124, 56, 0, 0xffffffff), (597, 124, 57, 2, 0x99ffffff)])
        self.assertEqual(self.hud.draw({9: (35, 35)}), [])
        self.assertEqual(self.hud.draw({}), [])

    def test_parts(self):
        """多个损坏部位只画一次底图，其余槽位走默认帧。"""
        calls = self.hud.draw({slot: (30, 0) for slot in range(9, 17)})
        self.assertEqual(calls, [(597, 124, 56, 0, 0xffffffff)] + [
            (597, 124, frame, 2, 0x80ffffff) for frame in (56, 62, 58, 59, 60, 61, 56, 57)])

    def test_blink(self):
        """同屏低耐久与已损坏两件装备，后者透明度不参与往返。"""
        for now in range(501):
            alpha = 153 * min(now, 500 - now) // 250
            self.assertEqual(self.hud.draw({9: (20, 0), 12: (20, 2)}, now), [
                (597, 124, 56, 0, 0xffffffff),
                (597, 124, 60, 2, (alpha << 24) | 0xffffff),
                (597, 124, 57, 2, 0x80ffffff)], now)


if __name__ == "__main__":
    unittest.main()
