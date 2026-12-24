"""冰龙斯卡萨的原版风力、ACT 资源和领主房回放。"""
import json
import struct
import subprocess
import unittest
from hashlib import sha256
from pathlib import Path

from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class Scasa(unittest.TestCase):
    """以本地 Citris-60 的 PVF、图集和固定版本 x86 代码为对照。"""

    def test_wind(self):
        """执行原风向符号、风力步长和类别检查，只隔离时钟与目标的虚函数。"""
        m = PassiveActionMachine()
        self.assertEqual(m.read(0xD23FC4 + 4), 0xAE3CA0)
        self.assertEqual(m.read(0xD1CC0C + 0x5C), 0x93BDA0)
        self.assertEqual(m.read(0xEC3C94 + 4), 0xAF3420)
        wind, actor, vtable = m.custom, m.obj, m.slots
        m.write(wind + 4, actor)
        m.write(actor, vtable)
        m.write(actor + 0x1F8, 0, 0)
        m.stub(0xBC3C70, 0)
        m.stub(0xBC3BF0, 2)
        for offset, result, count in [(0x98, 630, 0), (0x9C, 250, 0), (0xA0, 70, 0),
                                      (0xB8, 1, 3), (0x8C, 0, 3)]:
            entry = m.stop + 0x400 + offset
            m.write(vtable + offset, entry)
            m.stub(entry, count, count, result=result)
        for x, y, dx, dy, dt, pos in [(2, 0, 0, 4, 40, [628, 250]),
                                      (6, 0, 1, 4, 40, [638, 250]),
                                      (2, 3, 1, 2, 49, [633, 246])]:
            m.cpu.mem_write(m.last, struct.pack('<ffii', x, y, dx, dy))
            m.call(0x5BBE00, wind, m.last, m.last + 8)
            m.log.clear()
            m.call(0x5BBFD0, wind, dt)
            self.assertEqual([args for _, obj, args in m.log if obj == actor],
                             [[], [], pos + [0], [], pos + [70]])
        m.write(actor + 0x1F8, m.last, m.last + 4)
        m.write(m.last, 24)
        m.log.clear()
        m.call(0x5BBFD0, wind, 90)
        self.assertFalse(m.log)

    def test_factory(self):
        """四种物件均进入普通工厂分支，不能按动画文件名自行添加附层。"""
        for index in (8142, 8147, 8148, 8700):
            self.assertEqual(PassiveActionMachine().factory(index), 0x610BEA)

    def test_assets(self):
        """对照原包逐项检查新增图像，再解码新增图集全部帧。"""
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        from reference_pvf import Archive
        from version_manifest import load_sources

        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        data = ROOT / 'dnf-client'
        original = load_sources()['client']

        def entries(path, selected=None):
            """按包内目录读正文，不依赖打包工具的输出顺序。"""
            result = {}
            with path.open('rb') as file:
                for row in read_index(file, path.stat().st_size, key):
                    name = row['path'].lower().replace(chr(92), '/')
                    if selected is None or name in selected:
                        file.seek(row['offset'])
                        result[name] = file.read(row['bytes'])
            return result

        report = json.loads((data / 'dungeon-monster-objects-resources.json').read_bytes())
        pvf = Archive.open(data / 'Script.pvf')
        # 以其他资源清单登记的来源反查，无须维护可执行脚本名单。
        from verify_client_resources import DUNGEON_IMAGES
        for group in (*DUNGEON_IMAGES, 'dungeon-entry'):
            if group == 'dungeon-monster-objects':
                continue
            source = json.loads((data / f'{group}-resources.json').read_bytes())
            for path in source.get('scripts', {}):
                if isinstance(path, str) and path.endswith('.mob'):
                    self.assertIn(path, report['scripts'])
        for path, digest in report['scripts'].items():
            self.assertEqual(sha256(pvf.read(path)).hexdigest(), digest, path)
        images = report['image_candidates']
        package, = report['packages']
        current = entries(data / package['output'])
        self.assertEqual(current.keys(), images.keys())
        for source in {v[0]['source'] for v in images.values()}:
            selected = {k for k, v in images.items() if v[0]['source'] == source}
            self.assertEqual(entries(original / source, selected), {k: current[k] for k in selected})
        # 5E7850、5E9AF0 的主动画与两个 PTL 从原归档核对；声音和 IMG 从原 NPK 核对。
        effects = json.loads((data / 'appendage-resources.json').read_bytes())
        for name in ('animation/aura/iceauramaster.ani', 'particle/aura/iceauraminionsnowflake.ptl',
                     'particle/aura/iceauraminionsteam.ptl'):
            path = 'common/etc/' + name
            self.assertEqual(effects['scripts'][path], sha256(pvf.read(path)).hexdigest())
        audio = json.loads((data / 'appendage-audio.json').read_bytes())
        self.assertLessEqual({'AURA_ICE_SET', 'AURA_ICE_DMG'}, set(audio['tags']))
        for pack in audio['packages']:
            sounds = entries(data / pack['path'])
            source = original / 'SoundPacks' / Path(pack['path']).name.removeprefix('appendage_')
            self.assertEqual(sha256(source.read_bytes()).hexdigest(), pack['source_sha256'])
            self.assertEqual(sounds, entries(source, sounds.keys()))
        for pack in effects['packages']:
            pictures = entries(data / pack['output'])
            self.assertEqual(pictures, entries(original / pack['source'], pictures.keys()))
            current.update(pictures)
        self.assertIn('sprite/common/etc/iceauraminionparticle.img', current)
        for raw in current.values():
            image = parse_img(raw)
            for index in range(len(image['frames'])):
                decode_pixels(raw, image, index)

    def test_runtime(self):
        """覆盖领主房触发器、物件、联机回放和客户端离屏绘制。"""
        for package in ('dnf-game', 'dnf-client'):
            subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package, '--lib',
                            '--', 'scasa', 'last_actions_pathgates', '--test-threads=2'],
                           cwd=ROOT, check=True)
