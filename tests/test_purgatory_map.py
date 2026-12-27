"""炼狱普通、任务、领主和封印 MAP，隔离执行 Citris-60 的落石入口和后继回调。"""
from collections import Counter
import os
import struct
import subprocess
import unittest

from test_sky_dragon import ROOT, scene
from audit_skycastle_expellers import load_inputs, registry
from dungeon_object_audit import original


class PurgatoryMap(unittest.TestCase):
    """使用同版工厂、DGN 和实际 MAP 目录核对每个普通行和特殊候选。"""

    def test_rooms(self):
        """两个入口与领主位、任务替换、封印位置和两种事件分别由 DGN 与 QST 决定。"""
        example = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "debug/examples/dungeon_object_audit"
        if os.name == "nt":
            example = example.with_suffix(".exe")
        pvf, census = load_inputs(example if example.exists() else None)
        layout = census["dungeons"]["23"]
        self.assertFalse(layout["errors"])
        self.assertEqual((layout["mazes"], layout["layouts"]), (1, 2))
        self.assertEqual(layout["specified"], [3416, 3418, 3420, 3422])
        self.assertEqual(layout["seals"], [60010])
        ids = set(layout["rooms"] + layout["specified"] + layout["seals"])
        self.assertEqual(ids, set(range(3401, 3426)) | {60010})
        for file in ("3-5", "3-4(1)"):
            data = pvf.read(f"quest/epic/{file}.qst").split(b"[appear map]")[1]
            self.assertEqual(list(map(int, data.split()[:4])), [23, -1, 3425, 100])
        dgn = b" ".join(pvf.read(registry(pvf, "dungeon")[23]).split())
        self.assertIn(b"[minimum required level] 29 [basis level] 32", dgn)
        self.assertIn(b"[champion] 8 16 24 32 [pathgate object] 431 432 439 433 434 440 435 436 437 438", dgn)
        self.assertIn(b"[size] 5 6 [greed] `JMBMA KLFGA CDMAA AADMI AJFOK ADEDG`", dgn)
        self.assertIn(b"[start map] 2 2 2 3 [/start map] [boss map] 0 2 4 3 [/boss map]", dgn)
        self.assertIn(b"[special passive object item] 0 -1 5 1068 1000 1069 1500 1070 500 1071 500 1072 3000 "
                      b"1 -1 0 2 32 0 [/special passive object item]", dgn)
        self.assertIn(b"[seal door map index] 60010 [seal door pos] 0 0 [hit count] 50 50 50 50", dgn)
        self.assertIn(b"[event monster] 2 10000 61727 1 300 80 1", dgn)
        self.assertIn(b"[event monster2] 2 9000 61459 1 300 1 1", dgn)
        maps = {i: census["maps"][str(i)] for i in ids}
        self.assertEqual(Counter(row[0] for m in maps.values() for row in m["regular"]),
                         {331: 26, 332: 114, 333: 26, 334: 26, 335: 26, 336: 26, 337: 52,
                          1023: 42, 1028: 64, 300: 8, 774: 17, 775: 51})
        self.assertEqual({i for i, m in maps.items() if any(o[0] == 1028 for o in m["regular"])},
                         {3404, 3408, 3410, 3412, 3414, 3417, 3420, 3423})
        rows = [r for m in maps.values() for r in m["special"]]
        self.assertEqual(Counter(r["index"] for r in rows), {300: 22, 774: 1, 775: 55, 800: 14, 30518: 1})
        entries = [c["Entry"] for r in rows for c in r["contents"] if "Entry" in c]
        self.assertEqual(Counter(c["kind"] for c in entries), {"[monster]": 13, "[item]": 40, "[trap]": 32})
        self.assertEqual(Counter(c["parameters"][0] for c in entries if c["kind"] == "[item]"), {0: 15, 1: 19, 2: 6})
        self.assertEqual(Counter(c["parameters"][0] for c in entries if c["kind"] == "[monster]"),
                         {602: 6, 252: 6, 200: 1})
        self.assertEqual(Counter(c["parameters"][0] for c in entries if c["kind"] == "[trap]"),
                         {2000: 2, 2010: 3, 2011: 1, 2100: 1, 2200: 1, 2210: 6, 2211: 3,
                          2510: 1, 2511: 1, 2601: 1, 2610: 2, 48019: 4, 48022: 6})
        self.assertEqual(maps[60010]["special"], [{
            "index": 30518, "position": [558, 261, 0],
            "contents": [{"HellParty": [[i, 20, 1] for i in (141, 4, 57, 146, 147, 148, 143, 145)]}],
        }])
        paths = registry(pvf, "passiveobject")
        for index, ints in [(1028, b"30"), (1029, b"200 180 150 120 100 0 0 0")]:
            obj = b" ".join(pvf.read(paths[index]).split())
            self.assertIn(b"[int data] " + ints + b" [/int data]", obj)

    def test_factory(self):
        """610710 的登记表、RTTI 与同版原型的碰撞资格、命中和移除槽。"""
        allocation, describe, word = original()
        for i, name, table, slot, pc in (
            (1028, "CNDroppingRockTrigger", 0xda5d5c, 0x194, 0x6267a0),
            (1028, "CNDroppingRockTrigger", 0xda5d5c, 0x268, 0x6268a0),
            (1029, "CNDroppingRock", 0xda60f4, 0x268, 0x626920),
            (1029, "CNDroppingRock", 0xda60f4, 0x168, 0x626550),
        ):
            cls, _, vt = describe(allocation[i])
            self.assertEqual((cls, vt, word(vt + slot), word(vt + 0x248)), (name, table, pc, 0x4fed50))

    def test_trigger(self):
        """626520 和 6268A0 的队伍与双时钟、严格小于 30、共享位和一次性震屏声音。"""
        vt, ints, world = 0xda5d5c, 0x2020000, 0x2030000
        for sample in (29, 30):
            m, obj, _, calls, stub = scene()
            m.write(obj, vt)
            m.write(obj + 0x208, ints)
            m.write(ints, 30)
            stub(0xbc3b90, 0, 5000)
            stub(m.read(vt + 0x1cc), 1)
            m.call(0x626520, obj)
            self.assertEqual(calls[-1], (m.read(vt + 0x1cc), 100))
            self.assertEqual((m.read(obj + 0x87c), m.read(obj + 0x880)), (5000, 5000))
            stub(0x93f9d0, 2, sample)
            stub(m.read(vt + 0x60), 0, world)
            stub(0x548e20, 2)
            sound = m.read(vt + 0x118)
            stub(sound, 4)
            m.write(obj + 0x87c, 0)
            calls.clear()
            m.call(0x6268a0, obj, 0, 0, 0)
            m.call(0x6268a0, obj, 0, 0, 1)
            self.assertEqual(calls.count((0x93f9d0, 0x9350, 100)), 1 if sample < 30 else 2)
            self.assertEqual(m.read(0x10dd19c) & 255, int(sample < 30))
            self.assertEqual(m.read(obj + 0x87c), 5000 if sample < 30 else 0)
            self.assertEqual(calls.count((0x548e20, 4, 2000)), int(sample < 30))
            self.assertEqual(calls.count((sound, 0xdb91b0, 0xffffffff, 0, 0)), int(sample < 30))

    def test_seed(self):
        """在 944608 的真实接收分派中直接装入 6268A0，保留 93F9D0 与 92B830 原指令。"""
        from reference_hit_receive_exe import OriginalHitReceive
        m = OriginalHitReceive()
        obj = m.objects[3]
        vt = m.read_i(obj)
        m.write_i(vt + 0x268, 0x6268a0)
        m.write_i(obj + 0x208, 0x20b9000)
        m.write_i(0x20b9000, 30)
        m.write_i(0x108c6e8, m.network)
        m.write_i(vt + 0x60, m.code + 0x7800)
        m.cpu.mem_write(m.code + 0x7800, b"\xb8" + struct.pack("<I", 0x20b9000) + b"\xc3")
        m.write_i(vt + 0x118, m.code + 0x7810)
        m.cpu.mem_write(m.code + 0x7810, b"\xc2\x10\x00")
        m.cpu.mem_write(0xbc3b90, b"\xb8\x01\x02\x00\x00\xc3")
        m.cpu.mem_write(0x548e20, b"\xc2\x08\x00")
        for sample, seed, roll in [(1, 24898, 16), (3, 74674, 68), (7, 174226, 19)]:
            m.write_i(obj + 0x87c, 0)
            m.write_i(0x10dd19c, 0)
            packet = dict(attacker=[33, 9], target=[0x111, 10], random_seed=sample, stuck=False,
                          contact_x_bits=struct.unpack("<I", struct.pack("<f", 458.))[0],
                          contact_remaining=[273, 0, 1, 1, 1])
            result = m.run(dict(packet=packet, present=[True, True], owners=[3, 4],
                                target_active=True, character=None, deltas=[0]*6))
            self.assertEqual(result["seed"], seed)
            self.assertEqual(m.call(0x93f9d0, [0x9350, 100], receiver=m.network), roll)
            self.assertEqual(m.read_i(0x10dd19c), int(roll < 30))
            self.assertEqual(m.read_i(obj + 0x87c), 513 if roll < 30 else 0)

    def test_animation_and_particle(self):
        """626BA0 设置运动块与粒子开关，626550 只在自身注销时播放声音。"""
        for variant in (3, 4, 7):
            m, obj, _, calls, stub = scene()
            vt, ptl, template = 0xda60f4, 0x2020000, 0x2030000
            ani, velocity, table = 0x2040000, 0x2050000, 0x2060000
            m.write(obj, vt)
            m.write(obj + 0x7a0, ptl)
            m.write(ptl, table)
            m.write(table, 0x2061000)
            m.write(obj + 0xc8, velocity)
            m.write(template + 0x28, 0x2070000)
            stub(0x2061000, 1)
            stub(0x401e80, 0, ani)
            stub(m.read(vt + 0x35c), 0, template)
            stub(0xb30c10, 2, 0x2071000)
            stub(0xade260, 1, ani)
            stub(m.read(vt + 0xfc), 1)
            m.call(0x626ba0, obj, variant)
            self.assertEqual((m.read(obj + 0x87c), m.read(obj + 0xec)), (variant, ani))
            self.assertEqual(m.read(velocity + 0x2c), -1200 & 0xffffffff)
            self.assertEqual(m.read(obj + 0x7a0), ptl if variant < 4 else 0)
            self.assertEqual(calls.count((0x2061000, 1)), int(variant >= 4))
            stub(0x4ada00, 1)
            sound = m.read(vt + 0x118)
            stub(sound, 4)
            calls.clear()
            m.call(0x626550, obj, ani)
            m.call(0x626550, obj, obj)
            self.assertEqual(calls, [(0x4ada00, ani), (0x4ada00, obj), (sound, 0xdb918c, 0xffffffff, 0, 0)])

    def test_tick(self):
        """6267A0 的两秒是上限，未置位时超过三秒才重置攻击对象集合。"""
        for latch, elapsed, control, removed, expected in (
            (1, 1, 1, 0, "spawn"), (1, 2000, 1, 0, "spawn"), (1, 2001, 1, 0, ""),
            (1, 10, 0, 0, ""), (1, 10, 1, 1, ""), (0, 3000, 1, 0, ""), (0, 3001, 0, 0, "reset"),
        ):
            m, obj, _, calls, stub = scene()
            vt = 0xda5d5c
            m.write(obj, vt)
            m.write(obj + 0x87c, 100, 100)
            m.write(obj + 0x1bc, removed)
            m.write(0x10dd19c, latch)
            stub(0x4aae90)
            stub(0xbc3b90, 0, 100 + elapsed)
            stub(0x4a8e70, 0, control)
            stub(0x626600)
            destroy, reset = m.read(vt + 0x170), m.read(vt + 0x1ac)
            stub(destroy, 1)
            stub(reset)
            m.call(0x6267a0, obj)
            self.assertEqual(calls.count((0x626600,)), int(expected == "spawn"))
            self.assertEqual(calls.count((destroy, 0)), int(expected == "spawn"))
            self.assertEqual(calls.count((reset,)), int(expected == "reset"))
            self.assertEqual(m.read(obj + 0x880), 100 + (elapsed if expected == "reset" else 0))
            self.assertEqual(m.read(0x10dd19c) & 255, latch and expected != "spawn")

    def test_rocks(self):
        """626600 实际遍历 36 字节图块。隔离地图通行与创建边界，记录每次坐标、方向和预警参数。"""
        for value, passable in ((0, 1), (4, 1), (5, 1), (223, 1), (2, 0)):
            m, obj, _, calls, stub = scene()
            vt, world, room, level, base = 0xda5d5c, 0x2020000, 0x2030000, 0x2040000, 0x2050000
            m.write(obj, vt)
            m.write(world + 0x114, room)
            m.write(room + 0x40, level)
            m.write(level + 0x218, base, base + 5 * 36)
            stub(m.read(vt + 0x60), 0, world)
            query = m.read(vt + 0xb8)
            stub(query, 3, passable)
            stub(0x92b830, 0, value)
            stub(0x4fa3a0, 12)
            m.cpu.mem_write(0x4fa3a0, b"\xc3")
            m.call(0x626600, obj)
            expected = []
            for tile in range(1, 4):
                x, y, z = tile * 224 + value % 224, 100 + value % 200, 500 + value % 200
                for _ in range(1 + value % 3):
                    expected.append((query, x, y, 0))
                    if not passable:
                        continue
                    if value % 8 < 5:
                        expected.append((0x4fa3a0, obj, 48012, 1, x, y, 0, 0, 0, 0, 0, 0, 0))
                    expected.append((0x4fa3a0, obj, 1029, value % 8, x, y, z, value % 2, 0, 0, 0, 0, 0))
            self.assertEqual([c for c in calls if c[0] in (query, 0x4fa3a0)], expected)

    def test_attack(self):
        """626920 写入同一份 ATK 并调用 4AA6D0。分别核对角色、怪物种类和队伍。"""
        for variant, monster, kind, team, damage in (
            (0, 0, 0, 1, 200), (4, 0, 0, 1, 100), (5, 0, 0, 1, 0), (1, 1, 0, 0, 180),
            (1, 1, 0, 1, 18), (3, 1, 4, 1, 12), (2, 1, 5, 1, 15),
            *((0, 1, k, 1, 0) for k in (1, 2, 3, 6, 7, 8)),
        ):
            m, obj, _, calls, stub = scene()
            vt, ints, atk, bank, buf = 0xda60f4, 0x2020000, 0x2030000, 0x2040000, 0x2050000
            target, table = 0x2060000, 0x2070000
            m.write(obj, vt)
            m.write(obj + 0x208, ints)
            m.write(obj + 0x87c, variant)
            m.write(ints, 200, 180, 150, 120, 100, 0, 0, 0)
            m.write(0x1298bc8, bank, 0)
            m.write(bank + 0x44, buf, buf + 4)
            m.write(atk, atk, 0)
            m.write(atk + 0xec, 7)
            m.write(target, table)
            m.write(target + 0x2268, kind)
            m.write(table + 0x2c, 0x2071000)
            m.write(table + 0x1d0, 0x2072000)
            stub(0x2071000, 1, monster)
            stub(0x2072000, 0, team)
            stub(m.read(vt + 0x1a8), 0, atk)
            stub(0x4aa6d0, 3)
            m.call(0x626920, obj, target, 0, 0)
            self.assertEqual(calls[-1], (0x4aa6d0, target, 0, 0))
            self.assertEqual(m.read(atk + 0xec), 7 if damage else 0)
            self.assertEqual(struct.unpack("<f", struct.pack("<I", m.read(buf) ^ buf))[0], damage)

    def test_game(self):
        """运行实际对象时钟与双席发包，并回归共用静止创建的植物。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-game", "--lib",
                        "--", "dropping_rock::tests::", "breakable::plants::tests::"], cwd=ROOT, check=True)

    def test_client(self):
        """逐图离屏绘制，验证真实角色碰撞、房主发包、观察端回放与重复拒收。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "--config", "profile.dev.package.dnf-client.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-client", "--lib",
                        "purgatory_map_test::"], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
