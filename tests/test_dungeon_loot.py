"""校验副本掉落证据、选择性打包、临时数据库与离屏角色拾取。"""
from pathlib import Path
import hashlib
import re
import struct
import json
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from dungeon_loot_evidence import collect, OUTPUT
from npk_img_probe import filename_key, read_index
from version_manifest import load_sources
from town_area_resources import Archive


def entries(path, key):
    """独立按目录定位每个 IMG，核对原始正文。"""
    with path.open('rb') as stream:
        rows = read_index(stream, path.stat().st_size, key)
        result = {}
        for row in rows:
            stream.seek(row['offset'])
            result[row['path'].lower()] = hashlib.sha256(stream.read(row['bytes'])).hexdigest()
        return result


class DungeonLoot(unittest.TestCase):
    """只读客户端包和参考资料，测试角色及数据库由 Rust 测试隔离。"""

    def test_sources(self):
        """同版代码和物品图像、声音须能从指定来源逐件复核。"""
        self.assertEqual(collect(), json.loads(OUTPUT.read_bytes()))
        root = ROOT / 'dnf-client'
        client = load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        manifest = json.loads((root / 'dungeon-loot.json').read_bytes())
        feedback = json.loads((root / 'loot-feedback.json').read_bytes())
        for group in manifest['packages'] + feedback['packages']:
            original = entries(client / group['source'], key)
            actual = entries(root / group['output'], key)
            expected = {row['path']:original[row['path']] for row in group['entries']}
            self.assertEqual(actual, expected)
        sounds = json.loads((root / 'dungeon-loot-audio.json').read_bytes())
        self.assertEqual(set(sounds['tags']), {'ITEM_DROP', 'DICE_ROLL', 'DICE_GET', 'DICE_OUT'})
        pickup = json.loads((root / 'loot-feedback-audio.json').read_bytes())
        self.assertEqual(set(pickup['tags']), {'GET_ITEM'})
        gold = json.loads((root / 'gold-drop-audio.json').read_bytes())
        self.assertEqual(set(gold['tags']), {'GOLD_DROP1', 'GOLD_DROP2'})
        for group in sounds['packages'] + pickup['packages'] + gold['packages']:
            self.assertEqual(hashlib.sha256((root / group['path']).read_bytes()).hexdigest(), group['sha256'])

    def test_field_frames(self):
        """按原 LST 和 IMG 帧数检查地面图，已知缺图也必须证明未进入本版普通掉落表。"""
        root = ROOT / 'dnf-client'
        archive = Archive.open(root / 'Script.pvf')
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        counts = {}
        for path in (root / 'ImagePacks2').glob('*.npk'):
            with path.open('rb') as stream:
                for row in read_index(stream, path.stat().st_size, key):
                    name = row['path'].lower()
                    if name.startswith(('sprite/item/', 'sprite/interface/')):
                        stream.seek(row['offset'] + 28)
                        counts[name] = struct.unpack('<I', stream.read(4))[0]
        missing = set()
        declared = json.loads((root / 'item-info-resources.json').read_bytes())['scripts']['missing_icons']
        for folder in ('stackable', 'equipment'):
            registry = archive.read(f'{folder}/{folder}.lst')
            for idx, raw in re.findall(rb'(\d+)\s+`([^`]+)`', registry):
                path = folder + '/' + raw.decode('cp949').replace(chr(92), '/').lower()
                data = archive.read(path)
                if folder == 'equipment' and ('avatar/' in path or b'`[creature]`' in data):
                    continue
                args = rb'\s+`([^`]+)`\s+(-?\d+)'
                image = re.search(rb'\[field image\]' + args, data) or re.search(rb'\[icon\]' + args, data)
                self.assertIsNotNone(image, path)
                name = 'sprite/' + image[1].decode('cp949').lower()
                if not 0 <= int(image[2]) < counts.get(name, 0):
                    self.assertNotIn(b'[creation rate]', data)
                    missing.add(int(idx))
        self.assertEqual(missing, {item for ids in declared.values() for item in ids})
        forbidden = re.compile(rb'(?<!\d)(?:' + b'|'.join(str(i).encode() for i in missing) + rb')(?!\d)')
        for path in archive.by_path:
            if path.endswith(('.mob', '.aic', '.dgn', '.map')) or path == 'etc/worlddrop.etc':
                self.assertIsNone(forbidden.search(archive.read(path)), path)

    def test_settlement_and_scene(self):
        """通过正式结算函数和离屏会话检查四席分配、地面图、状态 13 和窗口 114。"""
        for package, flags, selector in [('dnf-server', [], 'dungeon::'), ('dnf-game', ['--lib'], 'dungeon_loot_walkable'),
                                         ('dnf-client', ['--lib'], 'dungeon_loot_scene')]:
            subprocess.run(['cargo', 'test', '--offline', '-p', package, *flags, selector, '--',
                            '--test-threads=2'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
