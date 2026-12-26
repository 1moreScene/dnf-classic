"""天帷禁地 CNVehemosSwamp 与 CNVehemosDigestiveObject 的原版指令、资源和房间对照。"""
from collections import Counter
from hashlib import sha256
import json
import re
import subprocess
import unittest

from reference_ani import parse
from reference_npk import decode_pixels, filename_key, parse_img
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from test_hellparty_resources import entries
from version_manifest import ROOT, load_sources

DATA = ROOT / "dnf-client"


class VehemosDigestive(unittest.TestCase):
    """用测试专用地址空间运行派生回调，另以真实 PVF 建立双方房间。"""

    def test_factory_and_swamp(self):
        """执行工厂、阵营与共享表的比较，替换公共动画判交和目标时钟读取。"""
        for index in range(1057, 1061):
            self.assertEqual(PassiveActionMachine().factory(index),
                             0x61156E if index == 1057 else 0x6113A0)
        m = PassiveActionMachine()
        table = 0xDA2DF4
        m.write(m.obj, table)
        m.call(m.read(table + 0x3BC), m.obj)
        self.assertEqual(m.read(m.obj + 0x47C), 100)
        self.assertFalse(m.call(m.read(table + 0x3CC), m.obj, m.action) & 255)
        self.assertEqual(m.read(table + 0x194), 0x632080)
        self.assertEqual(m.read(table + 0x24C), 0x632950)
        m.write(m.action, table)
        m.stub(m.read(table + 0x2C), 1, 1, result=1)
        m.stub(0x4FB7F0, 2, 2, result=1)
        m.stub(0x4AA6D0, 3, 3, result=1)
        m.stub(0x43E6F0, 0)
        # 只替换外部接口和 BC3B90 的时钟。10DD1C0 的记录读取、写回和删除均执行原指令。
        m.cpu.mem_write(0xBC3B90, b"\x8b\x01\xc3")
        m.write(0x10DD1C4, m.slots, m.slots, m.slots + 16)
        m.write(m.action + 0x50, 100)
        self.assertEqual(m.call(0x632950, m.obj, m.action, 0) & 255, 1)
        m.call(m.read(table + 0x268), m.obj, m.action, 0, 1)
        self.assertEqual([a for a, _, _ in m.log[-2:]], [0x4AA6D0, 0x43E6F0])
        self.assertEqual((m.read(m.slots), m.read(m.slots + 4)), (m.action, 100))
        for now, hit in [(3099, 0), (3100, 0), (3101, 1), (6101, 0), (6102, 1)]:
            m.write(m.action + 0x50, now)
            self.assertEqual(m.call(0x632950, m.obj, m.action, 0) & 255, hit)
            if hit:
                self.assertEqual(m.read(m.slots + 4), now)
        m.call(0x6317C0, 0, m.action)
        self.assertEqual(m.read(0x10DD1C8), m.slots)
        m.write(m.action + 0x50, 6103)
        self.assertEqual(m.call(0x632950, m.obj, m.action, 0) & 255, 1)
        self.assertEqual(m.read(m.slots + 4), 6103)

    def test_unowned_device_death(self):
        """以滴落和池子的真实虚表执行 501600 和 42。世界表仅含机关，不生成活动对象贡献。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EIP
        import struct

        for source in (0xD4D9C4, 0xDA2DF4):
            m = PassiveActionMachine()
            cpu = m.cpu
            victim, world, objects = m.obj + 0x10000, m.obj + 0x18000, m.obj + 0x19000
            table = m.obj + 0x1A000
            cpu.mem_write(table, bytes(cpu.mem_read(0xDF48A4, 0x6D0)))
            m.write(table + 0x44, m.stop + 0x800)
            m.write(victim, table)
            m.write(m.obj, source)
            m.write(world + 0x90, objects, objects + 4)
            m.write(objects, m.obj)
            cpu.reg_write(UC_X86_REG_ESI, victim)
            m.run(0x4C1650, 0x4C165A)
            self.assertEqual(m.read(victim + 0x22D8), 65535)
            for previous in (11, 65535):
                m.write(victim + 0x22D8, previous)
                m.call(0x501600, victim, m.obj)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual(m.read(victim + 0x22D8), previous)
            # 替换位置、对象编号、控制权、计时和四个统计字段的外部读取，保留世界遍历和 RTTI。
            for slot, result in ((0x98, 992), (0x9C, 276), (0x44, 10007), (0x60, world), (0x5E0, world)):
                m.stub(m.read(table + slot), 0, result=result)
            for addr in (0x4FC3B0, 0x9387A0, 0x4BF400, 0x402180, 0xBD3C60):
                m.stub(addr, 0)
            m.stub(0x4A8E70, 0, result=1)
            m.stub(0xB3CA20, 1, 1)
            data = bytearray()

            def collect(cpu, pc, size, _):
                """收集写入接口的指针与长度，不替代字段编码。"""
                sp = cpu.reg_read(UC_X86_REG_ESP)
                data.extend(cpu.mem_read(m.read(sp + 4), m.read(sp + 8)))

            cpu.hook_add(UC_HOOK_CODE, collect, begin=0xB3CB00, end=0xB3CB00)
            m.stub(0xB3CB00, 2)
            cpu.reg_write(UC_X86_REG_EBP, m.stack)
            cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
            cpu.reg_write(UC_X86_REG_ESI, victim)
            m.run(0x50B9A6, 0x50BD60)
            self.assertEqual([args for addr, _, args in m.log if addr == 0xB3CA20], [[42]])
            self.assertEqual(data, struct.pack("<HH16xBHH4x", 10007, 65535, 0, 992, 276))

    def test_hpmp_fairy(self):
        """2210 小型团队精灵的 HP、MP 整除、缺额裁剪和时长使用原 635AE0。"""
        for hp, mp, expected in [(1, 2000, [333, 5, 1000]), (999, 1, [2, 668, 1000])]:
            m = PassiveActionMachine()
            m.write(m.obj, 0xDAEF1C)
            m.write(m.obj + 0x948, 0)
            m.write(m.action, m.slots)
            for i, (slot, value) in enumerate(((0x244, 1001), (0x420, 2005), (0x240, hp), (0x41C, mp))):
                stub = m.stop + 0x400 + i * 8
                m.write(m.slots + slot, stub)
                m.stub(stub, 0, result=value)
            m.call(0x635AE0, m.obj, m.action, m.last, m.last + 4, m.last + 8)
            self.assertEqual([m.read(m.last + 4 * i) for i in range(3)], expected)

    def test_current_frame(self):
        """执行 620010 每一帧及连续同帧，隔离外部场景、世界坐标、容器及粒子接口。"""
        m = PassiveActionMachine()
        table, emitter = 0xD4D9C4, 0xD1CC0C
        m.write(m.obj, table)
        m.write(m.obj + 0x948, m.custom, 0)
        m.write(m.custom, emitter)
        m.stub(m.read(table + 0x100), 0, result=m.action)
        m.stub(m.read(table + 0x60), 0, result=m.last)
        for i, pos in enumerate((457, 264, 0)):
            m.stub(m.read(table + 0x98 + 4 * i), 0, result=pos)
        m.stub(0x43E6F0, 0)
        m.stub(0x61FBC0, 0)
        m.stub(0x520160, 5, 5)
        for slot, count in [(0xC, 1), (0x28, 3), (0x5C, 1)]:
            m.stub(m.read(emitter + slot), count, count)
        self.assertEqual(m.read(table + 0x194), 0x620010)
        for frame in [*range(18), 0, 7, 7, 14]:
            m.write(m.action + 0xF8, frame)
            m.log.clear()
            m.call(0x620010, m.obj)
            calls = [p for p, _, _ in m.log]
            self.assertEqual(calls.count(0x43E6F0), int(frame < 2))
            self.assertEqual(calls.count(0x61FBC0), 1)
            for address in (0x456910, 0x450D40, 0x93BDA0, 0x520160):
                self.assertEqual(calls.count(address), int(7 <= frame <= 13))
            if 7 <= frame <= 13:
                self.assertIn((0x450D40, m.custom, [457, 264, 0]), m.log)
                self.assertEqual(m.read(m.obj + 0x94C) & 255, 0)

    def test_frames_and_resources(self):
        """独立核对三份 ANI 的攻击与受击框、PTL 指向的原始 IMG 和本地重打包正文。"""
        pvf = Archive.open(DATA / "Script.pvf")
        for suffix, delay in zip("abc", [1000, 2000, 3000]):
            frames = parse(pvf.read("passiveobject/mapobject/trap/animation/vehemosdigestive"
                                    + suffix + ".ani"))["frames"]
            self.assertEqual(len(frames), 18)
            self.assertEqual([(i, b["code"]) for i, f in enumerate(frames) for b in f["boxes"]],
                             [(i, 15) for i in range(6, 17)])
            self.assertEqual(frames[-1]["parameters"][-1]["value"]["value"], delay)
        manifest = json.loads((DATA / "dungeon-devices-resources.json").read_bytes())
        for relative in ("particle/fume.ptl", "animation/vehemosdigestivefume.ani"):
            path = "passiveobject/mapobject/trap/" + relative
            self.assertEqual(manifest["scripts"][path], sha256(pvf.read(path)).hexdigest())
        package, = manifest["packages"]
        key = filename_key(ROOT / "raw-exe/DNF.exe")
        name = "sprite/map/act3/fume.img"
        origin, = manifest["image_candidates"][name]
        actual = dict(entries(DATA / package["output"], key, {name}))[name]
        expected = dict(entries(load_sources()["client"] / origin["source"], key, {name}))[name]
        self.assertEqual(actual, expected)
        self.assertTrue(decode_pixels(actual, parse_img(actual), 0)[0])

    def test_bindings(self):
        """用原工厂核对其余可碰撞物件，独立枚举 21 图的普通放置、特殊内容和掉落组。"""
        for ids, branch in (
            ((300, 774, 775, 800, 827, 828), 0x611370), ((331, 332), 0x610BEA),
            ((2210,), 0x611DB7), ((48003,), 0x619099), ((48021,), 0x618B30),
        ):
            for index in ids:
                self.assertEqual(PassiveActionMachine().factory(index), branch)
        pvf = Archive.open(DATA / "Script.pvf")
        ordinary, items, traps = Counter(), Counter(), Counter()
        for path in pvf.by_path:
            if not path.startswith("map/bloodhell/") or not path.endswith(".map"):
                continue
            data = pvf.read(path)
            for section in re.findall(rb"\[passive object\](.*?)\[/passive object\]", data, re.S):
                rows = list(map(int, section.split()))
                self.assertEqual(len(rows) % 4, 0)
                ordinary.update(rows[::4])
            for kind, values in re.findall(rb"`\[(item|trap)\]`((?:\s+-?\d+){5})", data):
                (items if kind == b"item" else traps)[tuple(map(int, values.split()))] += 1
        self.assertEqual(ordinary, {
            331: 32, 332: 53, 774: 8, 775: 42, 800: 4, 827: 31, 828: 25,
            1057: 47, 1058: 15, 1059: 4, 1060: 19,
        })
        self.assertEqual(items, {(0, 2, -1, -1, -1): 9, (1, -1, 1, -1, -1): 4})
        self.assertEqual(traps, {
            (48003, 8, 1, 3, -1): 1, (48003, 8, 1, 2, -1): 1,
            (48021, 23, 1, 3, -1): 1, (48021, 23, 1, 2, -1): 1,
            (2210, 1, 1, 3, -1): 2,
        })
        dgn = pvf.read("dungeon/act3/bloodhell.dgn")
        pools, = re.findall(rb"\[special passive object item\](.*?)\[/special passive object item\]", dgn, re.S)
        self.assertEqual(list(map(int, pools.split())),
                         [0, -1, 5, 1068, 1000, 1069, 1500, 1070, 500, 1071, 500, 1072, 3000, 1, -1, 0])

    def test_runtime(self):
        """无窗口验证实际帧、共享时钟、双席受击、破坏释放和不同副本的无归属死亡。"""
        subprocess.run([
            "cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
            "--config", "profile.dev.package.dnf-pvf.opt-level=0",
            "--config", "profile.dev.package.dnf-client.opt-level=0",
            "test", "--offline", "--locked", "-p", "dnf-game", "-p", "dnf-client", "-p", "dnf-server",
            "--lib", "--bins", "--no-fail-fast", "--", "vehemos", "device_death::",
        ], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
