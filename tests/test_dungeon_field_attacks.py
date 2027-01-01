"""从原版 MAP 逐行追踪 ACT 明示创建及攻击资源。静态候选不等同于已执行或已经命中。"""
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import unittest

from reference_ani import parse
from reference_pvf import Archive, CITRIS_SHA256

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from audit_death_actions import BLOCK, placements, registry, relative
from version_manifest import load_sources

EVIDENCE = ROOT / "docs/pvf-script/evidence"


def map_objects(pvf):
    """以登记表为边界，特殊行内的内容物和地狱派对不另计 MAP 主体。"""
    rows = defaultdict(lambda: (Counter(), Counter()))
    for number, path in registry(pvf, "map").items():
        if path.endswith(".map"):
            for block in BLOCK.finditer(pvf.read(path).decode("cp949", "replace")):
                if block[1].endswith("passive object"):
                    group = int(block[1] == "special passive object")
                    for _, index in placements(block.group()):
                        rows[index][group][number] += 1
    return rows


def scan(pvf, registry_paths, roots):
    """按 OBJ 和 ACT 的实际引用遍历。只统计声明动画的攻击框，不把销毁 PTL 的贴图当作主体。"""
    scripts, boxes, children, particles, warnings = {}, {}, defaultdict(list), {}, set()
    pending = list(roots)
    while pending:
        index = pending.pop()
        if index in scripts:
            continue
        files = [registry_paths[index]]
        seen = set()
        scripts[index], boxes[index] = {}, {}
        while files:
            path = files.pop()
            if path in seen:
                continue
            seen.add(path)
            raw = pvf.read(path)
            if path.endswith(".ani"):
                frames = [[b["value"]["value"] for b in f["boxes"] if b["code"] == 15]
                          for f in parse(raw)["frames"]]
                if any(frames):
                    boxes[index][path] = frames
                continue
            text = " ".join(raw.decode("cp949", "replace").split())
            scripts[index][path] = text
            for name in re.findall(r"`([^`]+\.(?:ani|atk|act))`", text, re.I):
                files.append(name.lower() if name.lower().startswith("passiveobject/") else relative(path, name))
            for command in re.findall(r"\[CREATE PASSIVEOBJECT\] (.*?) \[/CREATE PASSIVEOBJECT\]", text):
                child = int(re.search(r"\[INDEX\] (\d+)", command)[1])
                children[index].append(child)
                pending.append(child)
                motion = re.search(r"\[PARTICLE FILENAME\] `([^`]*)`", command)[1]
                if motion.strip():
                    particles[index, child] = " ".join(pvf.read(relative(path, motion)).decode("cp949").split())
                if "[WARNING MARK]" in command:
                    warnings.add((index, child))
    return scripts, boxes, children, particles, warnings


