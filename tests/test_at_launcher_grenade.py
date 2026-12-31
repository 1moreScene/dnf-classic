"""重新执行同版 EXE 并检查角色、分离和量子爆弹的原始采样，校验女枪炮师按需挂载的 NPK。"""
import json
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from at_launcher_grenade_evidence import Archive, REPORT, ROOT, SOURCE, report
from at_launcher_resources import parse, verify
from verify_client_resources import check_audio


class AtLauncherGrenade(unittest.TestCase):
    """从原始素材重建记录，Rust 回放消费同一份记录。"""

    def test_executable(self):
        """同时检查发射者与接收者、等级、职业、模式，以及各子弹的落点差异。"""
        actual = report(Archive.open(SOURCE), Archive.open(ROOT / "dnf-client/Script.pvf"))
        self.assertEqual(actual, json.loads(REPORT.read_bytes()))
        self.assertEqual(len(actual["shots"]), 24)
        self.assertEqual(len(actual["uranium"]), 24)
        self.assertEqual(len(actual["gates"]), 16)
        self.assertEqual([(s["index"], s["skill"], s["key"], s["hold_ms"]) for s in actual["apcs"]],
                         [(25619, 75, "a", 30), (25620, 75, "a", 30),
                          (25621, 75, "a", 500), (25621, 45, "d", 50)])
        self.assertTrue(all(not {48012, 22206, 22260, 22261}.intersection(s["limits"])
                            for s in actual["apcs"]))
        for s in actual["shots"]:
            base, fixed, lift = s["level"]
            _, _, lo, hi, count = s["static"]
            self.assertEqual(s["parameter"], fixed * 100 // base)
            self.assertEqual(bytes(s["data"]), struct.pack("<hhBHH", base - 100, lift, count, lo, hi))
            self.assertEqual(s["index"], 22260 if s["job"] == 5 else 22240)
            if s["rank"] == 1 and s["mode"] == "dungeon":
                batch = actual["sub"][f'{s["job"]}_{int(s["right"])}']
                self.assertEqual(len(batch), count)
                self.assertEqual([c["order"] for c in batch if c["bomb"]],
                                 [0, 4] if s["job"] == 5 else [0, 2])
                for i, child in enumerate(batch):
                    self.assertEqual(child["index"], s["index"] + 1)
                    self.assertEqual(child["order"], i)
                    self.assertEqual(bytes(child["data"]), struct.pack("<ihh", s["parameter"], base - 100, lift))
        for s in actual["uranium"]:
            level, direct = s["level"], int(s["right"])
            self.assertEqual(s["voice"], "R_FG_BIGBOMB" if s["job"] == 5 else "R_GN_URANIUM")
            self.assertEqual(s["cursor"][2:4], s["static"][4:6])
            self.assertEqual(s["warning"][5:], [22206, s["rank"], 0, direct, 200, 12])
            self.assertEqual(bytes(s["data"]), struct.pack("<BHHH", direct, level[6], level[0], level[5]))

    def test_installed(self):
        """按当前挂载清单重查 NPK 内的真实路径与正文，并确认共用图、声没有再装一份。"""
        root = ROOT / "dnf-client"
        for group in ("resources", "audio"):
            sample = group == "audio"
            at = json.loads((root / f"at_launcher-{group}.json").read_bytes())
            shared = json.loads((root / f"gunner-launcher-{group}.json").read_bytes())
            verify(root, at, sample)

            def entries(manifest):
                """统一比较两种清单的虚拟路径。"""
                return {(item if sample else item["path"]).lower() for p in manifest["packages"]
                        for item in p["entries"]}

            self.assertFalse(entries(at) & entries(shared))
            if sample:
                database = (ROOT / "crates/client/src/audio/database.rs").read_text()
                mounted = [json.loads(path.read_bytes()) for path in root.glob("*audio*.json")
                           if path.name == "audio-resources.json" or path.name in database]
                errors = []
                check_audio(root, mounted, errors)
                self.assertIn("at_launcher-audio.json", database)
                self.assertFalse([e for e in errors if any(t in e for t in at["tags"])
                                  or any(path in e for path in entries(at))])
                self.assertTrue({"R_FG_BIGBOMB", "FG_LANCER", "FG_ATRIGGER_FULL", "MIRACLE_BUFF"}
                                .issubset(at["roots"]))
            else:
                ghost = json.loads((root / "ghost-resources.json").read_bytes())
                pvf = Archive.open(root / "Script.pvf")
                for i in (1, 2):
                    layer = ("character/gunner/effect/animation/subweapon/laserrifleeffect/"
                             f"laserriflefullcharge{i}.ani")
                    self.assertIn(layer, {item["path"] for item in shared["scripts"]})
                    for ref in parse(pvf.read(layer))["image_paths"]:
                        self.assertIn("sprite/" + ref["text"].lower(), entries(ghost))
                for entry in ("diagnostics/action.rs", "dungeon/combat.rs"):
                    self.assertIn('"ghost-resources.json"', (ROOT / "crates/client/src" / entry).read_text())
                scripts = set(at["scripts"])
                self.assertIn("passiveobject/character/gunner/particle/atstingersub.ptl", scripts)
                self.assertIn("passiveobject/character/gunner/attackinfo/atstinger.atk", scripts)
                self.assertTrue({f"passiveobject/common/particle/fireexplosionparticle{i}.ptl"
                                 for i in range(1, 5)}.issubset(scripts))


if __name__ == "__main__":
    unittest.main()
