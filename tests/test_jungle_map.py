"""树精丛林地图，原版植物判定、生成参数与公共场景回放。"""
from collections import Counter
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from test_sky_dragon import ROOT, scene
from audit_skycastle_expellers import load_inputs, registry
from dungeon_object_audit import original


class JungleMap(unittest.TestCase):
    """使用同版 EXE 执行关键入口，并从 PVF 独立列出迷宫和特殊物件。"""

    @classmethod
    def setUpClass(cls):
        """合并指定、任务和付票模式房，保持每张 MAP 的独立物件行。"""
        example = ROOT / "target/debug/examples/dungeon_object_audit.exe"
        cls.pvf, census = load_inputs(example if example.exists() else None)
        cls.layout = census["dungeons"]["22"]
        ids = set(cls.layout["rooms"] + cls.layout["specified"] + cls.layout["seals"])
        cls.maps = {i: census["maps"][str(i)] for i in sorted(ids)}

    def test_rooms(self):
        """两处领主位置，两个任务的相同替换图，四处指定坐标和封印门。"""
        self.assertFalse(self.layout["errors"])
        self.assertEqual((self.layout["mazes"], self.layout["layouts"]), (1, 2))
        self.assertEqual(self.layout["specified"], [3216, 3229, 3230, 3235, 3236, 3250])
        self.assertEqual(set(self.maps), set(range(3201, 3253)) | {3255, 60009})
        self.assertEqual(self.layout["seals"], [60009])
        for file in ("3-3(1)", "3-4"):
            data = self.pvf.read(f"quest/epic/{file}.qst").split(b"[appear map]")[1]
            self.assertEqual(list(map(int, data.split()[:4])), [22, -1, 3255, 100])
        dgn = b" ".join(self.pvf.read(registry(self.pvf, "dungeon")[22]).split())
        self.assertIn(b"[minimum required level] 28 [basis level] 31", dgn)
        self.assertIn(b"[champion] 8 16 24 32 [pathgate object] 431 432 439 433 434 440 435 436 437 438", dgn)
        self.assertIn(b"[size] 4 7 [greed] `BMJE JHHM DNNG AKKA JHHM DNNG BGDE`", dgn)
        self.assertIn(b"[start map] 1 3 2 3 [/start map] [boss map] 3 0 0 6 [/boss map]", dgn)
        self.assertIn(b"[seal door map index] 60009 [seal door pos] 3 4 [hit count] 50 50 50 50", dgn)
        self.assertIn(b"[event monster] 3 9000 61727 1 300 80 1", dgn)
        self.assertIn(b"[event monster2] 2 10000 61459 1 300 1 1", dgn)
        self.assertIn(b"[special passive object item] 0 -1 5 1068 1000 1069 1500 1070 500 1071 500 1072 3000 "
                      b"1 -1 0 2 32 0 3 31 0 4 -1 1 6013 5000 [/special passive object item]", dgn)
        self.assertEqual(Counter(row[0] for m in self.maps.values() for row in m["regular"]),
                         {324: 66, 325: 690, 326: 54, 327: 54, 328: 54, 329: 54, 330: 108, 771: 30, 772: 27,
                          773: 24, 1006: 64, 1007: 173, 1023: 64})

    def test_bindings(self):
        """特殊行的参数是候选，分别检查物品、怪物、陷阱及封印行。"""
        rows = [r for m in self.maps.values() for r in m["special"]]
        self.assertEqual(Counter(r["index"] for r in rows), {300: 33, 773: 153, 800: 14, 30518: 1})
        entries = [c["Entry"] for r in rows for c in r["contents"] if "Entry" in c]
        self.assertEqual(Counter(c["kind"] for c in entries), {"[monster]": 26, "[item]": 92, "[trap]": 66})
        self.assertEqual(Counter(c["parameters"][0] for c in entries if c["kind"] == "[item]"),
                         {0: 28, 1: 28, 2: 1, 3: 2, 4: 33})
        self.assertEqual(Counter(tuple(c["parameters"]) for c in entries if c["kind"] == "[monster]"),
                         {(500, 31, 2, 5, -1): 19, (50000, 31, 3, 10, -1): 5, (50000, 30, 3, 10, -1): 2})
        self.assertEqual(Counter(c["parameters"][0] for c in entries if c["kind"] == "[trap]"),
                         {2001: 7, 2010: 3, 2011: 4, 2111: 3, 2210: 6, 2211: 6, 2301: 1, 2310: 2, 2311: 1,
                          2401: 3, 2411: 2, 2412: 1, 2501: 1, 2511: 5, 2512: 2, 2601: 1, 2611: 5, 48020: 7, 48021: 6})
        self.assertEqual(self.maps[60009]["special"], [{
            "index": 30518, "position": [848, 259, 0],
            "contents": [{"HellParty": [[i, 20, 1] for i in (141, 4, 57, 146, 147, 148, 143, 145)]}],
        }])

    def test_factory(self):
        """从 610710 重建工厂表和虚函数，检查生成与接受端都采用的原始数字槽。"""
        allocation, describe, word = original()
        paths = registry(self.pvf, "passiveobject")
        for i, cls, table, slot, pc, data in (
            (1006, "CNHallucinationFlower", 0xda1ed4, 0x194, 0x62cd00, b"0 3000 20 200 200"),
            (1007, "CNHallucinationFlower", 0xda1ed4, 0x238, 0x62ce30, b"1 3000 20 200 200"),
            (1023, "CNEntangleVineTrigger", 0xda4064, 0x194, 0x627fb0, b"2000 7"),
            (1030, "CNEntangleVine", 0xda43fc, 0x268, 0x627a80, b"4"),
            (261, "CNMineTrap", 0xd9efdc, 0x194, 0x62d800, b"10 300 2000 1 40003 3 3 5001 5002 5003 5004 50001"),
            (48021, "CNDangerousGas", 0xd51c6c, 0x268, 0x6b7250, b"40 0 0"),
            (40006, "CNEarthFire", 0xd52734, 0x194, 0x6b7910, b"40 42 324 2000 3000"),
            (1070, "CNFireExplosion", 0xd50344, 0x268, 0x6b86d0, None),
        ):
            name, _, vt = describe(allocation[i])
            self.assertEqual((name, vt, word(vt + slot)), (cls, table, pc), i)
            if data:
                doc = b" ".join(self.pvf.read(paths[i]).split())
                self.assertIn(b"[int data] " + data + b" [/int data]", doc, i)

    def test_native_flower(self):
        """62C7A0 和 62C940 原指令。记录高度、方向、附加字节、随机偏移和控制权。"""
        m, obj, _, calls, stub = scene()
        vt, params, buf = 0xda1ed4, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(obj + 0x208, params)
        m.write(params, 0, 3000, 20, 200, 200)
        m.write(0xfc5cac, 256, buf, 0)
        stub(m.read(vt + 0xf0), 0, 86)
        create = m.read(vt + 0x2cc)
        stub(create, 13)
        m.call(0x62c7a0, obj)
        self.assertEqual(calls[-1], (create, 48021, 10, 0, 0, 70, 1, 86, 4, 0, 0, 0, 0, 0))
        for control, rand in ((0, 0), (1, 0), (1, 2)):
            m.cpu.mem_write(0x4a8e70, bytes([0xb8, control, 0, 0, 0, 0xc3]))
            m.cpu.mem_write(0x92b830, bytes([0xb8, rand, 0, 0, 0, 0xc3]))
            m.cpu.ctl_flush_tb()
            calls.clear()
            m.call(0x62c940, obj)
            if not control:
                self.assertFalse(calls)
                continue
            self.assertEqual(calls[0], (create, 1070, 200, 0, 0, 0, 0, 0, 4, 0, 2, buf, 0, 0))
            self.assertEqual(bytes(m.cpu.mem_read(buf, 2)), b"\xc8\x00")
            self.assertEqual(calls[1:], [(create, 40006, 20, 0, 0, (rand-35) & 0xffffffff,
                                          (rand-15) & 0xffffffff, 0, 4, 0, 0, 0, 0, 0)] * (1 + rand))

    def test_native_flower_hit(self):
        """62CC70 实际读取攻击物的 +1A8 和元素集合。隔离音效、控制查询和状态提交。"""
        for table, element, control, retiring, expected in (
            (0xD50344, 0, 1, 0, 6), (0xD52734, 0, 1, 0, 6),
            (0xD50344, 1, 1, 0, 5), (0xD50344, 0, 0, 0, None),
            (0xD52734, 0, 1, 1, None),
        ):
            m, obj, _, calls, stub = scene()
            vt, child, head, node = 0xDA1ED4, 0x2020000, 0x2030000, 0x2030100
            m.write(obj, vt)
            m.write(obj + 0x1BC, retiring)
            m.write(child, table)
            # 43E3B0 返回 +234，472480 遍历 +40 的有序集合，936650 读取对应的元素位。
            m.write(child + 0x234 + 0x40, head, 1)
            m.write(head, node, node, node, 0, 0x101)
            m.write(node, head, head, head, element, 1)
            sound, state = m.read(vt + 0x118), m.read(vt + 0x2A0)
            stub(sound, 4)
            stub(0x4A8E70, 0, control)
            stub(state, 5)
            stub(0x4AC520, 3)
            m.call(m.read(vt + 0x274), obj, child, 0, 0)
            self.assertEqual(calls[0][0], sound)
            self.assertEqual(calls[-1], (0x4AC520, child, 0, 0))
            self.assertEqual([c[1] for c in calls if c[0] == state],
                             [] if expected is None else [expected])

    def test_native_fire_motion(self):
        """6B8B18 按 15h 前两个字节将每个 PTL 三轴的两组参数乘以百分比，重力不变。"""
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_EIP, UC_X86_REG_ESP)
        m, obj, _, _, _ = scene()
        emitters = (0x2020000, 0x2021000)
        m.write(obj + 0x880, 0x2030000, 0x2030008)
        m.write(0x2030000, *emitters)
        for percent in (100, 150, 200):
            for emitter in emitters:
                m.write(emitter, 0xD1BD24)
                m.write(emitter + 0x20 + 0x12, *range(-5, 7))
                m.write(emitter + 0x20 + 0x48, -50)
            for reg, value in ((UC_X86_REG_ESP, m.stack - 0x80), (UC_X86_REG_EBP, m.stack),
                               (UC_X86_REG_EBX, obj), (UC_X86_REG_EAX, percent)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x6B8B18, 0x6B8BDD, count=2000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x6B8BDD)
            for emitter in emitters:
                raw = m.cpu.mem_read(emitter + 0x20 + 0x12, 48)
                self.assertEqual(struct.unpack("<12i", raw), tuple(int(v * percent / 100) for v in range(-5, 7)))
                self.assertEqual(m.read(emitter + 0x20 + 0x48), 0xFFFFFFCE)

    def test_native_scan(self):
        """执行 62CA60，用替身目标分别验证左右、伪装、范围边界和严格超过三秒。"""
        m, obj, _, calls, stub = scene()
        vt, other, actor, world, vector = 0xda1ed4, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(obj, vt)
        m.write(obj + 0xd4, world)
        m.write(obj + 0x7f4, 2)
        m.write(obj + 0x87c, 3000)
        m.write(world + 0x90, vector, vector + 4)
        m.write(vector, actor)
        m.write(actor, other)
        for i, n, r in [(0x2c, 1, 1), (0x400, 0, 0), (0x51c, 0, 0)]:
            m.write(other + i, 0x2060000 + i)
            stub(0x2060000 + i, n, r)
        stub(0x4fb700, 1, 1)
        stub(0x4f8df0)
        stub(0x4a8e70, 0, 1)
        stub(m.read(vt + 0x98), 0, 400)
        stub(m.read(vt + 0x9c), 0, 200)
        state = m.read(vt + 0x2a0)
        stub(state, 5)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("8b01 c3"))
        m.write(other + 0x98, 0x2060098, 0x20600b0)
        for right, x, y, t, hidden, expected in (
            (1, 600, 260, 3000, 0, False), (1, 600, 260, 3001, 0, True),
            (1, 399, 200, 3001, 0, False), (1, 601, 200, 3001, 0, False),
            (0, 200, 140, 3001, 0, True), (0, 200, 139, 3001, 0, False),
            (0, 199, 200, 3001, 0, False), (0, 401, 200, 3001, 0, False),
            (0, 200, 200, 3001, 1, False),
        ):
            for pc, value in ((m.read(vt + 0xcc), right), (0x2060098, x), (0x20600b0, y), (0x206051c, hidden)):
                m.cpu.mem_write(pc, b"\xb8" + value.to_bytes(4, "little") + b"\xc3")
            m.cpu.ctl_flush_tb()
            m.write(obj + 0x50, t)
            m.write(obj + 0x884, 0)
            calls.clear()
            m.call(0x62ca60, obj)
            self.assertEqual((state, 3, 0, 0, 0, 0) in calls, expected, (right, x, y, hidden))

    def test_native_vine_fire(self):
        """627570 只接受 472480 成功的攻击，并写回伤害百分比 100。"""
        m, obj, _, _, stub = scene()
        vt, source, attack, out = 0xda4064, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(source, vt)
        stub(m.read(vt + 0x1a8), 1, attack)
        for fire in (0, 1):
            m.write(out, 53)
            m.cpu.mem_write(0x472480, bytes([0xb8, fire, 0, 0, 0, 0xc3]))
            m.cpu.ctl_flush_tb()
            result = m.call(m.read(vt + 0x32c), obj, out, source)
            self.assertEqual((result, m.read(out)), (0, 100) if fire else (3, 53))

    def test_native_mine(self):
        """62D800 在控制端验证启动门槛，保留原虚表分派和 +894 的严格边界。"""
        m, obj, _, calls, stub = scene()
        vt, world, vector, actor, other, motions, excluded = 0xd9efdc, *range(0x2020000, 0x2080000, 0x10000)
        m.write(obj, vt)
        m.write(obj + 0x894, 2000)
        m.write(obj + 0xf4, motions)
        m.write(obj + 0xd4, world)
        m.write(obj + 0x87c, excluded)
        m.write(excluded + 4, 0x2090000)
        m.write(world + 0x90, vector, vector + 4)
        m.write(vector, actor)
        m.write(actor, other)
        m.write(actor + 0x1d8, 50001)
        m.write(other + 0x2c, 0x2090100)
        m.write(other + 0x208, 0x2090200, 0x2090300)
        m.write(other + 0xa0, 0x2090400)
        stub(0x4aae90)
        stub(m.read(vt + 0x100), 0, 0x20a0000)
        stub(m.read(vt + 0x78), 0, 0x20b0000)
        stub(0x2090100, 1, 1)
        stub(0x4a8e70, 0, 1)
        state = m.read(vt + 0x2a0)
        stub(state, 5)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("8b01 c3"))
        for t, skip, width, depth, z, overlaps, trigger in (
            (1999, 0, 24, 20, 0, 1, False), (2000, 1, 24, 20, 0, 1, False),
            (2000, 0, 0, 0, 0, 1, False), (2000, 0, 24, 20, 1, 1, False),
            (2000, 0, 24, 20, 0, 0, False), (2000, 0, 0, 20, 0, 1, True),
            (2000, 0, 24, 0, 0, 1, True),
        ):
            m.write(obj + 0x50, t)
            for pc, value, count in ((0x2090000, skip, 1), (0x2090200, width, 0), (0x2090300, depth, 0),
                                     (0x2090400, z, 0), (m.read(vt + 0x254), overlaps, 1)):
                m.cpu.mem_write(pc, bytes([0xb8, value, 0, 0, 0, 0xc2, 4 * count, 0]))
            m.cpu.ctl_flush_tb()
            calls.clear()
            m.call(m.read(vt + 0x194), obj)
            self.assertEqual((state, 3, 0, 3, 0, 0) in calls, trigger)

    def test_plant_owner(self):
        """在实际虚表上执行 501600，经 +198 还原 MAP 父物件。既有玩家归属和 FFFF 都不能被发包席位替代。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_ESI

        for child, plant in ((0xD50344, 0xDA1ED4), (0xD52734, 0xDA1ED4), (0xD52734, 0xDA4064)):
            m = PassiveActionMachine()
            target, parent = m.obj + 0x10000, m.obj + 0x18000
            m.write(target, 0xDF48A4)
            m.write(parent, plant)
            m.write(m.obj, child)
            m.write(m.obj + 0x528, parent)
            m.stub(0x402180, 0, result=0)
            m.cpu.reg_write(UC_X86_REG_ESI, target)
            m.run(0x4C1650, 0x4C165A)
            self.assertEqual(m.read(target + 0x22D8), 0xFFFF)
            for previous in (0xFFFF, 11):
                m.write(target + 0x22D8, previous)
                m.call(0x501600, target, m.obj)
                self.assertEqual(m.read(target + 0x2434), parent)
                self.assertEqual(m.read(target + 0x22D8), previous)

    def test_plant_friend(self):
        """执行 4FEDBC…4FEE44 的同队分支。只隔离受保护整数读和 4FB700 返回，两层来源均走同版虚表。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_ESP

        m = PassiveActionMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        m.stub(0x4FB700, 1, result=0)
        child = m.obj
        parent, other, flower = child + 0x10000, child + 0x18000, child + 0x1C000
        m.write(parent, 0xDF48A4)
        m.write(other, 0xDF48A4)
        m.write(flower, 0xDA1ED4)
        m.write(flower + 0x528, parent)
        for table in (0xD52734, 0xD50344):
            m.write(child, table)
            m.write(child + 0x528, flower)
            for friend, victim in ((0, other), (1, parent), (1, other)):
                m.write(child + 0x258, 0, 0, friend, 0, 1)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESI, child)
                m.cpu.reg_write(UC_X86_REG_EDI, victim)
                m.run(0x4FEDBC, 0x4FEE44 if friend and victim == other else 0x4FEE9A)

    def test_plant_death(self):
        """真实 13h 点火生成伤害源，客户端 42 交给频道服，返回的 38 再进入客户端，检查开门和换房。"""
        common = ["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                  "test", "--locked", "--offline", "-p"]
        client = common + ["dnf-client", "--lib", "jungle_plant_device_death"]
        server = common + ["dnf-server", "--bin", "dnf-server", "jungle_plant_device_gate"]
        with tempfile.TemporaryDirectory() as directory:
            env = dict(os.environ, DNF_JUNGLE_TEST_DIR=directory)
            subprocess.run(client, cwd=ROOT, env=env, check=True)
            for device in (1006, 1007, 1023):
                raw = (Path(directory) / f"{device}.42").read_bytes()
                uid, killer, count, x, y = struct.unpack("<HH16xBHH4x", raw)
                self.assertEqual((killer, count), (0xFFFF, 0))
                self.assertGreaterEqual(uid, 10000)
                self.assertTrue(x > 0 and y > 0)
            subprocess.run(server, cwd=ROOT, env=env, check=True)
            for device in (1006, 1007, 1023):
                self.assertTrue((Path(directory) / f"{device}.38").is_file())
            subprocess.run(client, cwd=ROOT, env=env, check=True)

    def test_game(self):
        """同一份 PVF 直接推进物件世界，验证无复制后继与控制端交接。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-game", "--lib",
                        "--", "passive_object::breakable::plants::tests::", "jungle_plants::"],
                       cwd=ROOT, check=True)

    def test_client(self):
        """逐图离屏渲染，双端回放开花、吐气、藤蔓与 3216 连锁，并验证 MAP 机关的高度和同队过滤。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-client", "--lib",
                        "dungeon::jungle_map_test::"], cwd=ROOT, check=True)

    def test_server(self):
        """真实建房逻辑使用 DGN 的五组道具参数，通知 29 逐项回绑。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-server", "--bin",
                        "dnf-server", "jungle_bound_objects"], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
