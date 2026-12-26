"""隔离执行 Citris-60 普通房间的过门人数、掉落等待、提交席位、倒计时和头顶气泡分支。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)

from reference_physics_exe import OriginalPhysics


class Gate(OriginalPhysics):
    """外部提供角色位置、死亡位、对象类型及时间，保留原方向表、矩形、计数和状态跳转。"""

    scene, world, room = 0x2010000, 0x2020000, 0x2021000
    party, local, mode = 0x2022000, 0x2023000, 0x2024000
    users, actors, items = 0x2070000, 0x2080000, 0x2090000
    stack = 0x20f0000

    def __init__(self):
        """用固定容量代替临时向量分配，记录换房请求和图像接口的参数。"""
        super().__init__()
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x37f)
        self.write_i(0x108BDD8, self.mode)
        self.write_i(self.mode + 0x18, 3)
        self.write_i(0x108C6CC, self.party)
        self.write_i(0x108C6BC, self.local)
        self.write_i(self.scene + 0x90, self.world)
        self.write_i(self.world + 0x114, self.scene)
        self.write_i(self.scene + 0x40, self.room)
        self.write_i(self.scene + 0x8C, 4)
        self.write_i(self.scene + 0x754, 1)
        self.write_i(self.room + 0x234, self.scene)
        self.write_i(self.scene + 0x98, 5)
        self.write_i(self.scene + 0x9C, 6)
        self.write_i(self.room + 0x238, 15)
        for direction in range(4):
            for i, value in enumerate((100 * direction, 20, 60, 40)):
                self.write_i(self.room + 0x23C + 16 * direction + 4 * i, value)
        for slot, code in ((0x98, '8b4104 c3'), (0x9C, '8b4108 c3'),
                           (0x2C, '8b410c 3b442404 0f94c0 c20400')):
            self.write_i(self.table + slot, self.code + slot)
            self.cpu.mem_write(self.code + slot, bytes.fromhex(code))
        for slot in (0x400, 0x710):
            self.write_i(self.table + slot, self.read_i(0xDF1844 + slot))
        # 读取夹具字段、获取队长席位、排除特殊模式、释放临时表、读取外部时钟。
        for addr, code in ((0x402180, '8b01 c3'), (0x441A70, '31c0 c20400'),
                           (0x43FBB0, '31c0 c3'), (0xC5ABE3, 'c3'),
                           (0xBC3B90, '8b01 c3'), (0xBC3BF0, 'c20800'),
                           (0xBC3C70, 'c3'), (0xBD3C60, '31c0 c3'),
                           (0x404540, 'c20400'), (0x52C320, 'b800000202 c20400'),
                           (0xB3CA20, 'c20400'), (0xB3CB00, 'c20800'), (0xB3DB10, 'c3'),
                           (0xBB1B10, 'c20400'), (0xBAC6E0, '8b442404 c20400'),
                           (0xBCBAF0, 'c20c00')):
            self.cpu.mem_write(addr, bytes.fromhex(code))
        self.write_i(0xD0128C, 0xBD3C60)
        self.calls = []
        self.body = bytearray()
        for address in (0x54F1ED, 0xBC3BF0, 0xBC3C70, 0x48FE10, 0xBB1B10, 0xBCBAF0,
                        0xB3CA20, 0xB3CB00, 0xB3DB10):
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=address, end=address)

    def record(self, cpu, address, size, data):
        """第一次遍历席位时预留四个指针，其余钩子只读取外调参数。"""
        if address == 0x54F1ED:
            if cpu.reg_read(UC_X86_REG_EBX) == 0x10:
                # 入口 push ebp 后，局部向量的 begin/end/capacity 位于 ebp-30h 起。
                for i, delta in enumerate((0, 0, 16)):
                    self.write_i(self.stack - 4 - 0x30 + 4 * i, self.vector + 0x800 + delta)
            return
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xB3CB00:
            self.body.extend(cpu.mem_read(self.read_i(sp + 4), self.read_i(sp + 8)))
        elif address == 0xB3DB10:
            self.calls.append((address, bytes(self.body)))
        elif address in (0xBC3BF0, 0xBC3C70):
            clock = cpu.reg_read(UC_X86_REG_ECX)
            if clock in (self.scene + 0x758, self.scene + 0x788):
                self.calls.append((address, clock - self.scene))
        else:
            count = {0x48FE10: 1, 0xBB1B10: 2, 0xBCBAF0: 3, 0xB3CA20: 1}[address]
            self.calls.append((address, *(self.read_i(sp + 4 + 4 * i) for i in range(count))))

    def run_block(self, start, end):
        """限制原指令执行预算，并保证确实到达预期出口。"""
        self.cpu.emu_start(start, end, count=10000)
        if self.cpu.reg_read(UC_X86_REG_EIP) != end:
            raise AssertionError('原指令未到达预期出口')

    def tick(self, positions, drops=(), *, dead=(), leader=0, local=0, wait=0, loot=0, combat=False):
        """从 54F0A0 更新一帧。位置用方向号表示，4 在所有门外，None 为空席。"""
        self.calls.clear()
        self.body.clear()
        self.write_i(0x10DC134, self.actors + local * 0x4000)
        self.write_i(self.world + 0x12C, int(combat))
        self.write_i(self.scene + 0x758, wait)
        self.write_i(self.scene + 0x788, loot)
        self.write_i(self.party + 0x20, leader)
        self.write_i(self.local + 0x2C, self.users + local * 0x400)
        for seat in range(4):
            user, actor = self.users + seat * 0x400, self.actors + seat * 0x4000
            pos = positions[seat] if seat < len(positions) else None
            self.write_i(self.party + 0x10 + seat * 4, user if pos is not None else 0)
            if pos is None:
                continue
            self.write_i(user + 0x288, actor)
            self.write_i(actor, self.table)
            self.write_i(actor + 4, pos * 100)
            self.write_i(actor + 8, 20)
            self.write_i(actor + 0xD4, self.world)
            self.write_i(actor + 0x1E18, int(seat in dead))
        self.write_i(self.world + 0x10, self.items)
        self.write_i(self.world + 0x14, self.items + 4 * len(drops))
        for i, (x, y, kind) in enumerate(drops):
            item = self.items + 0x100 + i * 0x20
            self.write_i(self.items + 4 * i, item)
            for j, value in enumerate((self.table, x, y, kind)):
                self.write_i(item + 4 * j, value)
        self.write_i(self.stack, self.stop)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.scene)
        self.run_block(0x54F0A0, self.stop)
        return self.read_i(self.scene + 0x754)

    def draw(self, seat, elapsed, excluded=4):
        """以 (100,200) 和 +15C=70 进入绘制块，捕获取图与提交位置。"""
        self.calls.clear()
        actor = self.actors + seat * 0x4000
        self.write_i(self.scene + 0x8C, excluded)
        self.write_i(actor + 0x80, elapsed)
        self.write_i(actor + 0x15C, 70)
        for reg, value in ((UC_X86_REG_ESP, self.stack), (UC_X86_REG_ESI, actor),
                           (UC_X86_REG_EBX, 100), (UC_X86_REG_EDI, 200)):
            self.cpu.reg_write(reg, value)
        self.run_block(0x4E6D99, 0x4E6E11)
        return self.calls

    def init_digits(self):
        """提供已经分配的数字对象、缓冲和图集，保留原初始化、数字编码与绘制器。"""
        self.cpu.mem_write(0xC487F8, bytes.fromhex('b800120302 c3'))
        # 为 C69521 提供线程的默认字符转换环境，保留原十进制转换及单字节转宽字符循环。
        self.cpu.mem_write(0xC65751, bytes.fromhex('b800140302 c3'))
        self.write_i(0x2031464, 0x2031500)
        self.write_i(0x10827FC, 0x2031500)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack + 0x100)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_EDI, self.table + 0x1000)
        self.cpu.reg_write(UC_X86_REG_ESI, self.scene)
        self.write_i(self.stack + 0x100 - 0x10, 0x21)
        self.run_block(0x55012E, 0x55017F)

    def countdown(self):
        """执行场景的 54EFFE 调用，记录原 BB6D10 选帧后送往 BCBAF0 的参数。"""
        self.calls.clear()
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESI, self.scene)
        self.run_block(0x54EFFC, 0x54F003)
        return self.calls


class DungeonGateTests(unittest.TestCase):
    """核对普通副本过门的边界和实际送往绘制器的帧号。"""

    def test_countdown(self):
        """只有状态 2 绘制数字。精确 5000 毫秒可提交 0，掉落等待不再提交。"""
        g = Gate()
        g.init_digits()
        p, drops = [4, 1, 1], [(100, 20, 0x121)]
        self.assertEqual(g.countdown(), [])
        self.assertEqual(g.tick([4, 4, 1]), 0)
        self.assertEqual(g.countdown(), [])
        for ms, frame in ((0, 128), (999, 128), (1000, 127), (2000, 126), (3000, 125),
                          (4000, 124), (4999, 124), (5000, 123)):
            self.assertEqual(g.tick(p, drops, wait=ms), 2)
            self.assertEqual(g.countdown(), [(0xBCBAF0, 285, 220, frame)])
        self.assertEqual(g.tick(p, drops, wait=5001), 3)
        self.assertEqual(g.countdown(), [])
        self.assertEqual(g.tick(p, drops, loot=1999), 3)
        self.assertEqual(g.countdown(), [])
        self.assertEqual(g.tick(p, drops, loot=2001), 4)
        self.assertEqual(g.countdown(), [])

    def test_quorum(self):
        """一至四名活人、分门、死亡及空席，初始状态须先脱离多数。"""
        g = Gate()
        self.assertEqual(g.tick([1, 1]), 1)
        self.assertEqual(g.tick([4, 1]), 0)
        for positions, expected in (([1], 3), ([1, 4], 0), ([1, 1], 3), ([1, 4, 4], 0),
                                    ([1, 1, 4], 2), ([1, 1, 2, 2], 0), ([1, 1, 1, 4], 2)):
            with self.subTest(positions=positions):
                self.assertEqual(g.tick(positions, combat=True), 1)
                self.assertEqual(g.tick([4] * len(positions)), 0)
                self.assertEqual(g.tick(positions), expected)
        self.assertEqual(g.tick([4, None, 1, 1], dead=(0,)), 3)

    def test_wait(self):
        """失去多数复位，全员提前结束。保留多数时比较严格大于 5000 和 2000。"""
        g = Gate()
        self.assertEqual(g.tick([4, 4, 4]), 0)
        self.assertEqual(g.tick([4, 1, 1]), 2)
        self.assertEqual(g.calls, [(0xBC3BF0, 0x758)])
        self.assertEqual(g.tick([4, 1, 2], wait=5100), 0)
        self.assertEqual(g.calls, [(0xBC3C70, 0x758), (0xBC3C70, 0x788)])
        self.assertEqual(g.tick([4, 1, 1]), 2)
        self.assertEqual(g.tick([1, 1, 1], wait=10), 3)
        self.assertEqual(g.calls, [(0xBC3BF0, 0x788)])
        self.assertEqual(g.tick([1, 1, 1]), 4)
        self.assertEqual(g.tick([4, 4, 4], combat=True), 1)
        self.assertEqual(g.tick([4, 4, 4]), 0)
        p, drops = [4, 1, 1], [(100, 20, 0x121)]
        self.assertEqual(g.tick(p, drops), 2)
        self.assertEqual(g.tick(p, drops, wait=5000), 2)
        self.assertEqual(g.tick(p, drops, wait=5001), 3)
        self.assertEqual(g.calls, [(0xBC3BF0, 0x788)])
        self.assertEqual(g.tick(p, drops, loot=2000), 3)
        self.assertEqual(g.tick(p, drops, loot=2001), 4)
        g.tick(p, drops, local=1)
        self.assertEqual(g.calls, [])
        g.tick(p, drops, local=0)
        self.assertEqual(g.calls[:2], [(0x48FE10, 1), (0xB3CA20, 48)])
        # 向右换房，报送站在门外的队长 (400,20)，其余统计和外部时间由夹具置零。
        self.assertEqual(g.calls[2], (0xB3DB10, bytes.fromhex('06 06 90010000 14000000') + bytes(28)))
        g.tick(p, drops)
        self.assertEqual(g.calls, [(0x48FE10, 1)])

    def test_drop(self):
        """物品只按当帧的类型和坐标判定。移走最后一件或离开门后的行为分开验证。"""
        g = Gate()
        self.assertEqual(g.tick([4]), 0)
        inside = [(100, 20, 0x121), (159, 59, 0x121)]
        outside = [(160, 20, 0x121), (100, 60, 0x121), (0, 20, 0x121), (100, 20, 0x11)]
        self.assertEqual(g.tick([1], inside), 3)
        self.assertEqual(g.tick([1], inside, loot=100), 3)
        self.assertEqual(g.tick([1], inside[1:], loot=200), 3)
        self.assertEqual(g.tick([1], outside, loot=300), 4)
        self.assertEqual(g.tick([4], inside), 4)
        self.assertEqual(g.calls, [(0x48FE10, 4)])
        self.assertEqual(g.tick([4], combat=True), 1)
        self.assertEqual(g.tick([4]), 0)
        self.assertEqual(g.tick([1], inside), 3)
        self.assertEqual(g.tick([4], inside, loot=10), 4)

    def test_direction(self):
        """未开放的方向不计数。过半换门沿用时钟，提交时仍须有有效方向。"""
        g = Gate()
        self.assertEqual(g.tick([4, 4, 4]), 0)
        g.write_i(g.room + 0x238, 1)
        self.assertEqual(g.tick([0, 0, 4]), 0)
        self.assertEqual(g.draw(0, 0), [])
        self.assertEqual(g.tick([1, 1, 4]), 2)
        g.write_i(g.room + 0x238, 15)
        self.assertEqual(g.tick([2, 2, 4], wait=4500), 2)
        self.assertEqual(g.calls, [])
        self.assertEqual(g.tick([2, 2, 4], wait=5001), 3)
        self.assertEqual(g.tick([2, 2, 4]), 4)
        self.assertEqual(g.tick([4, 4, 4]), 4)
        self.assertEqual(g.calls, [(0x48FE10, 4)])
        self.assertEqual(g.body, b'')

    def test_bubble(self):
        """仅一人就位也可有气泡，覆盖四个方向、两帧切换、方向排除和离开。"""
        g = Gate()
        self.assertEqual(g.tick([4, 4]), 0)
        for direction in range(4):
            self.assertEqual(g.tick([direction, 4]), 0)
            for ms, phase in ((0, 0), (249, 0), (250, 1), (499, 1), (500, 0)):
                frame = 75 + direction * 2 + phase
                self.assertEqual(g.draw(0, ms), [(0xBB1B10, 16, frame), (0xBCBAF0, 110, 120, frame)])
            self.assertEqual(g.draw(0, 0, direction), [])
            self.assertEqual(g.draw(1, 0), [])
        self.assertEqual(g.tick([4, 4]), 0)
        self.assertEqual(g.draw(0, 0), [])


if __name__ == '__main__':
    unittest.main()
