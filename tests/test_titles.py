"""在真实资源目录运行称号的宽屏离屏、协议与换装测试。"""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class Titles(unittest.TestCase):
    """检查每个用例名，避免构建时过滤器没有匹配却返回成功。"""

    def test_client_and_channel(self):
        """使用同一批 Rust 依赖测试城镇、战斗、频道和聊天回送。"""
        expected = (
            'equipment_title_spectrum', 'equipment_title_catalog_render',
            'equipment_title_clock_and_priority', 'equipment_title_first_display',
            'equipment_title_chat_emoticons', 'equipment_title_chat_encoding',
            'equipment_title_public_updates', 'equipment_title_town_presence',
            'equipment_title_pvp', 'equipment_title_icons',
            'equipment_title_mixer', 'equipment_title_town_chat', 'equipment_title_disjoint_store',
            'equipment_title_creature_profile',
            'team_circles_and_names', 'monster_guard_balloon_canvas',
            'upgrade_weapon_layers', 'chat_rate_boundaries',
        )
        args = ['cargo', '--config', 'profile.dev.package.dnf-client.opt-level=0',
                '--config', 'profile.dev.package.dnf-game.opt-level=0',
                'test', '--offline', '--locked', '-p', 'dnf-client', '-p', 'dnf-protocol',
                '-p', 'dnf-server', '--lib', '--bin', 'dnf-server', '--', '--test-threads=1', *expected]
        env = {**os.environ, 'RUST_MIN_STACK': '33554432'}
        if env.get('DNF_TITLE_FRAMES'):
            out = Path(env['DNF_TITLE_FRAMES']).resolve()
            if any((out / f'{name}.png').exists() for name in ('town', 'start', 'emoticon', 'ending', 'restored')):
                out = Path(tempfile.mkdtemp(dir=out, prefix='frames-'))
            env['DNF_TITLE_FRAMES'] = str(out)
            print(f'称号离屏画面保存至 {out}', flush=True)
        run = subprocess.run(args, cwd=ROOT, text=True, stdout=subprocess.PIPE, env=env)
        self.assertEqual(run.returncode, 0, run.stdout)
        for name in expected:
            self.assertIn(f'::{name} ... ok', run.stdout, run.stdout)


if __name__ == '__main__':
    unittest.main()
