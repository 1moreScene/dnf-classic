"""驱动场景粒子回归，核对实际归档的可见序列、离屏发射器与批量回收。"""
from pathlib import Path
import re
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[1]


class ParticleSceneLifetime(unittest.TestCase):
    """同机计时只供比较，回归只约束粒子、种子、时钟和资源回收。"""

    def test_scene(self):
        """固定 PTL 与帧序列，执行短边界、怪物追加、缓存共享和两分钟连续场景。"""
        result = subprocess.run(
            ["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "test",
             "--offline", "--locked", "-p", "dnf-game", "--lib", "particle_scene::tests",
             "--", "--include-ignored", "--nocapture", "--test-threads=1"],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            timeout=900, text=True, encoding="utf-8", errors="replace",
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        line = re.search(r"particle-scene generated=.*", result.stdout)
        self.assertIsNotNone(line, result.stdout)
        print(line.group())
        stats = {key: int(value) for key, value in re.findall(r"([a-z_]+)=(\d+)", line.group())}
        self.assertEqual((stats["generated"], stats["peak"], stats["burst_count"]), (12000, 136, 40960))
        self.assertEqual((stats["digest"], stats["seed"]), (7402220056072579953, 835449129))
        # 此死亡碎片的原始寿命为 3000 毫秒，离屏时每 50 毫秒发射一次。
        self.assertEqual((stats["hidden_peak"], stats["hidden_end"]), (3000 // 50, 0))


if __name__ == "__main__":
    unittest.main()
