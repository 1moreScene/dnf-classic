"""神殿外围的地图、特殊物件、CNGravityChangeBack 原指令与客户端离屏回放。"""
from collections import Counter
import math
import re
import struct
import subprocess
import unittest

from test_sky_dragon import ROOT, scene
from audit_skycastle_expellers import load_inputs, registry
from dungeon_object_audit import original


class TempleMap(unittest.TestCase):
    """基于同一版 PVF 和 EXE，分别核对脚本范围、派生类、时钟及实际绘制。"""

    @classmethod
    def setUpClass(cls):
        """三种领主位置去重，另保留任务、明确指定和付票封印图。"""
        example = ROOT / "target/debug/examples/dungeon_object_audit.exe"
        cls.pvf, census = load_inputs(example if example.exists() else None)
        cls.layout = census["dungeons"]["21"]
        ids = set(cls.layout["rooms"] + cls.layout["specified"] + cls.layout["seals"])
        cls.maps = {i: census["maps"][str(i)] for i in sorted(ids)}

    def test_rooms(self):
        """3007 没有可匹配的未指定 C 格。3025 只在任务 23 的 [appear map] 声明中挂接。"""
        self.assertFalse(self.layout["errors"])
        self.assertEqual((self.layout["mazes"], self.layout["layouts"]), (1, 3))
        self.assertEqual(self.layout["specified"], [3006, 3016, 3019, 3020, 3021])
        self.assertEqual(self.layout["seals"], [60008])
        self.assertEqual(self.layout["gates"], list(range(431, 441)))
        self.assertEqual(set(self.maps), (set(range(3001, 3026)) - {3007}) | {60008})
        quest = self.pvf.read("quest/epic/3-2.qst").split(b"[appear map]")[1].split()[:4]
        self.assertEqual(list(map(int, quest)), [21, -1, 3025, 100])
        source = b" ".join(self.pvf.read(registry(self.pvf, "dungeon")[21]).split())
        self.assertIn(b"[minimum required level] 27 [basis level] 30", source)
        self.assertIn(b"[champion] 6 12 18 24 [pathgate object] 431 432 439 433 434 440 435 436 437 438", source)
        self.assertIn(b"[start map] 0 0 0 2 [/start map]", source)
        self.assertIn(b"[boss map] 2 0 5 2 5 0 [/boss map]", source)
        self.assertIn(b"[special passive object item] 0 -1 5 1068 1000 1069 1500 1070 500 1071 500 1072 3000", source)
        self.assertIn(b"[seal door map index] 60008 [seal door pos] 4 2 [hit count] 50 50 50 50", source)
        self.assertIn(b"[event monster] 2 8000 61727 1 300 80 1", source)
        self.assertIn(b"[event monster2] 2 6000 61459 1 300 1 1", source)
        regular = Counter(r[0] for m in self.maps.values() for r in m["regular"])
        self.assertEqual(regular, {317: 10, 318: 84, 319: 25, 320: 25, 321: 25, 322: 25,
                                   323: 50, 770: 25, 771: 32})
        for index, room in self.maps.items():
            self.assertEqual([r[3] for r in room["regular"] if r[0] == 323], [120, -980], index)

    def test_bindings(self):
        """物品行、箱内怪、精灵与带警告的攻击使用各自参数，不把候选数视作实际出现数。"""
        rows = [r for m in self.maps.values() for r in m["special"]]
        self.assertEqual(Counter(r["index"] for r in rows), {300: 18, 771: 13, 800: 1, 30518: 1})
        self.assertEqual(sum(any(c.get("Entry", {}).get("kind") == "[trap]" for c in r["contents"])
                             for r in rows), 10)
        entries = [c["Entry"] for r in rows for c in r["contents"] if "Entry" in c]
        self.assertEqual(Counter(c["kind"] for c in entries), {"[monster]": 7, "[item]": 16, "[trap]": 31})
        self.assertEqual(Counter(tuple(c["parameters"]) for c in entries if c["kind"] == "[item]"),
                         {(0, 1, -1, -1, -1): 15, (0, 2, -1, -1, -1): 1})
        self.assertEqual(Counter(tuple(c["parameters"]) for c in entries if c["kind"] == "[monster]"),
                         {(250, 30, 3, 5, -1): 1, (250, 30, 4, 5, -1): 1, (250, 30, 1, 500, -1): 1,
                          (260, 30, 2, 5, -1): 2, (260, 30, 1, 5, -1): 2})
        self.assertEqual(Counter(tuple(c["parameters"][:2]) for c in entries if c["kind"] == "[trap]"),
                         {(48003, 6): 9, (40002, 320): 8, (2200, 1): 7, (2210, 1): 2,
                          (2010, 1): 1, (2011, 1): 1, (2211, 1): 1, (2310, 1): 1, (2410, 1): 1})
        self.assertEqual(self.maps[60008]["special"], [{
            "index": 30518, "position": [1035, 285, 0],
            "contents": [{"HellParty": [[i, 20, 1] for i in (141, 4, 57, 146, 147, 148, 143, 145)]}],
        }])

    def test_factory(self):
        """重新分派 610710，核实共用构造范围，保留毒气和火焰各自的 +268 消费者。"""
        allocation, describe, word = original()
        paths = registry(self.pvf, "passiveobject")
        for i, width in ((317, b"178 70"), (318, b"75 30")):
            doc = b" ".join(self.pvf.read(paths[i]).split())
            self.assertEqual(describe(allocation[i])[0], "CNRDPooledPassiveObject")
            self.assertIn(b"[width] " + width, doc)
            self.assertIn(b"[pass type] `[do not pass]`", doc)
        for i, hp in ((300, 300), (770, 500), (771, 1), (800, 1)):
            doc = b" ".join(self.pvf.read(paths[i]).split())
            self.assertEqual(describe(allocation[i])[0], "CNMapObject")
            self.assertIn(b"[int data] 1 1 1 0 0 0 %d [/int data]" % hp, doc)
        self.assertEqual(describe(allocation[30518])[0], "CNSealedGateOfHellDungeon")
        expected = {base + i for base in (319, 326, 333, 702, 709, 716) for i in range(5)}
        self.assertEqual({i for i, ctor in allocation.items() if ctor == "0x60f980"}, expected)
        for index in expected:
            name, _, table = describe(allocation[index])
            self.assertEqual((name, table, word(table + 0x14), word(table + 0x104)),
                             ("CNGravityChangeBack", 0xdb58fc, 0x61d8c0, 0x4a8c30))
        for i, table, callback in ((48003, 0xd51c6c, 0x6b7250), (40002, 0xd50344, 0x6b86d0)):
            self.assertEqual(describe(allocation[i])[2], table)
            self.assertEqual([word(table + offset) for offset in (0x248, 0x24c, 0x268)],
                             [0x4fed50, 0x4fb7f0, callback])

    def test_native_clouds(self):
        """隔离执行 61D850、61D8C0 与 61D7C0。替换时钟和坐标存储，记录每次 +104 调用。"""
        m, obj, _, calls, stub = scene()
        table = 0xdb58fc
        world, area, stage, params, motions, columns = range(0x2020000, 0x2080000, 0x10000)
        m.write(obj, table)
        m.write(obj + 0xd4, world)
        m.write(world + 0x114, area)
        m.write(area + 0x40, stage)
        m.write(obj + 0x208, params)
        m.write(obj + 0xec, 1)
        m.write(motions, *range(2, 12))
        # BD3000…BD3044 以双精度角步长计算再存单精度。保留实际 BD2E80 的取模和加载。
        m.write(0x1291b00, 0x2080000)
        angle = struct.unpack("<d", m.cpu.mem_read(0xd49950, 8))[0]
        m.cpu.mem_write(0x2080000, struct.pack("<360f", *(math.cos(i * angle) for i in range(360))))
        for address in (0x4abd50, 0x408480, 0x408490):
            stub(address)
        stub(0x4a8c30, 10)
        stub(0x4084a0, 0, 120)
        stub(0x4a5d00, 3)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("8b01 c3"))
        definitions = registry(self.pvf, "passiveobject")
        for i in range(319, 324):
            doc = self.pvf.read(definitions[i])
            step, height = map(int, re.search(rb"\[int data\]\s*(\d+)\s*(\d+)", doc).groups())
            count = doc.lower().count(b".ani") - 1
            m.write(params, step, height)
            m.write(obj + 0xf4, motions, motions + 4 * count)
            for width in range(6, 10):
                m.write(stage + 0x218, columns, columns + 36 * width)
                calls.clear()
                m.call(0x61d780, obj)
                m.call(0x61d850, obj)
                self.assertEqual(m.read(obj + 0x884), height)
                self.assertEqual([(c[1], c[2], c[3]) for c in calls],
                                 [(j, j + 1, 0) for j in range(1, count + 1)])
                for t, sky, cloud in [(0, 451, 2400), (625, 451, 2396), (2500, 443, 2356),
                                      (4999, 451, 2400), (7500, 435, 2314), (17500, 419, 2230),
                                      (22500, 419, 2230), (40000, 451, 2400)]:
                    calls.clear()
                    m.write(obj + 0x80, t)
                    m.call(m.read(table + 0x14), obj)
                    copies = [(j, j + 1, x) for x in range(step, width * 224 + 2 * step, step)
                              for j in range(count + 1)]
                    self.assertEqual([(c[1], c[2], c[3]) for c in calls if c[0] == 0x4a8c30],
                                     copies if t == 0 else [])
                    self.assertEqual(calls[-1], (0x4a5d00, 0, 0, 120 + (sky if i == 319 else cloud)))

    def test_client(self):
        """从真实入口构造房间，比较离屏合成、破坏物件与箱中怪释放。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-client", "--lib",
                        "dungeon::temple_map_test::"], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
