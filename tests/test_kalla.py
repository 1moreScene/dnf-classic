"""用本地真实 PVF 验证卡洛空中连续发射、命中、附身和对端收发。"""
from pathlib import Path
import subprocess
import unittest


class Kalla(unittest.TestCase):
    """核对卡洛的对象附身、叠加和回收。"""

    def test_kalla(self):
        """从空中按键和落地中断到两种投射物共用的命中回调与创建通知。"""
        result = subprocess.run(
            ["cargo", "test", "--offline", "--locked", "-p", "dnf-game", "--lib", "kalla_"],
            cwd=Path(__file__).resolve().parents[1],
            stdout=subprocess.PIPE, text=True, encoding="utf8",
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("kalla_air_three_shots_and_peer ... ok", result.stdout)
        self.assertIn("kalla_air_landing_interrupt ... ok", result.stdout)
        self.assertIn("kalla_air_shot_before_exit ... ok", result.stdout)
        self.assertIn("kalla_shadow_hit_and_peer ... ok", result.stdout)
        self.assertIn("kalla_fire_stack_and_detach ... ok", result.stdout)


if __name__ == "__main__":
    unittest.main()