class DungeonFieldAttacks(unittest.TestCase):
    """对照原档、地图登记结果和同版本工厂证据，复核可由场地创建的攻击。"""

    @classmethod
    def setUpClass(cls):
        """整组只展开一次原档，不依赖编译产物。"""
        pvf = Archive.open(load_sources()["client"] / "Script.pvf")
        if hashlib.sha256(pvf.data).hexdigest() != CITRIS_SHA256:
            raise ValueError("需要 Citris-60 原版 Script.pvf")
        cls.pvf = pvf
        cls.paths = registry(pvf, "passiveobject")
        cls.rows = map_objects(pvf)
        cls.files, cls.boxes, cls.children, cls.particles, cls.warnings = scan(pvf, cls.paths, cls.rows)

    def delays(self, owner, filename):
        """逐帧读取显式 DELAY。没有 DELAY 的末帧单独保留。"""
        frames = parse(self.pvf.read(relative(self.paths[owner], filename)))["frames"]
        return [next((p["value"]["value"] for p in f["parameters"] if p["code"] == 12), None)
                for f in frames]

    def test_placements(self):
        """逐项核对普通行、特殊行、地图编号集合和 OBJ 路径。"""
        with (EVIDENCE / "dungeon-objects.tsv").open(encoding="utf8") as stream:
            ledger = {int(r["OBJ"]): r for r in csv.DictReader(stream, delimiter="\t")}
        self.assertEqual(self.rows.keys(), ledger.keys())
        for index, groups in self.rows.items():
            row = ledger[index]
            self.assertEqual(row["OBJ路径"], self.paths[index])
            for label, counts in zip(("普通", "特殊"), groups):
                self.assertEqual(int(row[label + "行"]), sum(counts.values()), index)
                self.assertEqual(row[label + "MAP"], ",".join(map(str, sorted(counts))) or "-", index)

    def test_candidates(self):
        """声明表含附层、外部触发行为和自定义槽。未知原生派生不能据此认定无攻击。"""
        roots = self.rows.keys()
        descendants = self.files.keys() - roots
        atk = {i for i, files in self.files.items() if any(f.endswith(".atk") for f in files)}
        boxes = {i for i, paths in self.boxes.items() if paths}
        self.assertEqual((len(roots), len(descendants)), (548, 24))
        self.assertEqual((len(self.children), sum(map(len, self.children.values()))), (33, 39))
        self.assertEqual(roots & atk & boxes, {
            236, 237, 261, 262, 263, 264, 268, 270, 340, 829, 859, 866, 881, 882, 883, 890,
            1014, 1016, 1017, 1018, 1027, 1028, 1032, 1037, 1045, 1057, 1058, 1059, 1060,
            1063, 8018, 8107, 8458, 8550,
        })
        self.assertEqual(descendants & atk & boxes,
                         {8064, 8847, 8105, 40008, 8146, 8498, 8549, 8568, 8444, 8664, 8642})
        self.assertEqual(atk - boxes, {342, 1061, 8238, 8239})
        self.assertEqual(boxes - atk, {818, 8647, 8648, 8649, 8650})
        self.assertEqual(self.warnings, {(8104, 8105), (8487, 8498)})
        self.assertEqual(self.particles, {
            (8443, 8444): "[life time] 200",
            (8665, 8664): "[life time] 9000 [landing type] `[stop]`",
        })
        factory = json.loads((EVIDENCE / "passive-lifecycle-exe.json").read_text(encoding="utf8"))
        self.assertEqual(factory["pvf_sha256"], CITRIS_SHA256)
        self.assertTrue({8458, 8442, 8443, 8444, 8671, 8665, 8664, 8642}
                        <= set(factory["allocated_constructors"]["0x5edff0"]))

    def test_ice_stuck(self):
        """执行冰面的完整命中行为。STUCK 跳过 +290，仍需重置历史并请求自定义动作零。"""
        from reference_passive_action import PassiveActionMachine
        from reference_object_compiler import ActionCompiler
        from test_ridge_snowball import install_groups
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI

        self.assertEqual(PassiveActionMachine().factory(8018), 0x610BEA)
        self.assertEqual(PassiveActionMachine().read(0xD4CB04 + 0x268), 0x4AA6D0)
        self.assertEqual({i for i, files in self.files.items()
                          if any("[ON ATTACKSUCCESS]" in v.upper() for v in files.values())}, {8018, 8105})
        self.assertEqual(sum(self.rows[8018][0].values()), 5)
        self.assertEqual(set(self.rows[8018][0]), {9202, 9204, 9207})
        self.assertEqual(self.delays(8018, "animation/IceFieldReset.ani"), [1500] + [100] * 8)
        reset, = [v for p, v in self.files[8018].items() if p.endswith("/icefieldreset.act")]
        self.assertIn("[FRAME] 8 8", reset)
        self.assertIn("[SET ACTION] [CUSTOM] 1 [NOW]", reset)
        path, = [p for p in self.files[8018] if p.endswith("/icefield.act")]
        lines = self.pvf.read(path).decode("cp949").splitlines()
        tokens = lines[lines.index("[TRIGGER]"):]
        groups = ActionCompiler().compile(*(int(v) if v.isdigit() else v for v in tokens))
        self.assertEqual(groups[-1], (0x60, [(16, 2), (18, 10, 0, 0, 11)]))
        for control in [True, False]:
            for stuck in [True, False]:
                m = PassiveActionMachine()
                install_groups(m, groups)
                m.write(0x10DC134, int(control))
                m.write(m.obj + 0x158, 1)
                # 只隔离 RTTI 类型转换。主体可转 IRDCollisionObject 和 CNRDPassiveObject，
                # 不可转为 FC6874 的 IRDActiveObject。下列回调记录调用次序和参数。
                m.cpu.mem_write(0xC5BA03, bytes.fromhex("8b442404 817c2410 7468fc00 7502 31c0 c3"))
                for off, argc in ((0x290, 1), (0x1AC, 0), (0x2A0, 5), (0x2A4, 0)):
                    m.stub(m.read(0xD4CB04 + off), argc, argc)
                m.write(m.stack + 12, 0, int(stuck))
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 64)
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_EDI, m.obj)
                m.run(0x4F952D, 0x4F9554)
                self.assertEqual((0x4FA2E0, m.obj, [m.obj]) in m.log, not stuck)
                calls = [(pc, args) for pc, obj, args in m.log if obj == m.obj
                         and pc in (0x43E6F0, 0x4FC5B0, 0x4FD040)]
                self.assertEqual(calls, [(0x43E6F0, []), (0x4FC5B0, [2, 0, 0, 0, 0]),
                                         (0x4FD040, [])] if control else [])
                self.assertEqual(m.packet, [0x33, 1, 0xF001, 7, 0, 0, 0, 0, 1, 0xF001, 7] if control else [])

    def test_mine_stuck(self):
        """独立执行两种地雷的 +268，确认报警切换在 STUCK 与正常命中时接收相同动画。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_EIP

        self.assertEqual(sum(self.rows[340][0].values()), 19)
        self.assertEqual(set(self.rows[340][0]), {*range(7001, 7007), 31016})
        self.assertEqual(self.delays(340, "Animation/MinePressureActive.ani"), [500, None])
        self.assertEqual(self.delays(30043, "../../ThrowItem/Animation/BombMineActive.ani"),
                         [200, 200, 600, None])
        self.assertEqual(self.delays(40002, "Animation/FireExplosion.ani"), [400])
        for index, caller in [(340, 0x610A5B), (30043, 0x6166BB),
                              (40002, 0x6188B4), (30044, 0x6166F5)]:
            self.assertEqual(PassiveActionMachine().factory(index), caller)
        for n, params in [(340, "40002 100"), (30043, "30044 0")]:
            raw = self.pvf.read(self.paths[n]).decode("cp949")
            self.assertIn(f"[int data] {params} [/int data]", " ".join(raw.split()))
        for index, vt, entry in [(340, 0xDAD09C, 0x60D690), (30043, 0xD57A4C, 0x5F0E80)]:
            for stuck in [True, False]:
                m = PassiveActionMachine()
                self.assertEqual(m.read(vt + 0x268), entry)
                m.write(m.obj, vt)
                m.write(m.obj + 0xF4, m.slots)
                m.write(m.slots, m.action, m.last)
                callbacks = [(0x108, 1), (0x104, 10)] if index == 340 else [(0xFC, 1)]
                for off, argc in callbacks:
                    m.stub(m.read(vt + off), argc, argc)
                m.call(entry, m.obj, m.slots, int(stuck))
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                expected = ([(0x4A7C50, [m.action]), (0x4A8C30, [100, m.last, *([0] * 7), 1])]
                            if index == 340 else [(0x4A9E60, [m.action])])
                self.assertEqual([(pc, args) for pc, obj, args in m.log if obj == m.obj], expected)

    def test_mine_end(self):
        """执行报警结束和移除回调。保留原版控制权分支，逐次核对子物件请求和注销顺序。"""
        from reference_passive_action import PassiveActionMachine

        for index, vt in [(340, 0xDAD09C), (30043, 0xD57A4C)]:
            raw = self.pvf.read(self.paths[index]).decode("cp949").splitlines()
            at = raw.index("[int data]") + 1
            child, level = map(int, raw[at:at + 2])
            for ended, control, direction in [(False, True, 0), (True, False, 0),
                                               (True, True, 0), (True, True, 1)]:
                m = PassiveActionMachine()
                m.write(m.obj, vt)
                m.write(m.obj + 0xF4, m.slots)
                m.write(m.slots, m.action, m.last)
                m.write(m.obj + (0x884 if index == 340 else 0x87C), child, level, 0)
                # 为两类提供相同的投放者。340 总是取本体，30043 的 6B704E 优先使用 +528。
                creator = m.custom if direction else 0
                m.write(m.obj + 0x528, creator)
                m.write((m.last if index == 340 else m.action) + 0x168, 0x20 if ended else 0)
                m.stub(0x4AAE90, 0)
                m.stub(0x4A8E70, 0, result=int(control))
                m.stub(0x4A6B90, 0, result=m.action)
                m.stub(0x4ABA40, 1, 1)
                # 保留 +2CC 的 4FA8F0，检查方向 4 是否在 4FA927 替换成父对象的实际方向。
                for off, result in [(0x174, 0), (0x68, 1), (0xCC, direction),
                                    (0x98, 745), (0x9C, 123), (0xA0, 0)]:
                    m.stub(m.read(vt + off), 0, result=result)
                m.stub(0x4FA3A0, 0, 12)
                owner = creator if creator and index == 30043 else m.obj
                create = (0x4FA3A0, [owner, child, level, 745, 123, 0, direction, 0, 0, 0, 0, 0])
                m.call(m.read(vt + 0x194), m.obj)
                expected = [(0x4ABA40, [0])]
                if index == 340:
                    expected.insert(0, create)
                    # 60D686 标记已投放。下一次更新还看见结束帧也不会重复创建。
                    m.call(m.read(vt + 0x194), m.obj)
                self.assertEqual([(pc, args) for pc, _, args in m.log if args],
                                 expected if ended and control else [])
                if index != 30043 or not ended:
                    continue
                # 5F0D90 请求移除后，另执行 +168 自身被移除的回调。
                m.log.clear()
                m.stub(0x4ADA00, 1)
                m.call(m.read(vt + 0x168), m.obj, m.obj)
                self.assertEqual([(pc, args) for pc, _, args in m.log if args], [create] if control else [])

    def test_ground_and_totem(self):
        """核对地面攻击重置命令、图腾本体的五秒冰冻和光环的三秒水属性攻击。"""
        self.assertEqual(self.rows[8458][0], {12001: 8, 12004: 25, 12010: 8, 12011: 8})
        self.assertEqual(self.rows[8442][0], {16010: 1, 16016: 1})
        pond = " ".join(self.files[8458].values())
        self.assertIn("[FRAME] 0 1", pond)
        self.assertIn("[ATTACKRECT] [RESET]", pond)
        self.assertIn("[damage] 100", pond)
        self.assertIn("[bleeding]` 30 28 3000 60", pond)
        pond_frames, = self.boxes[8458].values()
        self.assertEqual(pond_frames, [[[-29, -10, -14, 62, 20, 36]], [[-25, -10, -11, 52, 20, 29]]])
        self.assertEqual((self.children[8442], self.children[8443]), ([8443], [8444]))
        totem = " ".join(self.files[8442].values())
        self.assertIn("[+] 5000 [<=] [GET TIME]", totem)
        self.assertIn("[freeze]` 100 30 3000", totem)
        self.assertIn("[+] 3000 [<=] [GET TIME]", " ".join(self.files[8443].values()))
        attack = " ".join(self.files[8444].values())
        self.assertNotIn("[basic action]", attack)
        self.assertIn("[damage] 200", attack)
        self.assertIn("[water element]", attack)
        pulse_frames, = self.boxes[8444].values()
        self.assertEqual(pulse_frames, [[
            [-123, -45, -1, 255, 90, 24],
            [-221, -10, -2, 444, 20, 24],
            [-181, -15, -1, 360, 30, 24],
        ]])

    def test_screaming_cave(self):
        """悲鸣洞穴的移动阵与两次定点血柱均有独立的攻击框和异常声明。"""
        self.assertEqual(self.rows[8671][0], {6804: 1})
        self.assertEqual([self.children[i] for i in (8671, 8665, 8664)], [[8665], [8664], [8642, 8642]])
        magic = " ".join(self.files[8664].values())
        self.assertIn("[damage] -300", magic)
        self.assertIn("[stun]` 50 50 6000", magic)
        self.assertIn("[stun]` 100 60 10000", magic)
        magic_frames, = self.boxes[8664].values()
        self.assertEqual(magic_frames, [[[-106, -15, -5, 207, 32, 9]]] * 12)
        blood = " ".join(self.files[8642].values())
        self.assertIn("[damage] 0", blood)
        self.assertIn("[bleeding]` 50 0 5000 500", blood)
        frames, = self.boxes[8642].values()
        self.assertEqual([len(f) for f in frames], [1, 1, 1, 1, 1, 1, 0])
        self.assertEqual(frames[0][0], [-20, -10, -6, 40, 20, 74])


class DungeonFieldReplay(unittest.TestCase):
    """运行同一版本的动作、命中、两席收发与生命周期回归。"""

    def test_runtime(self):
        """保留地图行、原工厂和角色的实际受击入口，连同相邻机关一起回放。"""
        subprocess.run([
            "cargo", "--config", "profile.test.package.dnf-game.opt-level=0",
            "--config", "profile.test.package.dnf-client.opt-level=0",
            "test", "--locked", "--offline", "--no-fail-fast", "-p", "dnf-game",
            "-p", "dnf-client", "--lib", "--", "--include-ignored", "map_attacks::", "charnak_totem",
            "sky_flash_party", "noirpera_stone_party", "falling_stone", "underfoot_tripwire_children",
            "noirpera_trident_contact", "monster_slot_300_huntress_remote",
            "monster_salvo_peer", "white_land_and_palace_attacks", "floating_castle_ice",
            "vehemos_digestive", "particle_scene::", "charnak_map_rows",
            "ridge_snowball", "snow_warning", "ridge_snow_limits", "palace_object_",
            "purgatory_rocks", "breakable_ice_field", "fallen_bookcase_trap", "map_repeat::", "breakable_pressure",
            "monster_pressure_after_stuck",
        ], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
