"""从天空之城六种驱逐者的 MOB、粒子和重封 IMG 核对正式绘制路径。"""
from collections import defaultdict
import hashlib
import json
import re
import subprocess
import unittest

from reference_ani import parse
from reference_npk import ROOT, decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive
from audit_death_actions import registry, relative


class ExpellerVisual(unittest.TestCase):
    """按引用帧号逐帧解码，并通过游戏时钟和客户端场景核对实例。"""

    def test_assets(self):
        """起身只取原槽 4，碎片从实际发射的两份 PTL 追到 ANI 和 IMG。"""
        client = ROOT / 'dnf-client'
        archive = Archive.open(client / 'Script.pvf')
        mobs = registry(archive, 'monster')
        frames = defaultdict(set)

        def check(path):
            """按每帧所选图集记录 IMG 帧，保留共用图集和原始帧序号。"""
            ani = parse(archive.read(path))
            for frame in ani['frames']:
                source = ani['image_paths'][frame['image_path_index']]['text']
                frames['sprite/' + source.replace('\\', '/').lower()].add(frame['image_frame'])
            return ani['frames']

        for i in (700, 701, 702, 704, 705, 50063):
            section = archive.read(mobs[i]).split(b'[etc motion]')[1].split(b'[/etc motion]')[0]
            wake = re.findall(rb'`([^`]+\.ani)`', section, re.I)[4].decode('ascii')
            rows = check(relative(mobs[i], wake))
            self.assertEqual([p['value']['value'] for frame in rows for p in frame['parameters']
                              if p['code'] == 12], [200] * 12)
        self.assertEqual(len(frames), 4)
        for name in ('expeller', 'axeexpeller'):
            ptl = f'monster/soldier/particle/{name}brokenparts.ptl'
            for raw in re.findall(rb'`([^`]+\.ani)`', archive.read(ptl), re.I):
                check(relative(ptl, raw.decode('ascii')))
        self.assertEqual(len(frames), 7)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for group in ('special-rooms', 'monster-equipment', 'underfoot'):
            report = json.loads((client / f'dungeon-{group}-resources.json').read_bytes())
            for package in report['packages']:
                path = client / package['output']
                with path.open('rb') as file:
                    for record in read_index(file, path.stat().st_size, key):
                        image = record['path'].replace('\\', '/').lower()
                        if image not in frames:
                            continue
                        file.seek(record['offset'])
                        data = file.read(record['bytes'])
                        self.assertEqual({c['sha256'] for c in report['image_candidates'][image]},
                                         {hashlib.sha256(data).hexdigest()})
                        meta = parse_img(data)
                        for n in frames.pop(image):
                            self.assertTrue(decode_pixels(data, meta, n)[1], (image, n))
        self.assertFalse(frames)

    def test_pixels(self):
        """检验两种实际入场时序，逐阶段对照装备层和破甲粒子的可见像素。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
                        '--', 'skycastle_expeller_pixels', 'monster_equipment_pixels'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
