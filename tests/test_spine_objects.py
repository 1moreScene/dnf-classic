"""脊椎两图的 MAP 放置、原 EXE 主虚表、触发器边界、重力状态和双端回放。"""
from collections import Counter
import hashlib
import json
import subprocess
import unittest

from test_sky_dragon import ROOT, scene
from audit_skycastle_expellers import load_inputs, registry
from dungeon_object_audit import original


class SpineMap(unittest.TestCase):
    """迷宫、指定房和封印各按 MAP 去重，内容候选单列。"""

    @classmethod
    def setUpClass(cls):
        """复用完整 MAP 解析器，核对同版原档和实际安装的地图。"""
        example = ROOT / "target/debug/examples/dungeon_object_audit"
        cls.pvf, census = load_inputs(example if example.is_file() else None)
        cls.maps = {}
        for i in (25, 26):
            layout = census["dungeons"][str(i)]
            ids = set(layout["rooms"] + layout["specified"] + layout["seals"])
            cls.maps[i] = {k: census["maps"][str(k)] for k in ids}

    def check_map(self, index, maps, normal, special, traps):
        """逐个核对普通行、特殊行和每条陷阱候选，排除普通行与回退行混用。"""
        rows = self.maps[index]
        self.assertEqual(set(rows), maps)
        self.assertEqual(Counter(o[0] for m in rows.values() for o in m["regular"]), normal)
        self.assertEqual(Counter(o["index"] for m in rows.values() for o in m["special"]), special)
        entries = (v["Entry"] for m in rows.values() for o in m["special"]
                   for v in o["contents"] if "Entry" in v)
        self.assertEqual(Counter(e["parameters"][0] for e in entries if e["kind"] == "[trap]"), traps)

    def test_first_spine(self):
        """3805 的双向触发器属于普通行，3818 至 3820 的同号行属于特殊行。"""
        self.check_map(25, set(range(3801, 3822)) - {3802} | {60012},
                       {707: 19, 708: 44, 709: 21, 710: 21, 711: 21, 712: 21, 713: 42,
                        778: 6, 779: 10, 1024: 34, 1032: 2},
                       {300: 29, 779: 56, 800: 15, 1027: 6, 1032: 6, 30518: 1},
                       {1025: 13, 1072: 6, 2000: 1, 2001: 2, 2010: 2, 2011: 1, 2101: 1, 2110: 1, 2111: 1,
                        2200: 5, 2201: 5, 2210: 5, 2211: 7, 2311: 4, 2401: 2, 2511: 7, 2512: 1, 2601: 1,
                        2611: 6, 2612: 1, 48003: 4, 48020: 8})
        self.assertEqual([o for o in self.maps[25][3805]["regular"] if o[0] == 1032],
                         [[1032, 347, 303, 0], [1032, 1242, 214, 0]])
        for k in (3818, 3819, 3820):
            self.assertEqual(Counter(o["index"] for o in self.maps[25][k]["special"]
                                     if o["index"] in (1027, 1032)), {1027: 2, 1032: 2})

    def test_second_spine(self):
        """两处重力机关与钟、卵、封印和容器候选。"""
        self.check_map(26, set(range(4001, 4039)) - {4036} | {60013},
                       {300: 29, 319: 7, 320: 7, 321: 7, 322: 7, 323: 14, 714: 30, 715: 255, 716: 31,
                        717: 31, 718: 31, 719: 31, 720: 62, 770: 36, 771: 53, 1024: 67, 1027: 12},
                       {300: 35, 771: 8, 773: 8, 775: 2, 777: 10, 1026: 12, 30518: 1},
                       {1025: 18, 1072: 2, 2000: 4, 2001: 1, 2010: 1, 2100: 2, 2101: 1,
                        2110: 2, 2200: 1, 2210: 4, 2211: 1, 2601: 5, 48003: 8, 48021: 8})
        self.assertEqual(Counter(k for k, m in self.maps[26].items()
                                 for o in m["regular"] if o[0] == 1027), {4009: 7, 4019: 5})
        for k in (4009, 4019):
            self.assertEqual(sum(o[0] == 1024 for o in self.maps[26][k]["regular"]), 3)

    def test_script_and_assets(self):
        """按脚本核对首槽、攻击、附层和需要的五个原版声音标签。"""
        paths = registry(self.pvf, "passiveobject")
        for i, params in [(1027, b"600 1000 12000 8000 50"), (1032, b"50 1025"), (1072, b"1")]:
            self.assertIn(b"[int data] " + params + b" [/int data]", b" ".join(self.pvf.read(paths[i]).split()))
        self.assertNotIn(b"[int data]", self.pvf.read(paths[1025]))
        for i in (1025, 1072):
            self.assertIn(b"Animation/SweepingLegOfLotusParticle.ani", self.pvf.read(paths[i]))
            self.assertIn(b"AttackInfo/SweepinLegOfLotus.atk", self.pvf.read(paths[i]))
        tags = set()
        samples = set()
        for group in ("devices", "spine-lotus"):
            manifest = json.loads((ROOT / f"dnf-client/{group}-audio.json").read_bytes())
            tags.update(manifest["tags"])
            for package in manifest["packages"]:
                data = (ROOT / "dnf-client" / package["path"]).read_bytes()
                self.assertEqual(hashlib.sha256(data).hexdigest(), package["sha256"])
                samples.update(path.split("/")[-1] for path in package["entries"])
        self.assertFalse({"LOTUS_SWEEP_LOOP", "BEHEMOTH_CRY", "BEHEMOTH_SCREAM", "ZOOM_UP", "SUDDEN_DROP"} - tags)
        self.assertFalse({"lotus_sweep.wav", "behemoth_cry.wav", "behemoth_scream.wav",
                          "zoom_up.wav", "sudden_drop.wav"} - samples)
        img = (ROOT / "dnf-client/dungeon-breakable-resources.json").read_text()
        for name in ("sweepinglegoflotus", "sweepinglegoflotusparticle"):
            self.assertIn(f"sprite/map/trap/{name}.img", img)


