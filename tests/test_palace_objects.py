"""城主宫殿的海草、地刺、旋转机关与喷火龙头。只使用本地 Citris-60。"""
from hashlib import sha256
import json
import subprocess
import unittest

from reference_npk import decode_pixels, filename_key, parse_img
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from test_hellparty_resources import entries
from version_manifest import ROOT, load_sources

DATA = ROOT / "dnf-client"


class PalaceObjects(unittest.TestCase):
    """保留各派生类的虚表和判断指令，仅隔离外部接口。"""

    def test_needle(self):
        """两根地刺轮流接触同一目标，严格大于两秒才通过。移除受体后可再次命中。"""
        m, table = PassiveActionMachine(), 0xDA31CC
        for t in [table, 0xDA0C9C, 0xDA7F2C]:
            self.assertEqual(m.read(t + 0x248), 0x4FED50)
        self.assertEqual(m.read(table + 0x24C), 0x629270)
        self.assertEqual(m.read(table + 0x268), 0x629220)
        m.write(m.obj, table)
        m.write(m.custom, table)
        m.write(m.action, table)
        m.stub(m.read(table + 0x2C), 1, 1, result=1)
        m.stub(0x4FB7F0, 2, 2, result=1)
        m.stub(0x4AA6D0, 3, 3, result=1)
        m.stub(0x43E6F0, 0)
        m.cpu.mem_write(0xBC3B90, b"\x8b\x01\xc3")
        m.write(0x10DD1A4, m.slots, m.slots, m.slots + 16)
        m.write(m.action + 0x50, 100)
        self.assertEqual(m.call(0x629270, m.obj, m.action, 0) & 255, 1)
        m.call(0x629220, m.obj, m.action, 0, 1)
        self.assertEqual((m.read(m.slots), m.read(m.slots + 4)), (m.action, 100))
        for now, hit in [(2099, 0), (2100, 0), (2101, 1), (4101, 0), (4102, 1)]:
            m.write(m.action + 0x50, now)
            self.assertEqual(m.call(0x629270, m.custom, m.action, 0) & 255, hit)
            if hit:
                self.assertEqual(m.read(m.slots + 4), now)
        m.call(0x6290C0, 0, m.action)
        self.assertEqual(m.read(0x10DD1A8), m.slots)
        self.assertEqual(m.call(0x629270, m.obj, m.action, 0) & 255, 1)

    def test_grass(self):
        """实际执行 +32C，受理时才写入伤害百分比。"""
        m, table = PassiveActionMachine(), 0xDA3CCC
        self.assertEqual(m.read(table + 0x32C), 0x62EBC0)
        m.write(m.obj, table)
        m.write(m.action, table)
        m.stub(m.read(table + 0x1A8), 0, result=m.custom)
        for blood in [0, 1]:
            m.write(m.custom + 0x17C, blood)
            m.write(m.last, 0)
            self.assertEqual(m.call(0x62EBC0, m.obj, m.last, m.action), 0 if blood else 3)
            self.assertEqual(m.read(m.last), 100 * blood)

    def test_spiner(self):
        """同一张 MAP 在不同地下城下复用，地面气泡与旋转首帧使用独立发射器。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_ESP, UC_X86_REG_EBP
        m, table, emitter = PassiveActionMachine(), 0xDA0C9C, 0xD1CC0C
        m.write(m.obj, table)
        m.write(m.obj + 0x884, m.custom, m.last)
        m.write(m.custom, emitter)
        m.write(m.last, emitter)
        m.stub(m.read(table + 0x100), 0, result=m.action)
        m.stub(m.read(table + 0x98), 0, result=480)
        m.stub(m.read(table + 0x9C), 0, result=300)
        m.stub(0x402180, 0, result=3)
        m.stub(0x557BF0, 0)
        m.stub(0x520160, 5, 5)
        for slot, count in [(0xC, 1), (0x28, 3), (0x5C, 1)]:
            m.stub(m.read(emitter + slot), count, count)
        m.write(0x108BDD8, m.slots)
        m.write(m.slots + 0x2C, m.slots + 0x100)
        m.write(m.slots + 0x114, m.slots + 0x200)
        m.write(m.slots + 0x294, m.slots + 0x300)
        for dungeon in [14, 15, 16, 17]:
            m.write(m.slots + 0x378, dungeon)
            for state, frame in [(2, 0), (3, 0), (4, 0), (4, 1), (4, 0)]:
                m.write(m.obj + 0x7F4, state)
                m.write(m.action + 0xF8, frame)
                for start, end, obj, enabled in [
                    (0x630C97, 0x630D19, m.last, True),
                    (0x630DF4, 0x630EFC, m.custom, state == 4 and frame == 0),
                ]:
                    m.log.clear()
                    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    m.cpu.reg_write(UC_X86_REG_EDI, m.slots + 0x300)
                    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
                    m.run(start, end)
                    emitted = enabled and dungeon in (15, 16)
                    self.assertEqual((0x450D40, obj, [480, 300, 0]) in m.log, emitted)
                    self.assertEqual(sum(addr == 0x520160 for addr, _, _ in m.log), int(emitted))

    def test_flame(self):
        """未达到破损阈值时，只有喷火状态下的控制端受击才请求恢复状态零。"""
        table = 0xDA7F2C
        for controller in [0, 1]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x94C, 300)
            m.stub(m.read(table + 0x240), 0, result=499)
            m.stub(0x4A8E70, 0, result=controller)
            request = m.read(table + 0x2A0)
            m.stub(request, 5, 5)
            self.assertEqual(m.read(table + 0x368), 0x6262D0)
            for state in [0, 3]:
                m.write(m.obj + 0x7F4, state)
                m.log.clear()
                m.call(0x6262D0, m.obj, 0, 0, 0, 0, 0)
                self.assertEqual((request, m.obj, [0] * 5) in m.log, bool(controller and state == 3))

    def test_images(self):
        """核对两个原生 PTL 的清单、重打包的 IMG 正文和首帧解码。"""
        pvf = Archive.open(DATA / "Script.pvf")
        manifest = json.loads((DATA / "dungeon-devices-resources.json").read_bytes())
        for relative in ["trap/particle/spinerbubble.ptl", "breakableobject/particle/seagrassbubble.ptl"]:
            path = "passiveobject/mapobject/" + relative
            self.assertEqual(manifest["scripts"][path], sha256(pvf.read(path)).hexdigest())
        key = filename_key(ROOT / "raw-exe/DNF.exe")
        for group, name in [("vehicle", "sprite/map/act2/bubble.img"),
                            ("devices", "sprite/map/act2/seagrassbubble.img")]:
            manifest = json.loads((DATA / f"dungeon-{group}-resources.json").read_bytes())
            package, = manifest["packages"]
            origin, = manifest["image_candidates"][name]
            actual = dict(entries(DATA / package["output"], key, {name}))[name]
            expected = dict(entries(load_sources()["client"] / origin["source"], key, {name}))[name]
            self.assertEqual(actual, expected)
            self.assertTrue(decode_pixels(actual, parse_img(actual), 0)[0])

    def test_factory_clock(self):
        """保留 6220CF、456910、93DD21 与 450D40，检查 OBJ 的首个整数和三轴覆盖。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EBP
        m, table = PassiveActionMachine(), 0xD511A4
        m.write(m.obj, table)
        m.write(m.obj + 0x208, m.slots, m.slots + 4)
        m.write(m.obj + 0x87C, m.custom)
        m.write(m.custom, 0xD1CC0C)
        m.stub(0xBC3C70, 0)
        m.stub(0xB2FA60, 0)
        m.stub(0xBC3B90, 0, result=17)
        for i, pos in enumerate((314, 276, 182)):
            m.stub(m.read(table + 0x98 + 4 * i), 0, result=pos)
        for elapsed in (0, 1000, 1500, 8000):
            m.write(m.slots, elapsed)
            m.write(m.custom + 0x20, 700, 240, 250)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EAX, m.custom)
            m.run(0x62209C, 0x6220D2)
            self.assertEqual(m.read(m.custom + 0x104), elapsed)
            m.run(0x621C9D, 0x621CCF)
            self.assertEqual([m.read(m.custom + i) for i in (0x20, 0x24, 0x28)], [314, 276, 182])
            m.cpu.reg_write(UC_X86_REG_ESI, m.custom)
            m.run(0x93DD16, 0x93DD2A)
            self.assertEqual(m.read(m.custom + 0x108), 17 + elapsed)

    def test_scenes(self):
        """使用真实场景、双席回放与普通机关回归测试。"""
        subprocess.run([
            "cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
            "--config", "profile.dev.package.dnf-client.opt-level=0",
            "test", "--locked", "--offline", "-p", "dnf-game", "-p", "dnf-client",
            "--lib", "--", "palace_object", "spiner_map_edge", "breakable_flame_contact",
            "breakable_device_creation", "breakable_independent_devices",
            "chandelier", "underfoot_marve", "breakable_trap_peer", "wide_weather_pixels",
        ], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
