"""核对蠕动之城三名复仇骑士的倒计时，以及原版世界登记、清房和过门的判断。"""
import hashlib
import json
import posixpath
import re
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_ani import parse
from reference_game_windows_exe import ROOT, OriginalGameWindows
from reference_pvf import Archive, scene_revisions
from monster_reaction_evidence import Constructors


class Avengers(unittest.TestCase):
    """读取登记的脚本，原指令只在隔离映像中运行。"""

    def test_revivers(self):
        """核实三条普通怪物摆放及复活主体到第十帧的实际时长，不把附层当成主体。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        evidence = json.loads((ROOT / "docs/pvf-script/evidence/breakable-exe.json").read_bytes())
        self.assertIn(hashlib.sha256(pvf.data).hexdigest(), scene_revisions(evidence["pvf_sha256"]))

        def source(folder, index):
            """以 LST 编号查找原始声明文件。"""
            listing = pvf.read(f"{folder}/{folder}.lst").decode("cp949", "replace")
            path = re.search(rf"(?m)^{index}\s+`([^`]+)`", listing)[1]
            return f"{folder}/{path.lower()}"

        def relative(path, tag):
            """以 ACT 或定义文件为基准解析脚本中的相对路径。"""
            child = re.search(rb"\[" + tag + rb"\]\s+`([^`]+)`", pvf.read(path))[1]
            return posixpath.normpath(posixpath.join(posixpath.dirname(path), child.decode().lower()))

        self.assertIn(b"[map specification] 5 0 16205 [/map specification]",
                      b" ".join(pvf.read(source("dungeon", 63)).split()))
        room = pvf.read(source("map", 16205))
        rows = re.search(rb"\[monster\](.*?)\[/monster\]", room, re.S)[1].split()
        self.assertEqual((len(rows), rows[::10]), (30, [b"61348", b"61349", b"61347"]))
        constructors = json.loads((ROOT / "docs/pvf-script/evidence/passive-lifecycle-exe.json")
                                  .read_bytes())["allocated_constructors"]
        machine = Constructors()
        for mob, obj in [(61347, 8075), (61348, 8076), (61349, 8077)]:
            with self.subTest(mob=mob):
                machine.call(0x7C22C0, 0, mob, 60, 0, 1)
                self.assertEqual(machine.selected, (0x7C898A, 0x7ACF30))
                self.assertEqual(machine.read(0x7ACF6C), 0xDF48A4)
                last = relative(source("monster", mob), b"last action")
                self.assertIn(f"[CREATE PASSIVEOBJECT] [INDEX] {obj} ".encode(),
                              b" ".join(pvf.read(last).split()))
                self.assertIn(obj, constructors["0x5edff0"])
                path = source("passiveobject", obj)
                self.assertNotIn(b"[must be destroyed]", pvf.read(path))
                self.assertNotIn(b"[object destroy condition]", pvf.read(path))
                action = relative(path, b"basic action")
                body = parse(pvf.read(relative(action, b"BASE ANI")))
                delays = [p["value"]["value"] for f in body["frames"]
                          for p in f["parameters"] if p["code"] == 12]
                self.assertEqual(delays, [1000] * 10 + [100])
                text = b" ".join(pvf.read(action).split()).decode("ascii")
                self.assertEqual(text.split("[/MOTION] ")[1],
                                 "[TRIGGER] [FRAME] 10 10 [DO BEHAVIOR] [ME] 0 [/TRIGGER] "
                                 f"[BEHAVIOR] [SUMMON MONSTER] [INDEX] {mob} [LEVEL] 60 [POS] 0 0 0 "
                                 "[TEAM] 100 [NO EFFECT] [/SUMMON MONSTER] [DESTROY] [/BEHAVIOR]")

    def test_world(self):
        """保留类型、队伍、死亡虚表和世界遍历，比较普通怪、召唤物和倒计时 OBJ。"""
        u = OriginalGameWindows()
        cpu = u.cpu
        world, array, player, obj, mob = 0x2010000, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        # 仅将封装取值改为直接读取，给各字段提供明确的输入，原代码决定分支。
        cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        u.write(0x10DC134, player)
        u.write(player, 0xDF48A4)
        u.write(player + 0x47C, 200)
        u.write(obj, 0xD4CB04)
        u.write(obj + 0x47C, 100)
        u.write(mob, 0xDF48A4)
        u.write(array, obj, mob)

        def run(start, *stops):
            """停在原分支出口，跳过后续的封装写入、绘制和副本结算。"""
            def stop(machine, address, size, user):
                """保留首个出口地址。"""
                machine.emu_stop()

            hooks = [cpu.hook_add(UC_HOOK_CODE, stop, begin=pc, end=pc) for pc in stops]
            cpu.reg_write(UC_X86_REG_ESP, u.stack - 0x200)
            cpu.reg_write(UC_X86_REG_EBP, u.stack)
            try:
                cpu.emu_start(start, u.stop, count=2000)
                pc = cpu.reg_read(UC_X86_REG_EIP)
                self.assertIn(pc, stops)
                return pc
            finally:
                for hook in hooks:
                    cpu.hook_del(hook)

        def cleared(count, mode):
            """51DD4C 移除后传零，553001 另一路传一。"""
            u.write(world + 0x90, array, array + count * 4)
            u.write(world + 0x12C, 1)
            u.write(u.stack - 0x200, u.stop, mode)
            cpu.reg_write(UC_X86_REG_ECX, world)
            return run(0x51C2F0, 0x51C3C9, 0x51C4BF) == 0x51C3C9

        # 类型取构造器实际赋值，不能由 16h 中的网络身份推测。
        cpu.reg_write(UC_X86_REG_ESI, obj)
        cpu.reg_write(UC_X86_REG_EBX, 0)
        run(0x4AC149, 0x4AC159)
        self.assertEqual((u.read(obj + 0xB4), u.read(obj + 0x518)), (0x21, 0))
        cpu.reg_write(UC_X86_REG_ESI, mob)
        run(0x510BE8, 0x510BFC)
        self.assertEqual((u.read(mob + 0xB4), u.read(mob + 0x47C)), (0x211, 100))
        for mode in (0, 1):
            self.assertTrue(cleared(1, mode))
            self.assertFalse(cleared(2, mode))
            u.write(obj + 0x518, 1)
            self.assertFalse(cleared(1, mode))
            u.write(obj + 0x518, 0)
            u.write(mob + 0x47C, 200)
            self.assertTrue(cleared(2, mode))
            u.write(mob + 0x47C, 100)
            u.write(mob + 0x1E18, 1)
            self.assertEqual(cleared(2, mode), bool(mode))
            u.write(mob + 0x1E18, 0)

        # 世界已经清空时，验证重新加入的对象是否把战斗标志置一。
        u.write(world + 0x12C, 0)
        for entity, expected in [(obj, 0), (mob, 1)]:
            cpu.reg_write(UC_X86_REG_EBX, world)
            cpu.reg_write(UC_X86_REG_ESI, entity)
            run(0x51F2A0, 0x51F30A)
            self.assertEqual(u.read(u.stack - 0x204), expected)

        # 以相同的地图和有效世界指针进入直接召唤入口及地下城方向检查之前的判断。
        self.assertEqual(u.read(0xD4CB04 + 0x2DC), 0x4FAB70)
        u.write(world + 0x114, 0x2060000)
        u.write(obj + 0xD4, world)
        for state in (0, 1):
            u.write(world + 0x12C, state)
            cpu.reg_write(UC_X86_REG_ECX, obj)
            u.write(u.stack - 0x200 + 0x20, 0)
            self.assertEqual(run(0x4FAB70, 0x4FAC94, 0x4FAF42), 0x4FAC94)
            cpu.reg_write(UC_X86_REG_EAX, world)
            self.assertEqual(run(0x54F108, 0x54F118, 0x54F18F), 0x54F118 if state else 0x54F18F)


if __name__ == "__main__":
    unittest.main()
