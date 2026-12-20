"""用独立 NPK 目录读取器和 IMG 解码器核对特殊怪物主体的首帧。"""
import hashlib
import json
import posixpath
import re
import unittest

from reference_physics_exe import ROOT
from reference_ani import parse
from reference_npk import parse_img, decode_pixels
from reference_pvf import Archive
from npk_img_probe import filename_key, read_index


class MonsterBodyResources(unittest.TestCase):
    """验证怪物脚本、帧号、实际打包内容与来源记录。"""

    def test_waiting_bodies(self):
        """只新增缺少的 IMG，复用已有的装备召唤物包，不重复收录。"""
        root = ROOT / 'dnf-client'
        pvf = Archive.open(root / 'Script.pvf')
        registry = pvf.read('monster/monster.lst').decode('cp949', 'replace')
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        manifest = json.loads((root / 'dungeon-monster-height-resources.json').read_bytes())
        for path, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(pvf.read(path)).hexdigest(), digest, path)
        equipped = json.loads((root / 'equipment-effect-resources.json').read_bytes())
        needed = {}
        vehicles = json.loads((root / 'dungeon-vehicle-resources.json').read_bytes())
        for index in (60012, 711, 50064, 50065, 50066, 50067, 50068, 60109, 61342, 264):
            mob = re.search(rf'(?m)^{index}\s+`([^`]+)`', registry)[1].lower()
            owner = 'monster/' + mob.replace('\\', '/')
            if index == 61342:
                action = re.search(rb'\[waiting action\]\s+`([^`]+)`', pvf.read(owner), re.I)[1]
                owner = posixpath.join(posixpath.dirname(owner), action.decode('cp949').lower())
                motion = re.search(rb'\[base ani\]\s+`([^`]+)`', pvf.read(owner), re.I)[1]
            else:
                motion = re.search(rb'\[waiting motion\]\s+`([^`]+)`', pvf.read(owner), re.I)[1]
            path = posixpath.normpath(posixpath.join(posixpath.dirname(owner),
                                                     motion.decode('cp949').lower().replace('\\', '/')))
            ani = parse(pvf.read(path))
            frame = ani['frames'][0]
            image = ani['image_paths'][frame['image_path_index']]['text']
            needed.setdefault('sprite/' + image.lower().replace('\\', '/'), set()).add(frame['image_frame'])
        found = set()
        for report in (manifest, equipped, vehicles):
            for pack in report['packages']:
                if not any(e['path'] in needed for e in pack['entries']):
                    continue
                file = root / pack['output']
                self.assertEqual(hashlib.sha256(file.read_bytes()).hexdigest(), pack['sha256'])
                with file.open('rb') as source:
                    for item in read_index(source, file.stat().st_size, key):
                        path = item['path'].lower().replace('\\', '/')
                        if report is manifest:
                            self.assertIn(path, needed)
                        if path not in needed:
                            continue
                        self.assertNotIn(path, found)
                        found.add(path)
                        source.seek(item['offset'])
                        raw = source.read(item['bytes'])
                        self.assertIn(hashlib.sha256(raw).hexdigest(),
                                      {v['sha256'] for v in report['image_candidates'][path]})
                        img = parse_img(raw)
                        for frame in needed[path]:
                            self.assertTrue(decode_pixels(raw, img, frame)[1], (path, frame))
        self.assertEqual(found, set(needed))


if __name__ == '__main__':
    unittest.main()
