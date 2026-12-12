"""独立构造合法 CHR/ATK 表，检查生产资源装载不会依赖另一张表的非空数。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from reference_pvf import Archive, fixture
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_CHARACTER_RESOURCES_PROBE', ROOT/'target/debug/examples'/('character_resources_probe.exe' if os.name == 'nt' else 'character_resources_probe')))


class CharacterResourceTableTests(unittest.TestCase):
    """空路径仍占原槽位；两表分别声明长度，ATK 不得移位、漏装或越界。"""

    @classmethod
    def setUpClass(cls):
        """使用原客户端的真实 ANI，只有表结构和区分用伤害值属于测试夹具。"""
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        cls.animation = archive.read('character/swordman/animation/attack1.ani')

    def load(self, motions, attacks, extra=False):
        """以独立 Python 写入器封装原格式 PVF，调用真正 CharacterResources 装载器。"""
        header = '[job] `[swordman]`\n[growtype name] `a` `b` `c` `d` `e`\n[width] 40 10\n'
        text = header + '[attack motion]\n' + '\n'.join('`animation/attack.ani`' if value else '``' for value in motions) + '\n[/attack motion]\n'
        tag = 'etc attack info' if extra else 'attack info'
        text += f'[{tag}]\n' + '\n'.join(f'`attackinfo/{index}.atk`' if value is not None else '``' for index, value in enumerate(attacks)) + f'\n[/{tag}]\n'
        files = [('character/swordman/swordman.chr', text.encode()), ('character/swordman/animation/attack.ani', self.animation)]
        files += [(f'character/swordman/attackinfo/{index}.atk', f'[damage] {value}\n'.encode()) for index, value in enumerate(attacks) if value is not None]
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)/'tables.pvf'
            path.write_bytes(fixture(files, citris=True))
            result = subprocess.run([str(PROBE), str(path), str(len(attacks)), 'extra' if extra else 'normal'], cwd=ROOT, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        return json.loads(result.stdout)

    def test_empty_motion_slots_preserve_later_attack_entries(self):
        """动作表中部/开头/末尾空占位均不能压缩 ATK 装载范围。"""
        for motions in ([True, False, True], [False, True, True], [True, True, False], [False, False, False]):
            with self.subTest(motions=motions):
                result = self.load(motions, [101, 202, 303])
                self.assertEqual([item['loaded'] for item in result], [True]*3)
                self.assertEqual([item['damage'] for item in result], [101, 202, 303])

    def test_independent_lengths_and_empty_attack_slot(self):
        """ATK 比动作多或少都按自身长度装载，空攻击槽保留原编号。"""
        for motions, attacks in [([True], [101, None, 303]), ([True]*3, [101, None, 303]), ([True]*3, [101]), ([], [101, 202]), ([True], [])]:
            with self.subTest(motions=motions, attacks=attacks):
                result = self.load(motions, attacks)
                self.assertEqual([item['loaded'] for item in result], [True]*len(attacks))
                self.assertEqual([item['damage'] for item in result], [value or 0 for value in attacks])

    def test_empty_extra_attack_entries_install_default_data(self):
        """原 4F1780 的第二个循环使用同一规则，额外 ATK 空槽同样清掉前一份资料。"""
        for attacks in ([101, None, 303], [None, 202], [101, None]):
            with self.subTest(attacks=attacks):
                result = self.load([], attacks, extra=True)
                self.assertTrue(all(item['loaded'] for item in result))
                self.assertEqual([item['damage'] for item in result], [value or 0 for value in attacks])
