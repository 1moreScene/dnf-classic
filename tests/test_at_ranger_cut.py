"""复核隐匿切割原 CPU 入口、脚本与重包内容，并运行 Rust 命中和宽屏回放。"""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from at_ranger_cut_evidence import collect, RECORD


class AtRangerCut(unittest.TestCase):
    """只对照同版本原版，绝不从证据文件向游戏提供技能数据。"""

    def test_original(self):
        """六种攻击、两种朝向、两种等级均在原指令中生成对应的 14 字节载荷。"""
        actual = collect()
        self.assertEqual(actual, json.loads(RECORD.read_bytes()))
        results = actual['samples']
        self.assertEqual(results['cases'], 192)
        self.assertEqual(results['slot'], [0, 1, 2, None])
        samples = results['create']
        self.assertEqual(len(samples), 48)
        self.assertEqual({(r['object'], r['old'], r['direction'], r['rank']) for r in samples},
                         {(index, old, direction, rank) for index in range(22263, 22269)
                          for old in (8, 19) for direction in (0, 1) for rank in (1, 6)})
        for row in samples:
            self.assertEqual(row['xyz'], [313, 213, 19])
            self.assertEqual(row['columns'], [0, 1, 2, 3, row['object'] - 22259])
            self.assertEqual(len(bytes.fromhex(row['bytes'])), 14)

    def test_rust(self):
        """实测角色动作、攻击副本、跨席接收、出血与起手至消失的左右离屏帧。"""
        with tempfile.TemporaryDirectory() as frames:
            env = dict(os.environ, RUST_MIN_STACK='16777216', DNF_AT_RANGER_CUT_FRAMES=frames, DNF_AT_RANGER_TOUCH_FRAMES=frames)
            binaries = os.environ.get('DNF_AT_RANGER_CUT_TEST_BINS')
            if binaries:
                commands = [[path, 'at_ranger_cut', '--test-threads=1']
                            for path in binaries.split(os.pathsep)]
                self.assertEqual(len(commands), 2)
            else:
                commands = [['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '-p',
                             'dnf-client', '--lib', 'at_ranger_cut', '--', '--test-threads=1']]
            log = ''
            for command in commands:
                result = subprocess.run(command, cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
                print(result.stdout)
                result.check_returncode()
                log += result.stdout
            self.assert_results(log, Path(frames), Path(frames))

    def assert_results(self, log, frames, team):
        """逐项核实实际通过的用例，检查游戏库、客户端以及组队画面。"""
        for test in ['shortcuts_and_exit', 'followups', 'interrupted', 'spriggan_jump', 'peer']:
            self.assertIn('at_ranger_cut_' + test + ' ... ok', log)
        self.assert_client(log, frames, team)

    def assert_client(self, log, frames, team):
        """单独跑客户端时核实三个实际入口和当次新生成的帧。"""
        for test in ['hits', 'render', 'party']:
            self.assertIn('at_ranger_cut_' + test + ' ... ok', log)
        party = team / 'party-cut.png'
        self.assertEqual(struct.unpack('>II', party.read_bytes()[16:24]), (854, 480))
        for face in ['false', 'true']:
            paths = sorted(Path(frames).glob(f'cut-{face}-*.png'))
            self.assertGreaterEqual(len(paths), 4)
            for path in paths:
                self.assertEqual(struct.unpack('>II', path.read_bytes()[16:24]), (854, 480))


if __name__ == '__main__':
    unittest.main()
