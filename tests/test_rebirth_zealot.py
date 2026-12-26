"""天帷禁地五类普通敌人及共用召唤，单独执行原客户端分支并运行正式战斗回归。"""
import hashlib
import os
import re
import subprocess
import unittest

from test_monster_slot_evidence import ROOT, Archive, Constructors, dispatch, registry
from test_sky_dragon import scene


class RebirthZealot(unittest.TestCase):
    """原始工厂、PVF 及两组有外部依赖的 EXE 入口。"""

    def test_classes_and_parameters(self):
        """同一套脚本按类别下标解释。保留两个派生类共用重新读取的基础能力文件。"""
        exe = Constructors()
        path = ROOT / "dnf-client/Script.pvf"
        self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),
                         "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230")
        self.assertEqual(hashlib.sha256((ROOT / "raw-exe/DNF.exe").read_bytes()).hexdigest(),
                         "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a")
        pvf = Archive.open(path)
        mobs = registry(pvf, "monster")
        for index, cls, vt, update, switch, ai, params in (
            (1038, "Brother", "e5054c", "821e40", "8213e0", "821ca0", [1, 50, 3000, 100]),
            (1039, "Sister", "e4fe5c", "821390", "8224b0", "820f10", [3, 3000, 1]),
            (1040, "Zealot", "e4e29c", "823530", "822c30", "822640", [2, 1038, 2, 1039, 1, 2, 8000, 20, 5]),
            (1041, "Priest", "e4e98c", "823630", "822d70", "822640", [1, 1040, 2, 2, 7000, 20, 5]),
            (1042, "Bishop", "e4f07c", "823730", "822de0", "822640", [1, 1041, 1, 2, 7000, 25, 200, 200, 0]),
            (1043, "Leader", "e4f76c", "823d70", "823b40", "823a70", [1, 1042, 1, 10000, 6000, 30, 0, -15, 10000, 30, 0, 5000]),
        ):
            name, _, *slots = dispatch(exe, index)
            self.assertEqual([name, *slots], ["CNRebirth" + cls, vt, update, switch, ai])
            mob = pvf.read(mobs[index]).decode("cp949")
            self.assertEqual(list(map(int, re.search(r"\[int data\]([^\[]+)", mob)[1].split())), params)
        self.assertEqual(mobs[1040], "monster/zealotrebirth/rebirthgbl.mob")

    def test_blast(self):
        """821720 和 8217C0 各执行两遍。替换坐标及创建、移除回调，保留原参数顺序和重复门。"""
        for entry, table, column in [(0x821720, 0xE4FE5C, 2), (0x8217C0, 0xE5054C, 0)]:
            m, obj, _, calls, stub = scene()
            m.write(obj, table)
            m.write(0x1298BC8, 0x2020000)
            m.write(0x2020044, 0x2030000, 0x2040000)
            read, create, remove = [m.read(table + offset) for offset in (0x1D8, 0x2CC, 0x67C)]
            stub(read, 1, 1)
            stub(create, 13)
            stub(remove)
            m.call(entry, obj)
            m.call(entry, obj)
            self.assertEqual(calls, [(read, column), (create, 30523, 1, 0, 0, 0, 0, 50, 4, 0, 0, 0, 0, 0), (remove,)])

    def test_catch_loop(self):
        """保留 8211C0 的动作末帧和挣脱计数比较，记录重播及释放状态请求。"""
        m, obj, _, calls, stub = scene()
        table, target, ani = 0xE4FE5C, 0x2020000, 0x2030000
        m.write(obj, table)
        m.write(target, table)
        m.write(obj + 0x3014, target)
        m.write(ani + 0xF8, 0)
        for offset, size, result in [(0x100, 0, ani), (0x23C, 0, 9), (0x1D8, 1, 3),
                                     (0x384, 0, target), (0x2FC, 2, 0), (0x2A0, 5, 0), (0x2A4, 0, 0)]:
            stub(m.read(table + offset), size, result)
        stub(0x4C9380, 2)
        stub(0x4C9620, 1)
        stub(0x4A8E70, 0, 1)
        stub(0x402180, 0, 1)
        state = m.read(table + 0x2A0)
        for inputs, finished, restart, release in [(0, True, True, False), (3, True, True, False),
                                                    (4, False, False, False), (4, True, False, True)]:
            calls.clear()
            m.write(obj + 0x3018, inputs, 1)
            m.write(ani + 0x168, 0x20 if finished else 0)
            m.call(0x8211C0, obj)
            self.assertEqual([c[1] for c in calls if c[0] == 0x4C9620], [1] if restart else [])
            self.assertEqual([c[1] for c in calls if c[0] == state], [18] if release else [])

    def test_magic_circle(self):
        """7B1700 经 +2DC 传入非空扩展，直接读取 4FA3A0 的实际十七字节和坐标。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m, actor, _, calls, stub = scene()
        table, world, helper, payload = 0xE4E29C, 0x2020000, 0x2030000, 0x2040000
        m.write(actor, table)
        m.write(actor + 0xD4, world)
        m.write(world + 0x114, world)
        stub(m.read(table + 0x1D0), 0, 101)
        stub(0x4A6830, 0, 1)
        stub(0xC487F8, 0, payload)
        stub(0xC5BC1F)
        stub(0x4FA3A0)
        created = []

        def capture(cpu, address, size, user):
            """仅隔离包发送器，读取它收到的参数、分配长度和实际正文。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            args = [m.read(stack + i * 4) for i in range(1, 13)]
            created.append((args[:9], bytes(cpu.mem_read(args[9], args[8]))))

        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0x4FA3A0, end=0x4FA3A0)
        self.assertEqual(m.read(table + 0x2DC), 0x4FAB70)
        m.write(helper + 4, actor, 421, 233, 0)
        self.assertEqual(m.call(0x7B1700, helper, 2, 2, 421, 233, 75, 0, 1, 1038, 36, 0, 2, 0), 2)
        self.assertEqual(created, [([actor, 48024, 0, 421, 233, 0, 1, 0, 17],
                                    bytes.fromhex("00 0e04 6500 24 ffff 0000 000000 00000000"))] * 2)

    def test_summon_gate(self):
        """保留 823400、822EE0 的比较和循环。只替换时钟、随机源、对象种类与发状态回调。"""
        m, obj, _, calls, stub = scene()
        table, world, actors, target = 0xE4E29C, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, table)
        m.write(obj + 0xD4, world)
        m.write(actors, *([obj] * 20))
        stub(m.read(table + 0x2C), 1, 1)
        stub(m.read(table + 0x5D8), 0, target)
        stub(0x402180)
        stub(0x4A8E70, 0, 1)
        stub(0x407070, 1)
        stub(0x557BF0)
        stub(0xBC3C70)
        stub(0xBC3BF0, 2)
        stub(0x50D200)
        state = m.read(table + 0x2A0)
        stub(state, 5)
        stub(m.read(table + 0x2A4))
        m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01 c3"))
        m.cpu.mem_write(0x92B830, bytes.fromhex("a100000502 c3"))
        for dt, roll, children, pending, left, count, aim, expected in [
            (8000, 0, 0, 0, 2, 19, 1, False),
            (8001, 19, 0, 0, 1, 19, 1, True),
            (8001, 20, 0, 0, 1, 19, 1, False),
            (8001, 119, 0, 0, 1, 19, 1, True),
            (8001, 0, 1, 0, 1, 19, 1, False),
            (8001, 0, 0, 1, 1, 19, 1, False),
            (8001, 0, 0, 0, 0, 19, 1, False),
            (8001, 0, 0, 0, 1, 20, 1, False),
            (8001, 0, 0, 0, 1, 19, 0, False),
        ]:
            calls.clear()
            m.write(obj + 0x303C, children, pending, dt)
            m.write(obj + 0x3074, 8000, 20, 0, left)
            m.write(world + 0x10, actors, actors + count * 4)
            m.write(0x2050000, roll)
            m.write(target + 0x14, aim)
            m.call(0x823400, obj)
            self.assertEqual([c[1] for c in calls if c[0] == state], [8] if expected else [])
            self.assertEqual(m.read(obj + 0x3040), int(pending or expected))

    def test_runtime(self):
        """在真实房间推进 13、15、16、17 及状态 17、18，检查两种自爆归属和 38 到达顺序。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "test", "--locked", "--offline", "-p", "dnf-game", "--lib", "rebirth_zealot"],
                       cwd=ROOT, env={**os.environ, "RUST_MIN_STACK": "16777216"}, check=True)


if __name__ == "__main__":
    unittest.main()
