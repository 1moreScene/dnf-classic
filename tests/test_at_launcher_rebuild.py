"""核对公共技能批量打包可从缺少枪炮师增量包的目录重建两套清单。"""
import json
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from character_resources import filename_key, load_sources, read_index, sha
from common_skill_resources import prepare_launchers

GROUPS = ('gunner-launcher', 'at_launcher')


def contents(root):
    """校验两组清单的实际 NPK 正文，允许音频按内容重新分包。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    entries, refs = {}, {}
    for group in GROUPS:
        for kind in ('resources', 'audio'):
            name = f'{group}-{kind}.json'
            report = json.loads((root / name).read_bytes())
            packages = report.pop('packages')
            refs[name] = report
            for package in packages:
                path = root / package['output' if kind == 'resources' else 'path']
                if sha(path.read_bytes()) != package['sha256']:
                    raise AssertionError(path)
                with path.open('rb') as stream:
                    for item in read_index(stream, path.stat().st_size, key):
                        label = item['path'].lower()
                        if label in entries:
                            raise AssertionError(f'枪炮师重复挂载 {label}')
                        stream.seek(item['offset'])
                        entries[label] = sha(stream.read(item['bytes']))
    return refs, entries


class LauncherRebuild(unittest.TestCase):
    """从现有的其他职业清单和共享图像开始，源目录保持只读。"""

    def test_rebuild(self):
        """通过同一批量入口重建共用与女枪差异，核对引用、目录及正文。"""
        installed = ROOT / 'dnf-client'
        old = contents(installed)
        with TemporaryDirectory(dir=installed.parent) as folder:
            output = Path(folder)
            (output / 'ImagePacks2').mkdir()
            (output / 'SoundPacks').mkdir()
            (output / 'Script.pvf').hardlink_to(installed / 'Script.pvf')
            for path in installed.glob('*.json'):
                if not path.name.startswith(tuple(g + '-' for g in GROUPS)):
                    (output / path.name).write_bytes(path.read_bytes())
            for path in (installed / 'ImagePacks2').glob('*.npk'):
                if not path.name.startswith(('gunner_launcher_', 'at_launcher.')):
                    (output / 'ImagePacks2' / path.name).hardlink_to(path)
            prepare_launchers(load_sources()['client'], output)
            rebuilt = contents(output)
            self.assertEqual(old[1], rebuilt[1])
            for name, report in old[0].items():
                self.assertEqual(report, rebuilt[0][name], name)


if __name__ == '__main__':
    unittest.main()
