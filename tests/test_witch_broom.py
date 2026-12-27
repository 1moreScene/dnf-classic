"""扫把掌握、粉末、暗影斗篷、变异苍蝇拍和旋转扫把的原指令与 Rust 回放。"""
import json
import unittest

import reference_mage_exe
from reference_witch_broom_exe import PROOF, capture
from test_witch import cargo


class WitchBroomTests(unittest.TestCase):
    """允许单独重跑原指令组，无需打开游戏窗口。"""

    def test_original(self):
        """同版原始地址、采样次数和精确字节均以本地 DNF.exe 为准。"""
        expected = json.loads(PROOF.read_bytes())
        self.assertEqual(capture(), expected)
        self.assertEqual(sum(bool(row["packets"]) for row in expected["delivery"]), 12)
        data = json.loads((PROOF.parent / "noirpera-mage-native.json").read_bytes())
        for key in ("powder_attack", "powder_buff", "broom_velocity", "broom_input",
                    "broom_interval", "broom_landing", "broom_crash_graphics",
                    "change_hp_progress", "change_mp_progress"):
            with self.subTest(key=key):
                actual = getattr(reference_mage_exe, key)()
                self.assertEqual(json.loads(json.dumps(actual)), data[key])

    def test_game(self):
        """真实技能表、动作、双方 05/1A/15/16、连按与武器层。"""
        cargo("dnf-game", ["--lib"], "witch_broom", "noirpera_mage_powder")

    def test_client(self):
        """854×480 上按朝向核对全帧与局部刷新。"""
        cargo("dnf-client", ["--lib"], "witch_broom_desktop", "witch_weapon_and_missile_frames")


if __name__=="__main__":
    unittest.main()
