"""神殿外围 CNStarFish 与牺牲召出的 CNStarFishRukuku。隔离执行本地原版，另验 Rust 战斗。"""
import struct
import subprocess
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch
from test_sky_dragon import scene


def starfish():
    """取工厂最终虚表。来源、ATK、随机数和坐标是用例私有的可控输入。"""
    m, obj, _, calls, stub = scene()
    vt = 0xE1EFE4
    m.write(obj, vt)
    m.write(0x2020000, vt)
    stub(m.read(vt + 0x1A8), 0, 0x2030000)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
    m.cpu.mem_write(0x92B830, bytes.fromhex('a1 00000602 c3'))
    return m, obj, vt, calls, stub


class TempleStarfish(unittest.TestCase):
    """抽样仅隔离场景查询，保留原分支、比较、浮点运算和参数读取。"""

    def test_factory(self):
        """两个类共用更新、换状态与 AI，工厂并未将 252 分派到王的派生类。"""
        image = Constructors()
        for index, name, ctor, vt in [
            (250, 'CNStarFish', '7b94c0', 'e1efe4'),
            (252, 'CNStarFishRukuku', '7b95f0', 'e1f6ec'),
        ]:
            self.assertEqual(dispatch(image, index),
                             [name, ctor, vt, '82faa0', '8308b0', '82cd70'])

    def test_percent(self):
        """+32C 在公共判定非三且没有 [blood] 时乘单精度常量，执行原 C5C294 截断。"""
        for response in (0, 3):
            m, obj, vt, _, stub = starfish()
            stub(0x5067A0, 2, response)
            for blood in (0, 1):
                m.write(0x203017C, blood)
                m.write(0x2040000, 100)
                result = m.call(m.read(vt + 0x32C), obj, 0x2040000, 0x2020000)
                self.assertEqual(result, response)
                self.assertEqual(m.read(0x2040000), 100 if blood or response == 3 else 69)

    def test_mode(self):
        """+60C 先调父类，再按 +22DC 当前模式和 +2430 目标进入 +6DC 或 +618。"""
        m, obj, vt, calls, stub = starfish()
        init, change = m.read(vt + 0x6DC), m.read(vt + 0x618)
        stub(0x50B180)
        stub(init)
        stub(change, 1)
        for mode, actor, expected in [
            (0, 1, [(init,)]), (4, 0, [(change, 13)]), (4, 1, []),
            (13, 1, [(change, 4)]), (14, 1, [(change, 4)]), (15, 1, [(change, 4)]),
            (13, 0, []), (12, 1, []),
        ]:
            calls.clear()
            m.write(obj + 0x22DC, mode)
            m.write(obj + 0x2430, actor)
            m.call(m.read(vt + 0x60C), obj)
            self.assertEqual(calls, [(0x50B180,), *expected])

    def test_reflection(self):
        """+6E8 物理、控制席、状态八、槽一、当前主体等于 ETC 二才允许反射。"""
        m, obj, vt, calls, stub = starfish()
        m.cpu.mem_write(0x4A8E70, bytes.fromhex('a1 04000602 c3'))
        m.cpu.mem_write(m.read(vt + 0x100), bytes.fromhex('a1 08000602 c3'))
        stub(m.read(vt + 0x3B0), 1, 0x2070000)
        for draw, owner, kind, state, slot, motion, expected in [
            (29, 1, 0, 8, 1, 0x2070000, 1), (30, 1, 0, 8, 1, 0x2070000, 0),
            (0, 0, 0, 8, 1, 0x2070000, 0), (0, 1, 1, 8, 1, 0x2070000, 0),
            (0, 1, 0, 8, 0, 0x2070000, 0), (0, 1, 0, 8, 1, 0x2070004, 0),
            (0, 1, 0, 17, 1, 0x2070000, 0),
        ]:
            m.write(0x2060000, draw, owner, motion)
            m.write(0x2030018, kind)
            m.write(obj + 0x1E20, state)
            m.write(obj + 0x20DC, slot)
            result = m.call(m.read(vt + 0x6E8), obj, 0x2020000)
            self.assertEqual(result & 255, expected)
        self.assertIn((m.read(vt + 0x3B0), 2), calls)

    def test_head_and_blind(self):
        """82D440 校验六职业头部位置与朝向，82CD00 确认受体固定时怪物不安装异常。"""
        m, obj, vt, calls, stub = starfish()
        m.write(obj + 0x3010, 0x2020000)
        stub(m.read(vt + 0x2C), 1, 1)
        stub(m.read(vt + 0x5D4), 0, 0x2040000)
        m.cpu.mem_write(m.read(vt + 0xCC), bytes.fromhex('a1 04000402 c3'))
        for address, value in [(0x98, 300), (0x9C, 180), (0xA0, 0)]:
            stub(m.read(vt + address), 0, value)
        m.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
        for job, (dx, dz) in enumerate([(5, 75), (20, 70), (7, 100), (10, 70), (10, 70), (7, 75)]):
            for facing in (0, 1):
                m.write(0x2040000, job, facing)
                m.call(0x82D440, obj, 0x2050000, 0x2050004, 0x2050008)
                xyz = struct.unpack('<fff', m.cpu.mem_read(0x2050000, 12))
                self.assertEqual(xyz, (300 + (-dx if facing else dx), 181, dz))
        stub(0x4C4000, 7)
        for state in (8, 17, 18):
            calls.clear()
            m.write(obj + 0x1E20, state)
            m.call(m.read(vt + 0x42C), obj, *range(7))
            self.assertEqual(bool(calls), state != 17)

    def test_division(self):
        """隔离 +274 外部调用。保留来源 [blood]、剩余 HP、未分裂标志、概率及请求参数。"""
        m, obj, vt, calls, stub = starfish()
        m.write(obj, 0xE1F6EC)
        m.write(obj + 0x1D8, 252)
        m.write(0x2030018, 1)
        stub(0x4A8E70, 0, 1)
        m.write(obj + 0x3008, 0x2050000)
        m.write(0x2050004, 0x2050010)
        stub(0x2050010, 2)
        stub(0x50A220, 3)
        m.cpu.mem_write(m.read(vt + 0x240), bytes.fromhex('a1 04000602 c3'))
        # RTTI 边界只为 FE941C 返回成功，不放行王的 FE9460。
        m.cpu.mem_write(0xC5BA03, bytes.fromhex('31c0 817c2410 1c94fe00 0f94c0 c3'))
        stub(0x82DF70, 4)
        stub(m.read(vt + 0x118), 4)
        for draw, blood, hp, uid, stuck, expected in [
            (1, 1, 100, 65535, 0, True), (2, 1, 100, 65535, 0, False),
            (0, 1, 100, 65535, 1, True), (0, 0, 100, 65535, 0, False),
            (0, 1, 0, 65535, 0, False), (0, 1, 100, 123, 0, False),
        ]:
            calls.clear()
            m.write(0x2060000, draw, hp)
            m.write(0x203017C, blood)
            m.write(obj + 0x302C, uid)
            m.call(m.read(vt + 0x274), obj, 0x2020000, 0, stuck)
            self.assertEqual((0x82DF70, 1, 1, 252, 0xFFFFFFFF) in calls, expected)
            self.assertEqual((m.read(vt + 0x118), 0xE78F4C, 0xFFFFFFFF, 0, 0) in calls, not stuck)

    def test_sacrifice(self):
        """执行 260 的 +6F0 和 +5F8。前者只进入 5 [5]，后者每次 +2DC 仅提交一只。"""
        m, obj, _, calls, stub = scene()
        vt = 0xE2131C
        m.write(obj, vt)
        stub(0x4A8E70, 0, 1)
        stub(m.read(vt + 0x100), 0, 0x2020000)
        stub(m.read(vt + 0x118), 4)
        stub(m.read(vt + 0x238), 4)
        m.write(0x20200F8, 2)
        m.write(0x2020168, 0x20)
        m.call(m.read(vt + 0x5F8), obj)
        self.assertEqual(calls, [(0x4A8E70,)])
        m.call(m.read(vt + 0x6F0), obj)
        change, state, vector, a, b = calls[-1]
        self.assertEqual((change, state, m.read(m.read(vector + 4)), a, b), (0x834AA0, 5, 5, 1, 1))
        self.assertEqual(m.read(obj + 0x300D) & 255, 1)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x92B830, bytes.fromhex('a1 00000602 c3'))
        m.write(0x2030000, 30)
        stub(m.read(vt + 0x368), 1, 0x2030000)
        for slot, value in [(0xCC, 1), (0x98, 300), (0x9C, 180), (0xA0, 0), (0x1D0, 101)]:
            stub(m.read(vt + slot), 0, value)
        stub(m.read(vt + 0x2DC), 16)
        for draw, count, index, x, y, data in [
            (0, 2, 250, 280, 170, [100, 0, 50, 0, 40, 0, 1, 3]),
            (199, 3, 252, 319, 189, [43, 1, 149, 0, 59, 0, 0, 2]),
        ]:
            m.write(0x2060000, draw)
            calls.clear()
            m.call(m.read(vt + 0x5F8), obj)
            requests = [c for c in calls if c[0] == 0x4FAB70]
            self.assertEqual(len(requests), count)
            for call in requests:
                self.assertEqual(call[1:9], (index, 101, 30, x, y, 20, 1, 1))
                self.assertEqual(call[10:], (8, 65535, 0, 0, 0, 0, 0))
                self.assertEqual(list(m.cpu.mem_read(call[9], 8)), data)

    def test_runtime(self):
        """执行实际 MAP、ANI、ATK、角色拘束、命中、反射、分裂及其组队回放。"""
        subprocess.run([
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0', 'test',
            '--locked', '--offline', '-p', 'dnf-game', '--lib', '--',
            'temple_starfish', 'monster_attack_sync', 'underfoot_young_spider', 'native_behavior_reflection',
            'breakable_vehicle_zealot',
        ], cwd=ROOT, check=True)

    def test_sacrifice_death(self):
        """频道仅在真实牺牲模板仍存活时接受没有角色归属的击杀通知。"""
        subprocess.run([
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0', 'test',
            '--locked', '--offline', '-p', 'dnf-server', '--', 'temple_starfish_sacrifice_death',
        ], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
