"""树精丛林客户端的副本特效、怪物物件和缓存回收。"""
import os
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


class JungleEffects(unittest.TestCase):
    """以实际 ANI 和 IMG 比较离屏画面，附带核查共用的地图、翻面和可见提交逻辑。"""

    def test_client(self):
        """允许复用本次构建的测试程序，同时检查所有预期用例确实被执行。"""
        program = os.environ.get('DNF_JUNGLE_CLIENT_TEST_PROGRAM')
        cmd = [program] if program else [
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0', 'test',
            '--offline', '--locked', '-p', 'dnf-client', '--lib', '--',
        ]
        checks = (
            'jungle_effect_objects', 'jungle_effect_pixels', 'jungle_effect_cache_lifetime',
            'evicted_images_reload_original_pixels', 'noirpera_darksteel_visible_draw_gate',
            'noirpera_apc_graphic_reference_order', 'flip_type_pixels', 'flip_type_replay',
            'visible_tile_columns', 'bloodhell_fume_pixels', 'jungle_tree_pixels',
        )
        run = subprocess.run([*cmd, *checks, '--test-threads=2', '--nocapture'],
                             cwd=ROOT, stdout=subprocess.PIPE, encoding='utf-8', errors='replace')
        self.assertEqual(run.returncode, 0, run.stdout)
        for name in checks:
            self.assertIn(f'::{name} ... ok', run.stdout)
        # 显式选择本机具备的硬件后端。每幅图都重新读回，再与同一软件基准逐像素比较。
        for backend in os.environ.get('DNF_JUNGLE_GPU_BACKENDS', '').split():
            with self.subTest(backend=backend):
                gpu = subprocess.run([*cmd, 'jungle_effect_pixels', '--nocapture'],
                                     env={**os.environ, 'DNF_TEST_GPU': '1', 'DNF_RENDERER': backend},
                                     cwd=ROOT, stdout=subprocess.PIPE, encoding='utf-8', errors='replace')
                self.assertEqual(gpu.returncode, 0, gpu.stdout)
                self.assertIn('::jungle_effect_pixels ... ok', gpu.stdout)


if __name__ == '__main__':
    unittest.main()