class SpineNative(unittest.TestCase):
    """隔离执行同版映像的实际分支。"""

    def test_factory(self):
        """同一工厂创建横扫的两个编号，六类机关共用目标控制权检查。"""
        alloc, describe, word = original()
        for i, name, vt, tick, contact in [
            (1024, "CNStarfishEgg", 0xda4794, 0x6312b0, 0x4aa6d0),
            (1025, "CNSweepingLegOfLotus", 0xda4b2c, 0x6331c0, 0x4aa6d0),
            (1072, "CNSweepingLegOfLotus", 0xda4b2c, 0x6331c0, 0x4aa6d0),
            (1026, "CNBellForZealots", 0xda525c, 0x623380, 0x4aa6d0),
            (1027, "CNGravityChanger", 0xda562c, 0x62a970, 0x62b0f0),
            (1031, "CNStarFishEggRequid", 0xda2644, 0x632710, 0x4aa6d0),
            (1032, "CNPassiveObjectTrigger", 0xda4ec4, 0x6330e0, 0x633420),
        ]:
            actual, _, table = describe(alloc[i])
            self.assertEqual((actual, table), (name, vt), i)
            self.assertEqual([word(table + n) for n in (0x194, 0x248, 0x268)], [tick, 0x4fed50, contact], i)

    def test_sweep_limits(self):
        """633130 正一百和图宽加一百都在有效区间，原指令按 36 字节 TIL 行计算宽度。"""
        for right, x, remains in [(0, 99, 0), (0, 100, 1), (1, 1220, 1), (1, 1221, 0)]:
            m, obj, _, _, stub = scene()
            vt, manager, stage, room = 0xda4b2c, 0x2020000, 0x2030000, 0x2040000
            m.write(obj, vt)
            m.write(manager + 0x114, stage)
            m.write(stage + 0x40, room)
            m.write(room + 0x218, 0x2050000, 0x2050000 + 5 * 36)
            stub(m.read(vt + 0xcc), 0, right)
            stub(m.read(vt + 0x98), 0, x)
            stub(m.read(vt + 0x60), 0, manager)
            self.assertEqual(m.call(0x633130, obj) & 255, remains)

    def test_sweep_request(self):
        """633420 在中线、右半图、概率失败与互斥占用时的创建、销毁和记录写回。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        for x, roll, unlocked, direction in [(560, 49, 1, 1), (561, 49, 1, 0), (560, 50, 1, None), (560, 49, 0, None)]:
            m, obj, _, calls, stub = scene()
            vt, manager, stage, room = 0xda4ec4, 0x2020000, 0x2030000, 0x2040000
            data, params, timer = 0x2060000, 0x2070000, 0x2090000
            m.write(obj, vt)
            m.write(obj + 0x208, params)
            m.write(params, 50, 1025)
            m.write(manager + 0x114, stage)
            m.write(stage + 0x40, room)
            m.write(stage + 0x94, data)
            m.write(data + 0x394, 7)
            m.write(room + 0x218, 0x2050000, 0x2050000 + 5 * 36)
            m.write(0xd015f8, timer)
            m.cpu.mem_write(0xfe62b7, bytes([unlocked]))
            stub(m.read(vt + 0x98), 0, x)
            stub(m.read(vt + 0x9c), 0, 215)
            stub(m.read(vt + 0x60), 0, manager)
            stub(m.read(vt + 0x44), 0, 5)
            stub(0x4a8e70, 0, 1)
            stub(timer, 0, 75)
            stub(0x92b830, 0, roll)
            stub(0x4fa3a0, 12)
            m.cpu.mem_write(0x4fa3a0, b"\xc3")
            destroy = m.read(vt + 0x170)
            stub(destroy, 1)
            seeds = []

            def random_seed(cpu, address, size, user):
                """在 92B830 入口核对 633443 传入的显式种子。"""
                seeds.append(m.read(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

            m.cpu.hook_add(UC_HOOK_CODE, random_seed, begin=0x92b830, end=0x92b830)
            m.call(0x633420, obj, 0, 0, 0)
            self.assertEqual(seeds, [7 + 5 + x + 215 + 75] if unlocked else [])
            requests = [c[1:] for c in calls if c[0] == 0x4fa3a0]
            self.assertEqual(requests, [] if direction is None else [
                (obj, 1025, 65535, 0, 0, 1000, direction, 0, 0, 0, 0, 0)
            ])
            self.assertEqual((destroy, 0) in calls, bool(unlocked))
            self.assertEqual(m.cpu.mem_read(0xfe62b7, 1)[0], int(unlocked and direction is None))

    def test_gravity_contact(self):
        """62B0F0 的投掷、前次符号、共用百分位和回收次序，运行 43F720 的实际插值。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        for previous, roll, control, expected in [
            (0, 0, 1, (2, 600, 12000)), (-600, 49, 1, (3, 797, 10020)),
            (0, 50, 1, None), (0, 49, 0, None),
        ]:
            m, obj, _, calls, stub = scene()
            vt, manager, stage = 0xda562c, 0x2020000, 0x2030000
            target, params = 0x2040000, 0x2050000
            m.write(obj, vt)
            m.write(target, vt)
            m.write(obj + 0xd4, manager)
            m.write(manager + 0x114, stage)
            m.write(stage + 0x7bc, previous & 0xffffffff, 0)
            m.write(obj + 0x208, params)
            m.write(params, 600, 1000, 12000, 8000, 50)
            stub(0x4aa6d0, 3)
            stub(0x4a8e70, 0, control)
            stub(0x92b830, 0, roll)
            stub(m.read(vt + 0x2c), 1, 1)
            stub(0x407070, 1)
            stub(0x557bf0)
            send, commit, destroy = [m.read(vt + k) for k in (0x2a0, 0x2a4, 0x170)]
            stub(send, 5)
            stub(commit)
            stub(destroy, 1)
            args = []

            def argument(cpu, address, size, user):
                """在追加参数的入口读取传入指针指向的原始整数。"""
                args.append(m.read(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

            m.cpu.hook_add(UC_HOOK_CODE, argument, begin=0x407070, end=0x407070)
            m.call(0x62b0f0, obj, target, 0, 0)
            states = [c[1] for c in calls if c[0] == send]
            self.assertEqual(tuple(states + args), expected or ())
            self.assertEqual((destroy, 0) in calls, bool(control))
            if expected:
                self.assertLess(calls.index((commit,)), calls.index((destroy, 0)))

    def test_cloud_shift(self):
        """61D8C0 已建好平铺后，以进入状态当帧的 Z 为起点，按两个方向插值。"""
        m, obj, _, calls, stub = scene()
        table, manager, area = 0xdb58fc, 0x2020000, 0x2030000
        m.write(obj, table)
        m.write(obj + 0xd4, manager)
        m.write(manager + 0x114, area)
        for pc in (0x4abd50, 0x408480, 0x408490):
            stub(pc)
        stub(0x4084a0, 0, 540)
        stub(0x4a5d00, 3)
        stub(0x402180, 0, 10000)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("8b01 c3"))
        for sign, end in [(-1, 120), (1, 571)]:
            m.write(obj + 0x87c, 1, 120, 451, 0)
            for elapsed in (0, 5000, 10000):
                m.write(area + 0x7c0, (sign * 800) & 0xffffffff, elapsed)
                m.call(0x61d8c0, obj)
                self.assertEqual(calls[-1], (0x4a5d00, 0, 0, int(540 + (end - 540) * elapsed / 10000)))

    def test_hatch_gravity(self):
        """500C50 消费 16h 动作一，4C9380 先设置普通重力再按高度求初速。"""
        monsters = json.loads((ROOT / "docs/pvf-script/evidence/monster-native-types.json").read_bytes())["monsters"]
        for index in (250, 252, 253):
            m, obj, _, calls, stub = scene()
            vt, data = int(monsters[str(index)]["vtable"], 16), 0x2020000
            m.write(obj, vt)
            m.write(obj + 0x2700, data)
            m.write(data, 100 + (50 << 16), 40 + (1 << 16) + (3 << 24))
            for offset, count in [(0x238, 4), (0x4b0, 6), (0x4c4, 3)]:
                stub(m.read(vt + offset), count)
            stub(0x4c9260, 1, (-1500 - 600) & 0xffffffff)
            stub(0x522c00, 2)
            stub(0x5221c0, 2)
            stub(0x522b60, 1)
            stub(0xb48b70, 4)
            m.cpu.mem_write(0xc5abe3, b"\xc3")
            m.call(0x500c50, obj)
            self.assertEqual(m.read(obj + 0x2700), 0)
            self.assertEqual(m.read(obj + 0x1eec), 2)
            self.assertEqual(calls[4:8], [(0x4c9260, 0), (0x522c00, 2, (-1500 - 600) & 0xffffffff),
                                          (0x5221c0, 2, 0xffffffff), (0x522b60, 40)])

    def test_gravity_apply(self):
        """62AAE0 在状态二取负，状态三保持正值，均对同一场景提交一对原始参数。"""
        m, obj, _, calls, stub = scene()
        args, data, manager, stage = 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(obj + 0xd4, manager)
        m.write(manager + 0x114, stage)
        m.write(args + 4, data)
        m.write(data, 800, 10000)
        stub(0x4aa9e0, 4)
        stub(0x54d240, 2)
        stub(0x4498c0, 4)
        # 4498C0 的四个参数由调用者清理。
        m.cpu.mem_write(0x4498c0, b"\xc3")
        for state, sign, sounds in [(2, -1, [0xdb95f0, 0xdb95e0]), (3, 1, [0xdb95c0, 0xdb95a8])]:
            calls.clear()
            m.call(0x62aae0, obj, state, args, 0, 0)
            self.assertEqual(calls[1], (0x54d240, (sign * 800) & 0xffffffff, 10000))
            self.assertEqual([c[1] for c in calls[2:]], sounds)


class SpineRuntime(unittest.TestCase):
    """使用同一编译环境执行控制端和副本测试。"""

    def test_game(self):
        """横扫、重力、蛋的销毁、孵化、地面残液及状态消息。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "test",
                        "--offline", "--locked", "-p", "dnf-game", "--lib", "--",
                        "::backbone::", "breakable_starfish"], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
