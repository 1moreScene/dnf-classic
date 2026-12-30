"""对同一批装备执行穿脱、可靠消息回放和宽屏逐层渲染。"""
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run_cases(package, *names):
    """通过正式 Rust 单元测试入口，禁止过滤器失效后以零用例通过。"""
    result = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "-p", package, "--lib", "--",
         *names, "--test-threads=2", "--nocapture"],
        cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    print(result.stdout, flush=True)
    result.check_returncode()
    for name in names:
        if name not in result.stdout:
            raise AssertionError(f"缺少用例 {name}")


class EquipmentCompletion(unittest.TestCase):
    """本次修正涉及的控制端、接收端与显示层。"""

    def test_declarations(self):
        """检查脚本中成对职业修正、通配、不同数值与跨段边界。"""
        run_cases("dnf-pvf", "equipment_completion_skill_data_pair")

    def test_battle(self):
        """逐件、整套和混穿，验证实际动画数量、枪弹副本、光束与追击者。"""
        run_cases("dnf-game", "equipment_completion", "battle_mage_peer", "battle_mage_spear",
                  "gunner_ordnance_rx78", "gunner_ammo_room_contact", "gunner_ammo_durable_contact",
                  "launcher_laser_peer", "mechanic_crisis_peer_packet")

    def test_render(self):
        """运行 854×480 离屏渲染和已有的异常挂件回归。"""
        run_cases("dnf-client", "equipment_completion_weakness_projection", "monster_status_projection")


if __name__ == "__main__":
    unittest.main()
