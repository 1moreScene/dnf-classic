"""山脊和利库天井的场地机关、领主动作与控制端回放。"""
import subprocess
import unittest
from pathlib import Path

from reference_passive_action import PassiveActionMachine
from unicorn.x86_const import UC_X86_REG_EAX

ROOT = Path(__file__).resolve().parents[1]


class Ridge(unittest.TestCase):
    """以本地固定版本 EXE 的工厂、虚表和原比较指令为依据。"""

    def test_factory(self):
        """8107 走普通对象，两个管理者共用一个构造入口，48049 使用专用落雪类。"""
        for index, entry in [(8107, 0x610BEA), (48046, 0x6191FB), (48047, 0x6191FB),
                             (48049, 0x6191C1), (48012, 0x618CCE)]:
            m = PassiveActionMachine()
            self.assertEqual(m.factory(index), entry)
        self.assertEqual(m.read(0xD4CB04 + 0x248), 0x4FED50)
        self.assertEqual(m.read(0xD916C4 + 0x194), 0x6BCCC0)
        self.assertEqual(m.read(0xE43BBC + 0x60C), 0x861F50)
        self.assertEqual(m.read(0xE43BBC + 0x194), 0x862630)
        self.assertEqual(m.read(0xE43BBC + 0x238), 0x863DB0)

    def test_manager(self):
        """执行原管理者更新到 6BCAC0 边界。概率、时间、战斗标志和计数独立检查。"""
        for now, roll, emitted, scene, expected in [
            (1000, 0, 0, 1, False), (1001, 299, 99, 1, True),
            (1001, 300, 0, 1, False), (1001, 0, 100, 1, False),
            (1001, 0, 0, 0, False), (1001, 0, 0, 2, False),
        ]:
            m = PassiveActionMachine()
            m.write(m.obj, 0xD916C4)
            m.write(m.obj + 0xD4, m.custom)
            m.write(m.obj + 0x87C, emitted, 0)
            m.stub(m.read(0xD916C4 + 0x1D8), 1, 1, result={0: 1000, 1: 300, 2: 100})
            m.stub(0xBC3B90, 0, result=now)
            m.stub(0x92B830, 0, result=roll)
            m.stub(0x402180, 0, result=scene)
            m.stub(0x6BCAC0, 0)
            m.call(0x6BCCC0, m.obj)
            self.assertEqual(any(pc == 0x6BCAC0 for pc, _, _ in m.log), expected)
            self.assertEqual(m.read(m.obj + 0x880), now if now > 1000 else 0)

    def test_labina(self):
        """执行原 +60C 的模式四。隔离基础策略、状态查询和传输，保留两次状态门及控制席检查。"""
        for roll, state, controller, expected in [
            (9, 0, 1, True), (10, 0, 1, False), (9, 21, 1, False),
            (9, 3, 1, False), (9, 0, 0, False),
        ]:
            m = PassiveActionMachine()
            table = 0xE43BBC
            m.write(m.obj, table)
            m.write(m.obj + 0x22DC, 4)
            m.write(m.obj + 0x2430, m.custom)
            m.stub(0x50B180, 0)
            m.stub(m.read(table + 0x23C), 0, result=state)
            m.stub(m.read(table + 0x1D8), 1, 1, result={7: 10})
            m.stub(0x92B830, 0, result=roll)
            m.stub(0x4A8E70, 0, result=controller)
            request = m.read(table + 0x2A0)
            submit = m.read(table + 0x2A4)
            m.stub(request, 5, 5)
            m.stub(submit, 0)
            m.call(0x861F50, m.obj)
            self.assertEqual([args for pc, _, args in m.log if pc in (request, submit)],
                             [[21, 0, 0, 0, 0], []] if expected else [])

    def test_bones(self):
        """6C90D0 按构造参数循环，核对 4FAA40 的十四个栈参数、控制权与 +170 的顺序。"""
        for z, controller, accepted in [(499, 1, False), (500, 0, False), (500, 1, True)]:
            table = 0xD95F04
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x87C, 2, 0)
            m.write(m.obj + 0x1BC, 0)
            m.stub(0x4AAE90, 0)
            m.stub(0x4A8E70, 0, result=controller)
            m.stub(0x92B830, 0, result=123)
            for offset, count, result in [
                (0xA0, 0, z), (0x1D8, 1, {0: 500, 1: 200}), (0x98, 0, 444), (0x9C, 0, 300),
                (0xB8, 3, 1), (0xCC, 0, 1), (0x2D0, 14, 1), (0x170, 1, 1),
            ]:
                m.stub(m.read(table + offset), count, count, result=result)
            m.call(m.read(table + 0x194), m.obj)
            one = [316, 322, 623, 316, 322, 30418, 0, 0, 1, 80, 1, 0, 0, 0]
            self.assertEqual([args for pc, _, args in m.log if pc in (0x4FAA40, 0x4ABA40)],
                             [one, one, [0]] if accepted else [])

    def test_looger_mode(self):
        """8651DB、865335 按原状态零、随机前界和时钟后界选择 21 的参数一。"""
        for now, roll, state, expected in [
            (5000, 1, 0, False), (5001, 1, 0, True),
            (5001, 2, 0, False), (5001, 1, 8, False), (5001, 1, 21, False),
        ]:
            table = 0xE442BC
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x22DC, 4)
            m.write(m.obj + 0x2430, m.custom)
            m.stub(0x50B180, 0)
            m.stub(m.read(table + 0x23C), 0, result=state)
            m.stub(m.read(table + 0x1D8), 1, 1, result={5: 500, 6: 0, 7: 2, 8: 5000})
            m.stub(0x92B830, 0, result=roll)
            m.stub(0xBC3B90, 0, result=now)
            m.stub(0x4A8E70, 0, result=1)
            m.stub(0x407070, 1, 1)
            m.stub(0x557BF0, 0)
            m.stub(0x864760, 0)
            m.stub(m.read(table + 0x118), 4, 4)
            request = m.read(table + 0x2A0)
            m.stub(request, 5, 5)
            m.stub(m.read(table + 0x2A4), 0)
            m.call(0x865130, m.obj)
            self.assertEqual([args[0] for pc, _, args in m.log if pc == request],
                             [21] if expected else [])
            self.assertEqual(m.read(m.obj + 0x309C), int(expected))

    def test_elite(self):
        """受体的 +274 看直接来源的 +1C0、反击锁、状态与随机值，普通受击仍调用基类。"""
        table = 0xE449BC
        for ranged, lock, state, roll, controller, set_target in [
            (1, 0, 0, 19, 1, True), (1, 0, 0, 19, 0, True),
            (1, 0, 0, 20, 1, False), (0, 0, 0, 19, 1, False),
            (1, 1, 0, 19, 1, False), (1, 0, 14, 19, 1, False),
        ]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x3084, 20, 0, lock)
            m.write(m.custom, 0xD4CB04)
            m.stub(m.read(0xD4CB04 + 0x1C0), 0, result=ranged)
            m.stub(m.read(table + 0x23C), 0, result=state)
            m.stub(m.read(table + 0x5D8), 0, result=m.slots)
            m.stub(0x92B830, 0, result=roll)
            m.stub(0x4A8E70, 0, result=controller)
            m.stub(0x407070, 1, 1)
            m.stub(0x557BF0, 0)
            m.stub(0x50A220, 3, 3)
            request = m.read(table + 0x2A0)
            m.stub(request, 5, 5)
            m.stub(m.read(table + 0x2A4), 0)
            m.call(m.read(table + 0x274), m.obj, m.custom, 0, 1)
            self.assertEqual(m.read(m.slots + 0x14), m.custom if set_target else 0)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == request],
                             [8] if controller and set_target else [])
            self.assertEqual(m.log[-1][0], 0x50A220)

    def test_beasts(self):
        """E7C6CC+0C 只检查类别数组中是否含一及自身排除位。"""
        for categories, expected in [([], 0), ([0], 0), ([1], 1), ([18, 1], 1)]:
            m = PassiveActionMachine()
            m.write(m.obj - 0x6C, m.obj)
            m.write(m.obj + 0x4C4, 0)
            m.write(m.custom + 0x1F8, m.slots, m.slots + len(categories) * 4)
            if categories:
                m.write(m.slots, *categories)
            m.call(m.read(0xE7C6CC + 0x0C), m.obj, m.custom)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX) & 255, expected)

    def test_shavante(self):
        """8636D0 给同队沙凡特的反击标志只在投射物、非攻击、未死亡且抽中时置一。"""
        table = 0xE442BC
        for roll, ranged, state, dead, order in [
            (9, 1, 0, 0, 1), (10, 1, 0, 0, 0), (9, 1, 8, 0, 0),
            (9, 1, 0, 1, 0), (9, 0, 0, 0, 0),
        ]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x3084, m.slots)
            m.write(m.obj + 0x3128, 0, 10)
            m.write(m.custom, 0xD4CB04)
            m.write(m.slots, 0xE426D4)
            m.stub(0x8631D0, 1, 1)
            m.stub(0x50A220, 3, 3)
            m.stub(0x92B830, 0, result=roll)
            m.stub(m.read(0xD4CB04 + 0x1C0), 0, result=ranged)
            m.stub(m.read(0xE426D4 + 0x400), 0, result=dead)
            m.stub(m.read(table + 0x23C), 0, result=state)
            m.stub(m.read(table + 8), 2, result=51)
            m.call(m.read(table + 0x274), m.obj, m.custom, 0, 1)
            self.assertEqual(m.read(m.obj + 0x3128), order * 256 + int(ranged and state != 8))
            self.assertEqual(m.log[0][0], 0x8631D0)
            self.assertEqual(m.log[-1][0], 0x50A220)

    def test_bash_emre(self):
        """43E640 保留真实整数表读取，862AA0 仅首次累计五号攻击、选择台词七。"""
        m = PassiveActionMachine()
        table = 0xE457BC
        m.write(m.obj, table)
        m.write(m.obj + 0x208, m.slots, m.slots)
        read = m.read(table + 0x1D8)
        m.write(m.slots, 5, 2000, 500, 40, 20, 40, 300, 50, 30)
        self.assertEqual([m.call(read, m.obj, i) for i in range(5)], [0] * 5)
        table = 0xE450BC
        m.write(m.obj, table)
        m.write(m.obj + 0x208, m.slots, m.slots + 9 * 4)
        self.assertEqual(m.call(read, m.obj, 8), 30)
        self.assertEqual(m.call(read, m.obj, 9), 0)
        m.write(m.obj + 0x2610, m.custom)
        speak = m.read(table + 0x56C)
        m.stub(0x509FB0, 3, 3)
        m.stub(0x46F2F0, 1, 1)
        m.stub(speak, 2, 2)
        for flag in (1, 0):
            m.call(m.read(table + 0x678), m.obj, m.slots, 1, flag)
            self.assertEqual(m.read(m.obj + 0x30D4) & 255, 1)
        self.assertEqual([ecx for pc, ecx, _ in m.log if pc == 0x46F2F0], [m.custom + 0x1E8])
        self.assertEqual([a for pc, _, a in m.log if pc == speak], [[24, 7]])
        self.assertEqual([a[2] for pc, _, a in m.log if pc == 0x509FB0], [1, 0])

    def test_jump(self):
        """867120 在水平和纵深方向任一不为四且状态零、控制席抽中时才进入六。"""
        for table in [0xE43BBC, 0xE450BC]:
            self.assertEqual(PassiveActionMachine().read(table + 0x6B8), 0x867120)
            for x, y, draw, control, state, expected in [
                (1, 4, 39, 1, 0, True), (4, 2, 39, 1, 0, True), (4, 4, 0, 1, 0, False),
                (1, 4, 40, 1, 0, False), (1, 4, 0, 0, 0, False), (1, 4, 0, 1, 8, False),
            ]:
                m = PassiveActionMachine()
                m.write(m.obj, table)
                m.write(m.obj + 0x3070, 40)
                m.stub(0x501C80, 0)
                m.stub(0x4A8E70, 0, result=control)
                m.stub(0x92B830, 0, result=draw)
                m.stub(0x407070, 1, 1)
                m.stub(0x557BF0, 0)
                for off, value in [(0x23C, state), (0xE8, x), (0xEC, y)]:
                    m.stub(m.read(table + off), 0, result=value)
                request = m.read(table + 0x2A0)
                m.stub(request, 5, 5)
                m.call(0x867120, m.obj)
                self.assertEqual([a[0] for pc, _, a in m.log if pc == request],
                                 [6] if expected else [])
                if expected:
                    self.assertEqual([m.read(m.obj + off) for off in (0x3078, 0x307C)], [x, y])
                    self.assertEqual(sum(pc == 0x407070 for pc, _, _ in m.log), 3)

    def test_looger_23(self):
        """主动注入 23，由 865490 进入 862C20，检查槽十九对次数和重试的双重用途。"""
        table = 0xE442BC
        for controller, free, tries, count in [(0, 1, 0, 0), (1, 1, 2, 2), (1, 0, 6, 2)]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0xD4, m.custom)
            m.write(m.custom + 0x114, m.slots)
            m.write(m.slots + 0x40, m.slots)
            m.write(m.slots + 0x218, m.slots, m.slots + 36)
            m.stub(0x4A8E70, 0, result=controller)
            m.stub(0x438A80, 0, result=1)
            m.stub(0x43A220, 0, result=0)
            m.stub(m.read(table + 0x1D8), 1, 1, result={19: 2})
            m.stub(0x92B830, 0, result=259)
            m.stub(m.read(table + 0xCC), 0, result=1)
            test, submit = m.read(table + 0xB8), m.read(table + 0x2D0)
            m.stub(test, 3, 3, result=free)
            m.stub(submit, 14, 14)
            m.stub(0x402180, 0)
            m.stub(0xBC3B90, 0, result=1234)
            m.stub(0xAD9BC0, 1, 1)
            m.stub(0x867540, 4, 4)
            m.stub(m.read(table + 0x4B0), 6, 6)
            m.stub(m.read(table + 0x4BC), 6, 6)
            m.stub(m.read(table + 0x56C), 2, 2)
            m.stub(m.read(table + 0x3B0), 1, 1, result=m.action)
            m.stub(m.read(table + 0xFC), 1, 1)
            m.call(m.read(table + 0x238), m.obj, 23, 0, 0, 0)
            self.assertEqual(m.read(m.obj + 0x30A8), 1234)
            self.assertEqual([a for pc, _, a in m.log if pc == m.read(table + 0x56C)], [[24, 6]])
            self.assertEqual([a for pc, _, a in m.log if pc == m.read(table + 0x3B0)], [[0]])
            self.assertEqual([a for pc, _, a in m.log if pc == 0xAD9BC0], [[1]])
            self.assertEqual(m.log[-1][0], 0x867540)
            self.assertEqual([a for pc, _, a in m.log if pc == test], [[35, 19, 0]] * tries)
            self.assertEqual([a for pc, _, a in m.log if pc == submit],
                             [[35, 19, 559, 35, 19, 30418, 0, 0, 1, 80, 1, 0, 0, 0]] * count)

    def test_elite_trace(self):
        """原 +18C 调用 5052D0 后，AD8760 接收同一主体的五次坐标和颜色。"""
        for table in [0xE449BC, 0xE450BC, 0xE457BC]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x3094, m.slots)
            m.write(m.obj + 0x30CC, 5)
            m.write(m.slots, m.slots + 20, m.slots + 100)
            for i in range(1, 6):
                m.write(m.slots + i * 20, m.slots + (i + 1) % 6 * 20, m.slots + (i - 1) * 20,
                        i * 10, i * 20, i * 30)
            m.stub(0x5052D0, 4, 4)
            m.stub(0x402180, 0, result=3)
            m.stub(m.read(table + 0x23C), 0, result=8)
            m.stub(m.read(table + 0x100), 0, result=m.custom)
            m.stub(m.read(table + 0x51C), 0)
            m.stub(m.read(table + 0x28), 0, result=m.custom)
            m.stub(0x51BE10, 2, 2)
            m.stub(0x51BE50, 4, 4)
            m.stub(0xAD8760, 10, 10)
            self.assertEqual(m.read(table + 0x18C), 0x861310)
            m.call(0x861310, m.obj, 0, 0, 0, 0)
            self.assertEqual(m.log[0][0], 0x5052D0)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == 0x51BE10],
                             [10, 20, 30, 40, 50])
            self.assertEqual([a[:2] for pc, _, a in m.log if pc == 0x51BE50],
                             [[20 * n, 30 * n] for n in range(1, 6)])
            self.assertEqual([(obj, a[7] >> 24) for pc, obj, a in m.log if pc == 0xAD8760],
                             [(m.custom, a) for a in [150, 120, 90, 60, 30]])

    def test_elite_counter_lock(self):
        """反击后直接转攻击一要保持 +308C，只有零、三、四解除。"""
        for state in [0, 3, 4, 5, 6, 8]:
            m = PassiveActionMachine()
            m.write(m.obj, 0xE449BC)
            m.write(m.obj + 0x308C, 1)
            m.stub(0x402180, 0, result=1)
            m.stub(0x867540, 4)
            m.call(0x861240, m.obj, state, 0, 0, 0)
            self.assertEqual(m.read(m.obj + 0x308C) & 255, int(state not in (0, 3, 4)))

    def test_red_overlay(self):
        """862470 与 862540 的 AD8760 仅在严格超过一秒、状态匹配且为前层时叠画。"""
        for table, state, slot, now, back, yes in [
            (0xE43BBC, 21, 3, 1003, 0, False), (0xE43BBC, 21, 3, 1004, 0, True),
            (0xE43BBC, 21, 3, 1004, 1, False), (0xE43BBC, 8, 3, 1004, 0, False),
            (0xE442BC, 8, 3, 1004, 0, True), (0xE442BC, 8, 5, 1006, 0, False),
            (0xE442BC, 21, 3, 1004, 0, True), (0xE442BC, 23, 3, 1004, 0, False),
        ]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.stub(0x5052D0, 4, 4)
            m.stub(0x402180, 0, result=slot)
            m.stub(0xBC3B90, 0, result=now)
            m.stub(m.read(table + 0x23C), 0, result=state)
            m.stub(m.read(table + 0x100), 0, result=m.custom)
            m.stub(0x92B830, 0, result=7)
            m.stub(0xAD8760, 10, 10)
            m.call(m.read(table + 0x18C), m.obj, back, 100, 200, 1)
            self.assertEqual([a[1:] for pc, _, a in m.log if pc == 0xAD8760],
                             [[103, 203, 1, 2, 1, 0xFF0000FF, 0xC8FFFFFF, 0, 0]] if yes else [])

    def test_rooms(self):
        """同一 PVF 进实际 MAP，双席测试角色受击、领主动作、预警和雪块递减。"""
        for package, filters in [
            ("dnf-game", ["ridge_test::", "ridge_snow_limits", "snow_warning", "get_up_dispatch"]),
            ("dnf-client", ["breakable_test::ridge::", "last_actions_catapults",
                            "last_actions_boss_devices", "removal_gate_map"]),
        ]:
            subprocess.run(["cargo", "test", "--locked", "--offline", "-p", package, "--lib",
                            "--", *filters, "--test-threads=2", "--nocapture"],
                           cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
