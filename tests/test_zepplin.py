"""多尼尔的真实房间、AI、双席收发和宽屏绘制。原映像的独立对照见同名测试组。"""
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


def run_tests(package, *targets):
    """只运行多尼尔用例，沿用离线锁定依赖，降低调试版大测试程序的构建开销。"""
    cmd = ["cargo", "test", "--locked", "--offline"]
    for setting in ("package.dnf-game.opt-level=0", "package.dnf-client.opt-level=0",
                    "debug=0", 'package."*".opt-level=0', "package.dnf-pvf.opt-level=1"):
        cmd.extend(("--config", f"profile.test.{setting}"))
    subprocess.run([*cmd, "-p", package, *targets, "zepplin"], cwd=ROOT, check=True)


class Zepplin(unittest.TestCase):
    """使用本地 Script.pvf 和原 IMG，测试不启动交互式客户端。"""

    def test_battle(self):
        """遍历地图摆放并通过实际 AI、碰撞、投放、发射和 NUDPCore 两席队列。"""
        run_tests("dnf-game", "--lib")

    def test_render(self):
        """854×480 宽屏离屏验证，允许通过 DNF_ZEPPLIN_FRAMES 留存帧。"""
        run_tests("dnf-client", "--lib")


if __name__ == "__main__":
    unittest.main()
