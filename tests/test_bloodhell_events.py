"""天帷禁地的两类活动声明、封印队伍和参考服房间取样。"""
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from noirpera_apc_audit import script_path, section
from noirpera_event2_evidence import Archive, event_readers, registry
from exe_disasm import load_pe

CARGO = ["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
         "test", "--locked", "--offline", "-p"]


class BloodHellEvents(unittest.TestCase):
    """按原 PVF 和原 x86 解析分支核对，再走频道和两席战斗。"""

    @classmethod
    def setUpClass(cls):
        """保留实际的入口脚本和 MAP 注册表。"""
        cls.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.maps = registry(cls.pvf, "map")
        cls.dgn = cls.read(registry(cls.pvf, "dungeon")[27])

    @classmethod
    def read(cls, path):
        """使用独立读取器获取原文。"""
        return cls.pvf.read(path).decode("cp949")

    def test_native_events(self):
        """执行 8AD0A8、8ACF69，向量复制、权重与空表判断保留原指令。"""
        for kind, tag, values in [
            (1, "event monster", [2, 8000, 61727, 1, 300, 80, 1]),
            (2, "event monster2", [2, 6000, 61459, 1, 300, 1, 1]),
        ]:
            block = list(map(int, section(self.dgn, tag).split()))
            self.assertEqual(block, values)
            result = event_readers([[block]])[kind-1]
            self.assertEqual(result["kind"], kind)
            self.assertEqual(result["stages"], [
                dict(input=block, accepted=True, header=block[:2], entries=[block[2:]], total_weight=300)
            ])
        for i in (*range(6001, 6021), 60025):
            points = section(self.read(self.maps[i]), "event monster position").split()
            self.assertEqual(len(points), 12, i)

    def test_hell_groups(self):
        """从门的三元组和原队伍表交叉核对全部候选，保留同模板重复成员。"""
        source = self.read(self.maps[60025])
        body = re.search(r"`\[hellparty\]`(.*?)`\[/hellparty\]`", source, re.S)[1]
        cells = list(map(int, body.split()))
        self.assertEqual(list(zip(cells[::3], cells[1::3], cells[2::3], strict=True)),
                         [(i, 20, 1) for i in (141, 4, 57, 146, 147, 148, 143, 145)])
        groups = {int(index): (grade, list(map(int, members.split())))
                  for index, grade, members in re.findall(
                      r"\[group index\]\s*(\d+)\s*\[group\]\s*`([A-E])`(.*?)\[/group\]",
                      self.read("etc/hellparty.etc"), re.S)}
        for group, grade, member, count in [
            (141, "C", 20609, 3), (4, "C", 617, 3), (57, "C", 25618, 2),
            (146, "B", 20609, 5), (147, "B", 25618, 4), (148, "B", 617, 5),
            (143, "A", 20609, 7), (145, "A", 617, 7),
        ]:
            self.assertEqual(groups[group], (grade, [member, 1] * count))

    def test_apc_keys(self):
        """从 Event.ai、Action.ai 的实际返回和导入枚举 KEY，移动策略的数字返回不参与。"""
        paths = registry(self.pvf, "aicharacter")
        for index, keys in [
            (617, {"upper", "diehard", "x", "jumpattack", "aircombo", "gore"}),
            (20609, {"light", "cross", "hammer", "x"}),
            (25618, {"corona", "count", "sliding", "x"}),
        ]:
            owner = paths[index]
            text = self.read(owner)
            inputs = re.findall(r"`([^`]*)`", section(text, "key stream"))
            files = dict(zip(inputs[::2], inputs[1::2], strict=True))
            queue = re.findall(r"`([^`]*)`", section(text, "ai pattern"))[::2]
            used, seen = set(), set()
            while queue:
                path = script_path(owner, "ai", queue.pop())
                if path in seen:
                    continue
                seen.add(path)
                code = self.read(path)
                queue.extend(re.findall(r"\[import ai\]\s*`([^`]+)`", code, re.I))
                used.update(re.findall(r"\[return str\]\s*`([^`]+)`", code, re.I))
                for n in re.findall(r"\[return\]\s*(\d+)", code, re.I):
                    used.add(inputs[int(n)*2])
            self.assertEqual(used, keys)
            for name in used:
                self.assertIn("[input]", self.read(script_path(owner, "key", files[name])))

    def test_apc_request_paths(self):
        """静态复核五个按键对应的 AIC 快捷栏、SKL、原请求和状态入口。此项不执行职业状态。"""
        raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")

        def word(address):
            """按原映像虚拟地址定位 32 位表项。"""
            return struct.unpack_from("<I", raw, offset(address))[0]

        paths = registry(self.pvf, "aicharacter")
        for apc, school, slots in [
            (20609, "priest", [("a", 22, 10, "DivineLight"), ("d", 43, 20, "BladeOfPureWhite"),
                               ("f", 74, 3, "HammerOfContrition")]),
            (25618, "atgunner", [("s", 28, 9, "RobotEz8"), ("a", 79, 8, "G1")]),
        ]:
            quick = list(map(int, section(self.read(paths[apc]), "quick skill").split()))
            skills = dict(re.findall(r"(\d+)\s*`([^`]+)`", self.read(f"skill/{school}skill.lst")))
            for key, skill, level, file in slots:
                i = "asdfgh".index(key) * 2
                self.assertEqual(quick[i:i+2], [skill, level])
                self.assertEqual(skills[str(skill)].lower(), f"{school}/{file}.skl".lower())
                self.assertIn(f"`{key}`", self.read(script_path(paths[apc], "key", f"{key}.key")))
        # 22、28 通过循环查询，另外三个由立即数直接传入职业入口。
        self.assertEqual(word(word(0x76704B) + 4*4), 22)
        self.assertEqual(word(word(0x722D14) + 4), 28)
        for address, skill in [(0x767F7A, 43), (0x769B1D, 74), (0x725A50, 79)]:
            self.assertEqual(raw[offset(address):offset(address)+2], bytes((0x6A, skill)))
        for address, state in [(0x7672CA, 10), (0x767FAD, 36), (0x769B50, 41),
                               (0x722E05, 29), (0x725D2C, 10)]:
            self.assertEqual(raw[offset(address):offset(address)+2], bytes((0x6A, state)))
            self.assertEqual(word(address + 6), 0x2A0)
        self.assertEqual(word(0x77946C + (36-6)*4), 0x76F60E)
        self.assertEqual(word(0x77946C + (41-6)*4), 0x770979)
        self.assertEqual(word(0x71A28C + (29-6)*4), 0x7113B7)
        self.assertEqual(word(0x711431), 60003)
        self.assertEqual(word(0x7000F5), 22247)
        self.assertEqual(registry(self.pvf, "monster")[60003], "monster/gunner/robot/ez8.mob")
        self.assertEqual(registry(self.pvf, "passiveobject")[22247], "passiveobject/character/gunner/g1.obj")
        table = word(0x77B370)
        name = offset(word(word(table - 4) + 12) + 8)
        self.assertEqual(raw[name:raw.index(b"\0", name)], b".?AVCNDivineLight@@")

    def test_runtime(self):
        """重放王者级自爆确认与过门、种子、活动启停、折返，以及八组守护者和 APC 的双端清场。"""
        subprocess.run(CARGO + ["dnf-server", "--", "bloodhell_events::", "bloodhell_room_random"],
                       cwd=ROOT, check=True)
        subprocess.run(CARGO + ["dnf-game", "--lib", "--", "bloodhell_apc_",
                                "bloodhell_hell_party_seal", "bloodhell_event_last_action",
                                "--nocapture"], cwd=ROOT, check=True)

    def test_event_combat(self):
        """活动一按普通摆放行检测左右攻击和自然起招，活动二模拟 102 号专用位置接收。"""
        cases = [[27, room, row, index, 39, 0] for room in (6008, 60025)
                 for row, index in ((3, 61727), (102, 61459))]
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            (path / "cases.json").write_text(json.dumps(cases), encoding="utf-8")
            subprocess.run(CARGO + ["dnf-game", "--lib", "monster_action_audit", "--", "--ignored"],
                           cwd=ROOT, env=dict(os.environ, MONSTER_AUDIT=temp, BLOODHELL_PROBES="1"), check=True)
            rows = list(map(json.loads, (path / "combat.jsonl").read_text(encoding="utf-8").splitlines()))
        self.assertEqual([row["case"] for row in rows], cases)
        for goblin, event in zip(rows[::2], rows[1::2], strict=True):
            slot, = goblin["slots"]
            self.assertEqual(slot["slot"], 0)
            self.assertEqual([play["exited"] for play in slot["plays"]], [True, True])
            self.assertTrue(any(0 in probe["states"] for probe in [goblin["natural"], *goblin["probes"]]))
            self.assertEqual(event["slots"], [])


if __name__ == "__main__":
    unittest.main()
