"""60 版受击条件与 ARA 无敌轮廓的离屏回归。"""
import itertools
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest

from test_character_action_effects import OriginalEffects
from viewport import SIZE, check_frame

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "artifacts" / "invincible"


def client_tests(filters, **env):
    """默认从当前工作区构建。允许在一次编译后用相同测试程序复测各后端。"""
    binary = os.getenv("DNF_INVINCIBLE_TEST_BINARY")
    command = [binary] if binary else [
        "cargo", "test", "--offline", "--locked", "--release", "-p", "dnf-client", "--lib", "--"
    ]
    child_env = os.environ.copy()
    child_env.pop("DNF_VERIFY_DRAW_CACHE", None)
    subprocess.run(
        [*command, *filters, "--nocapture", "--test-threads=1"], cwd=ROOT,
        env={**child_env, **env}, check=True,
    )


class InvincibleOutline(unittest.TestCase):
    """分开检查原受击门、移植的绘制参数、混合像素与性能。"""

    def test_original_receiver(self):
        """取 60 版实际主体帧，执行 +308(0)，不把这条受击查询当作原版白边入口。"""
        for kind in (0, 1, 2):
            native = OriginalEffects()
            native.load_frames([kind])
            native.armor(0, False)
            self.assertEqual(native.read_i(0xdf1844 + 0x308), 0x7a6fb0)
            native.write_i(native.obj + 0xb4, native.vector)
            for override in (None, 1, 2):
                if override is not None:
                    native.call(0x4f8d60, [1, override], receiver=native.actor)
                effective = kind if override is None else override
                for enabled, box, protected in itertools.product((0, 1), repeat=3):
                    native.call(0x7a7030, [enabled], receiver=native.actor)
                    native.write_i(native.obj + 0xb8, native.vector + 48 * box)
                    native.protect(native.actor + 0x211c, protected)
                    accepted = native.call(0x7a6fb0, [0], receiver=native.actor)
                    self.assertEqual(
                        accepted, bool(enabled and box and effective != 2 and not protected),
                        (kind, override, enabled, box, protected),
                    )

    def test_pixels(self):
        """核对当前帧的层范围、两种描边、实装技能、怪物体型和持续无敌全部取样时刻。"""
        OUTPUT.mkdir(parents=True, exist_ok=True)
        filters = [
            "invincible_", "armor_outline_pixels", "clipped_sampling_tables",
            "armor_override", "armor_receiver", "cancel_pixels", "common_skill_effects",
            "monster_armor_pixels", "temple_spirit_outline_pixels", "soulbringer_ghost_step_render",
            "breakable_fairy_effects", "breakable_fairy_change_room",
        ]
        # 画布使用 create_new 保存 PNG。每次在空目录出图，成功后再替换上一轮的结果。
        with TemporaryDirectory(dir=OUTPUT) as directory:
            client_tests(filters, DNF_INVINCIBLE_FRAMES=directory, DNF_VERIFY_DRAW_CACHE="1")
            target = Path(directory)
            sizes = json.loads((target / "vangelis.json").read_bytes())
            rows = json.loads((target / "phases.json").read_bytes())
            for image in target.glob("*.png"):
                check_frame(image)
            for file in target.iterdir():
                file.replace(OUTPUT / file.name)
        self.assertEqual(len(sizes), 4)
        self.assertTrue(all(w > 0 and h > 0 for w, h in sizes))
        for before, after in zip(sizes, sizes[1:]):
            self.assertNotEqual(before, after)
        native = OriginalEffects()
        ages = [start + dt for start in (0, 60000) for dt in range(0, 1001, 25)]
        self.assertEqual([(s, t) for s, t, _, _ in rows], list(itertools.product(range(2), ages)))
        for side, now, gray, outer in rows:
            wave = native.call(0x4a2510, [-100, 200, now, 250])
            self.assertEqual(gray, max(50, wave), (side, now))
            self.assertGreater(outer, 0, (side, now))

    def test_cost(self):
        """每组输出同屏角色的独立分位数。性能计时期间关闭逐帧完整重绘检查。"""
        OUTPUT.mkdir(parents=True, exist_ok=True)
        path = OUTPUT / "cost.json"
        path.unlink(missing_ok=True)
        client_tests(["invincible_benchmark", "--ignored"], DNF_INVINCIBLE_REPORT=str(path))
        report = json.loads(path.read_bytes())
        self.assertEqual(tuple(report["size"]), SIZE)
        for key in ("normal", "invincible"):
            self.assertGreater(report[key]["render"]["median"], 0)
            self.assertGreaterEqual(report[key]["total"]["p95"], report[key]["total"]["median"])


if __name__ == "__main__":
    unittest.main()
