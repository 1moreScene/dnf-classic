"""验证独立文件的来源、生成结果和重复运行时的保护。"""
from collections import Counter
import hashlib
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import rebuild_files as files
from version_manifest import load_sources, sha256


class RebuildFiles(unittest.TestCase):
    """在隔离目录验证复制、提取和失败分支，不修改正式素材。"""

    def setUp(self):
        """每次只清理本用例创建的临时目录。"""
        base = files.ROOT / 'artifacts/resource-rebuild/files'
        base.mkdir(parents=True, exist_ok=True)
        work = tempfile.TemporaryDirectory(dir=base)
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)
        self.output = self.work / 'dnf-client'

    def test_full_rebuild(self):
        """从真实安装目录生成完整清单，检查视频编号、含空格的曲名和原生词条正文。"""
        client = load_sources()['client']
        self.assertEqual(files.rebuild(client, self.output), 143)
        actual = {p.relative_to(self.output).as_posix(): sha256(p)
                  for p in self.output.rglob('*') if p.is_file()}
        self.assertEqual(actual, files.recipe(files.native_files(client)))
        self.assertEqual(Counter(name.split('/')[0] for name in actual),
                         {'Music': 95, 'Video': 23, 'Fonts': 4, 'Strings': 16, 'native': 4, 'audio.xml': 1})
        self.assertIn('Music/spinalcord .ogg', actual)
        self.assertEqual(actual['Music/town_ghost.ogg'], sha256(client / 'Music/town_ghost.ogg'))
        self.assertEqual({name for name in actual if name.startswith('Video/')},
                         {f'Video/ClassChange{i}.avi' for i in range(24) if i != 19})
        self.assertEqual({name for name in actual if name.startswith('native/')},
                         {'native/cash-shop-zh.json', 'native/keyboard.json',
                          'native/ui-numbered.str', 'native/ui-numbered-zh.str'})

    def test_conflicts(self):
        """重复生成不覆盖本地修改，来源替换时也不能借用原有输出。"""
        client = self.work / 'original'
        client.mkdir()
        source = client / 'audio.xml'
        target = self.output / source.name
        source.write_bytes(b'original')
        plan = {source.name: sha256(source)}
        with patch.object(files, 'recipe', return_value=plan), patch.object(files, 'native_files', return_value={}):
            for _ in range(2):
                self.assertEqual(files.rebuild(client, self.output), 1)
            source.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'SHA-256.*audio.xml'):
                files.rebuild(client, self.output)
            self.assertEqual(target.read_bytes(), b'original')
            source.write_bytes(b'original')
            target.write_bytes(b'edited')
            with self.assertRaisesRegex(ValueError, 'audio.xml'):
                files.rebuild(client, self.output)
            self.assertEqual(target.read_bytes(), b'edited')

    def test_reject_invalid_inputs(self):
        """清单不得出现重复行、越界路径、个人设置或来源目录内的输出。"""
        path = self.work / 'invalid.tsv'
        digest = hashlib.sha256(b'').hexdigest()
        for names in [('audio.xml', 'audio.xml'), ('Music/../escape.ogg',), ('DNF.cfg',)]:
            with self.subTest(names=names), patch.object(files, 'RECIPE', path):
                body = ''.join(f'{name}\t{digest}\n' for name in names)
                path.write_text('path\tsha256\n' + body, encoding='utf-8')
                with self.assertRaises(ValueError):
                    files.recipe({})
        with self.assertRaisesRegex(ValueError, '重叠'):
            files.rebuild(self.work, self.output)
        self.assertFalse(self.output.exists())


if __name__ == '__main__':
    unittest.main()
