"""从原始 MOB、ACT、OBJ 和 EXE 区分非伤害接触、延后攻击及其注销条件。"""
import hashlib
import json
import re
import struct
import unittest

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP

from reference_passive_action import PassiveActionMachine
from reference_object_compiler import ActionCompiler, original_jump
from test_ridge_snowball import install_groups
from test_dungeon_field_attacks import (
    Archive, CITRIS_SHA256, EVIDENCE, load_sources, parse, registry, relative, scan,
)


class MonsterSupportObjects(unittest.TestCase):
    """只读取固定原档和工厂记录，运行时验证另由怪物房间回放负责。"""

    @classmethod
    def setUpClass(cls):
        """同一物件的 ACT 和 ANI 只解析一次，连同子物件按实际脚本路径展开。"""
        cls.pvf = Archive.open(load_sources()["client"] / "Script.pvf")
        if hashlib.sha256(cls.pvf.data).hexdigest() != CITRIS_SHA256:
            raise ValueError("需要 Citris-60 原版 Script.pvf")
        cls.mobs = registry(cls.pvf, "monster")
        objects = registry(cls.pvf, "passiveobject")
        roots = (267, 8061, 8125, 8560, 8562, 8581, 8595, 8606, 8616, 8623, 8637, 8672, 8674, 8675, 8676,
                 8869, 24001, 30022, 30026, 30030, 30064, 30391, 30401, 30513, 30517, 30520, 30521,
                 30522, 30525, 30534, 30570, 48012, 48013, 48043, 50590)
        cls.files, cls.boxes, cls.children, _, _ = scan(cls.pvf, objects, roots)
        cls.body = {n: " ".join(files.values()) for n, files in cls.files.items()}

    def read(self, path):
        """仅归一空白，不重写标签或替换缺失指令。"""
        return " ".join(self.pvf.read(path).decode("cp949", "replace").split())

    def action(self, mob, slot):
        """两类动作列表均保留原槽顺序，兼容原档里首尾标签写法不一致的 Tele。"""
        path = self.mobs[mob]
        group = re.search(r"\[(?:attack action|action list)\] (.*?)\[/(?:attack action|action list)\]",
                          self.read(path), re.I)
        name = re.findall(r"`([^`]*)`", group[1])[slot]
        return relative(path, name)

    def test_factory(self):
        """实际运行 610710 到分配点并读取后续构造调用，核对原工厂表。"""
        records = json.loads((EVIDENCE / "passive-lifecycle-exe.json").read_text())
        constructors = {n: int(addr, 16) for addr, ids in records["allocated_constructors"].items() for n in ids if n in self.files}
        decoder = Cs(CS_ARCH_X86, CS_MODE_32)
        for index in sorted(self.files):
            machine = PassiveActionMachine()
            pc = machine.factory(index)
            target = next(i.op_str for i in decoder.disasm(machine.cpu.mem_read(pc, 60), pc)
                          if i.mnemonic == "call")
            self.assertEqual(int(target, 16), constructors[index], index)

    def test_ground_wave(self):
        """分别核对投掷威力、ACT 等级、实例固定攻击赋值和主动画结束注销。"""
        for mob in (1030, 1043):
            self.assertIn("`[passive object index]` 50590 `[power]` 0", self.read(self.mobs[mob]))
        self.assertEqual(self.read(self.action(56102, 3)).count("[INDEX] 30022 [PARTICLE FILENAME] `` [LEVEL] 0 "), 3)
        self.assertIn("[INDEX] 24001 [PARTICLE FILENAME] `` [LEVEL] 50 ", self.read(self.action(56037, 4)))
        machine = PassiveActionMachine()
        for start, end, power in [(0x5EC693, 0x5EC6BB, 0), (0x5EC974, 0x5EC9A0, 50)]:
            machine.write(machine.stack + 8, power)
            for reg, value in ((UC_X86_REG_EBP, machine.stack), (UC_X86_REG_ESP, machine.stack - 32),
                               (UC_X86_REG_ESI, machine.obj), (UC_X86_REG_ECX, machine.obj)):
                machine.cpu.reg_write(reg, value)
            machine.run(start, end)
            self.assertEqual(machine.cpu.reg_read(UC_X86_REG_ECX), struct.unpack("<I", struct.pack("<f", power))[0])
        machine.stub(0x4AAE90, 0)
        destroy = machine.read(0xD4CB04 + 0x170)
        machine.stub(destroy, 1, 1)
        machine.write(machine.obj + 0xD8, machine.action)
        for flag, expected in [(0, []), (0x20, [[0]])]:
            machine.log.clear()
            machine.write(machine.action + 0x168, flag)
            machine.call(0x6091F0, machine.obj)
            self.assertEqual([args for pc, _, args in machine.log if pc == destroy], expected)

    def test_contacts(self):
        """ATK、攻击框和物件原生回调分别检查，避免把耐久、状态和空 ATK 算成普通伤害。"""
        for index in (267, 30022, 30030, 30517, 30521, 30522, 30570, 48013, 48043, 50590):
            self.assertNotRegex(self.body[index], r"\[(?:absolute damage|damage|weapon damage apply)\] [1-9]")
        for index, token in {
            267: "[int data] 20 5000", 30030: "`[blind]` 70 0 7000 50 10",
            30401: "[int data] 5000 300", 30513: "[attack info] `` [int data] 1000 7000 2000 30",
            30517: "[int data] 5000 3000 300", 30520: "[int data] 40 [/int data]",
            30521: "[int data] 40 60000 1500", 30522: "[int data] 6000000 300",
            30525: "[attack info] `` [int data] 5000 1000", 30534: "`[time limite]` 30000",
            30570: "`[armor break]` 70 0 6000 2", 48013: "[push aside] 600 [lift up] 300",
            48043: "[damage reaction] `[none]` [stuck] -1000",
        }.items():
            self.assertIn(token, self.body[index])
        for index in (30401, 30517, 30520, 30521, 30534, 48012, 48043):
            self.assertFalse(self.boxes[index], index)
        blade = next(iter(self.boxes[30026].values()))
        self.assertEqual(blade, [[[-79, -29, -33, 160, 58, 72]]] * 6)
        self.assertEqual(list(map(bool, next(iter(self.boxes[30391].values())))),
                         [False, True, True, True, False])
        self.assertIn("[life time] 2000", self.read("monster/new_golem/particle/stoneblade.ptl"))
        self.assertIn("[landing type] `[vanish]`", self.read("monster/dendroid/particle/seed.ptl"))

    def test_action_chain(self):
        """核对两组定时后继的真正攻击帧，以及几种没有攻击属性的 ACT。"""
        for mob, slot, indices in [(56036, 7, [8061]), (56108, 8, [8560, 8606]), (56113, 7, [8637, 8651, 8653, 8653]),
                                   (56115, 2, [8623]), (56117, 3, [8672, 8674, 8675, 8676]),
                                   (56303, 4, [30401]), (56707, 9, [8125]), (56709, 7, [8616, 8616]),
                                   (61001, 7, [48013])]:
            act = self.read(self.action(mob, slot))
            calls = re.findall(r"\[CREATE PASSIVEOBJECT\] \[INDEX\] (\d+)", act)
            self.assertEqual([int(n) for n in calls], indices, mob)
        for index in (8560, 8606):
            self.assertEqual(self.children[index], [8561, 8568])
            self.assertIn("[+] 14500 [<=] [GET TIME]", self.body[index])
            self.assertIn("[/CREATE PASSIVEOBJECT] [DESTROY]", self.body[index])
        self.assertIn("[absolute damage] 4000", self.body[8568])
        self.assertIn("[FRAME] 8 8", self.body[8568])
        self.assertIn("[DESTROY]", self.body[8568])
        for index in (8672, 8674, 8675, 8676):
            self.assertEqual(self.children[index], [8673])
            self.assertIn("[+] 5000 [<=] [GET TIME]", self.body[index])
            self.assertIn("[/CREATE PASSIVEOBJECT] [DESTROY]", self.body[index])
        self.assertIn("[damage] 500", self.body[8673])
        self.assertIn("[SET ACTION] [ATTACK] 8 [END]", self.read(self.action(56113, 7)))
        cast = self.read(self.action(56113, 8))
        self.assertIn("[ZPOS] [=<] 0", cast)
        self.assertIn("[INDEX] 30064 [PARTICLE FILENAME] `` [LEVEL] 10 [POS] 0 2 0", cast)
        self.assertIn("[weapon damage apply] 1 [attack enemy] 1 [elemental property] `[fire element]`",
                      self.body[30064])
        for index, count in [(8568, 7), (8673, 2)]:
            self.assertEqual(sum(bool(frame) for frame in next(iter(self.boxes[index].values()))), count)
        for index in (8061, 8125, 8561, 8616, 8623, 8637):
            self.assertNotIn("[attack info]", self.body[index])
        for index in (8061, 8616, 8623, 8637, 8673, 24001):
            self.assertIn("[on end of animation]", self.body[index])
        self.assertIn("[RANDOM SELECT] 403 404 406 1000 1001", self.body[8623])
        self.assertEqual(self.body[8125].count("[SUMMON MONSTER] [INDEX] 1012"), 2)
        self.assertIn("[LIMIT] 2 [IF] `time` [+] 3000", self.body[8125])
        self.assertNotIn("[DESTROY]", self.body[8125])
        self.assertNotIn("[object destroy condition]", self.body[8125])
        path = next(iter(self.boxes[8125]))
        self.assertFalse(any(box["code"] == 14 for frame in parse(self.pvf.read(path))["frames"]
                             for box in frame["boxes"]))

    def test_live_summons(self):
        """从原档截取完整召唤声明，执行 AF4320，检查编号列表、绝对坐标和跳出字段。"""
        for index, expected in {
            8125: [(1, 0, 1012, 0, 50, 0, x, 0, y, 0, 0, 0, 0, 5)
                   for x, y in ((125, 354), (434, 368))],
            8562: [(1, 2, 6, 13, 14, 50071, 15, 12, 5004, 0, 60, 0, 0, 0, 0, 0, 30,
                    0, 1, 0, 0, 0, 0, 0, 50, 0, 2, 7, 100)],
            8595: [(1, 0, 60002, 0, 60, 0, 0, 0, 0, 0, 0, 0, 0, 7, 100)],
            8623: [(1, 2, 5, 403, 404, 406, 1000, 1001, 0, 55, 0, 0, 0, 0, 0, 0,
                    0, 1, 0, 0, 0, 0, 0, 50, 0, 2, 7, 100)],
        }.items():
            parts = re.findall(r"\[SUMMON MONSTER\] .*?\[/SUMMON MONSTER\]", self.body[index])
            tokens = re.findall(r"\[.*?\]|-?\d+", " ".join(parts))
            args = [v if v.startswith("[") else int(v) for v in tokens]
            self.assertEqual(ActionCompiler().compile("[BEHAVIOR]", *args, "[/BEHAVIOR]"),
                             [(96, expected)], index)
        self.assertEqual(original_jump(bytes([0, 0, 0, 0, 50, 0, 0, 2]))[-3:],
                         [[0, 2, 0], [2, 0], [50]])
        self.assertIn("[FRAME] 4 4", self.body[8623])
        self.assertIn("[FRAME] 14 14", self.body[8595])
        self.assertIn("[SET ACTION] [CUSTOM] 1 [NOW]", self.body[8562])
        self.assertIn("[ZPOS] [<=] 0", self.body[8581])
        p = self.action(61135, 1)
        order = self.read(p)
        self.assertIn("[FRAME] 2 2 [WHICH] [ME] [DO BEHAVIOR] [CHECKUP OBJECT] 0", order)
        self.assertEqual(order.count("[CREATE PASSIVEOBJECT] [INDEX] 8581"), 1)
        self.assertIn("[LEVEL] 60 [POS] 0 0 300 [/CREATE PASSIVEOBJECT]", order)
        self.assertIn("[landing type] `[pierce]`", self.read(relative(p, "../Particle/Summon.ptl")))
        p = self.action(61135, 2)
        terms = re.findall(r"\[INDEX\] 8595 \[PARTICLE FILENAME\] `([^`]+)`", self.read(p))
        self.assertEqual(len(terms), 10)
        for name in terms:
            self.assertIn("[life time] 3000", self.read(relative(p, name)))

    def test_landing_order(self):
        """让 8581 越过地面，保留原 ACT 编译、PTL、33h、4FAB70 和 16h 写入顺序。"""
        act = next(path for path in self.files[8581] if path.endswith("/summon.act"))
        lines = self.pvf.read(act).decode("cp949").splitlines()
        compiler = ActionCompiler()
        compiler.stub(0x89A4B0, 1, 0, result=0)
        groups = compiler.compile(*(int(v) if v.isdigit() else v for v in lines[lines.index("[TRIGGER]"):]
                                    if v != "``" and v.strip()))
        ptl = self.read(relative(self.action(61135, 1), "../Particle/Summon.ptl"))
        self.assertEqual(ptl, "[x axis] [move type] `[straight line]` [move variable 1] 300 600 "
                              "[z axis] [move type] `[straight line]` [move variable 1] -300 -400 "
                              "[landing type] `[pierce]`")
        for age, z in [(1000, 1), (1004, -1), (1020, -5)]:
            m = PassiveActionMachine()
            install_groups(m, groups)
            # 空 PTL 路径和受控角色占位。给 8561 的创建接口留参数，隔离其自身的动作与分配。
            string, controller = m.obj + 0x1C000, m.obj + 0x1D000
            m.write(m.obj + 0x13000 + 0x34 * len(groups[0][1]) + 0x18, string, string + 0x1C)
            m.write(string + 0x18, 7)
            m.write(0x10DC134, controller)
            m.write(controller, 0xD4CB04)
            m.write(m.obj + 0x158, 1)
            m.write(m.obj + 0x538, 1)
            m.write(m.obj + 0xC8, m.slots)
            m.write(m.obj + 0x128, 0)
            m.write(m.action + 0x78, 0)
            m.write(m.read(m.action + 0x20) + 0xF8, 1)
            p = m.slots + 0x1000
            m.write(m.slots + 0x74, m.obj, p, 1, 0)
            m.write(p, 0xD22D94)
            data = struct.pack("<3i3H12iiH4iBiH2i", 1334, 251, 300, 1, 0, 1, 300, 600, 0, 0, -300, -400,
                               *([0] * 6), 0, 0, 0, 0, 0, 0, 0, 0, 0, 100, 100)
            m.cpu.mem_write(p + 4, data)
            m.write(p + 0xB0, 1)
            m.stub(0xBC3B90, 0, result=age)
            m.stub(0x402180, 0, result=1)
            m.stub(m.read(0xD4CB04 + 0x16C), 0, result=controller)
            m.stub(0x4F81E0, 3, result=1)
            m.stub(0x4F9130, 3)
            m.stub(0xC5BA03, 0, result=m.obj)
            m.stub(0x4FA3A0, 0, 12, result=0xFFFF)
            m.stub(0xAE3840, 1, result=0)
            # 提供房间、来源编号、召唤物编号和空附加数据缓冲。16h 字段由原函数写入。
            net, room, extra = (m.obj + n for n in (0x6000, 0x1A000, 0x1B000))
            m.write(m.obj + 0xD4, room)
            m.write(room + 0x114, room)
            m.write(m.obj + 0x7A8, 34)
            m.write(m.obj + 0x7B8, 27)
            m.stub(m.stop + 0x200, 0, result=0xF001)
            m.write(0xD4CB04 + 0x708, m.stop + 0x200)
            m.stub(0x51E7F0, 0, result=113)
            m.stub(0xC487F8, 0, result=extra + 0x100)
            m.stub(0xC5BC1F, 0)
            for off, count in [(0x2C, 1), (0x34, 2)]:
                addr = m.stop + 0x100 + off
                m.write(net + 0x100 + off, addr)
                m.stub(addr, count, count)
            for source, start, end in ((m.slots, 0x523220, 0x523457), (m.obj, 0x4A8B33, 0xAE78E6)):
                m.cpu.reg_write(UC_X86_REG_ESI, source)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 128)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.run(start, end)
                if source == m.slots:
                    self.assertEqual(m.read(p + 0xA8), z & 0xFFFFFFFF)
                    self.assertEqual(m.packet, [0x17, 2, 0xF001, 7] if z < 0 else [])
            order = [args[1] if pc == 0x4FA3A0 else args[0] for pc, _, args in m.log
                     if pc in (0x4FA3A0, m.stop + 0x108)]
            self.assertEqual(order, [0x17, 0x33, 8561, 0x16, 0x33] if z < 0 else [])
            if z < 0:
                self.assertEqual(m.packet[15:20], [0x16, 2, 0, 0xF001, 7])
                self.assertEqual(m.packet[22:27], [1, 61136, 60, 0xF001, 113])

    def test_hwaian(self):
        """两个登记的三条原槽均读同一火球攻击，延迟伤害类型与额外灼烧状态不可混用。"""
        for mob in (56418, 61007):
            for slot, name in enumerate(("Center", "Left", "Right"), 2):
                path = self.action(mob, slot)
                act = self.read(path)
                self.assertIn("[FRAME] 4 4", act)
                motion = re.search(r"\[INDEX\] 8869 \[PARTICLE FILENAME\] `([^`]+)`", act)[1]
                self.assertTrue(motion.endswith(f"Direct_{name}.ptl"))
                self.assertIn("[life time] 7000", self.read(relative(path, motion)))
        for token in ("[piercing power] 0", "[weapon damage apply] 1", "[hit info] `[burn]`",
                      "[active status] `[burn]` 30 0 5000 100 100 1 1000"):
            self.assertIn(token, self.body[8869])


if __name__ == "__main__":
    unittest.main()
