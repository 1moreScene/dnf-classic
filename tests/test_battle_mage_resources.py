"""战斗法师原声明、装备层、增量包和客户端导入验证。"""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest
import wave

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
import battle_mage_resources as bm
from audio_resources import registered_tags, resolve
from avatar_resources import dependencies
from npk_img_probe import filename_key, read_index
from reference_ani import parse
import reference_battle_mage_weapon_exe as weapon
from test_battle_mage_teana import waiting_frames
from test_monster_height import NativeHeight


def read_document(name):
    """读取当前实际挂载目录的清单。"""
    return json.loads((bm.ROOT_DIR / name).read_bytes())


def directory(path, key):
    """独立于维护脚本读取目录，逐条计算正文摘要及名称字段。"""
    result = {}
    with path.open('rb') as stream:
        for entry in read_index(stream, path.stat().st_size, key):
            stream.seek(28 + entry['index'] * 264)
            original_name = stream.read(256)
            stream.seek(entry['offset'])
            digest = hashlib.sha256(stream.read(entry['bytes'])).hexdigest()
            name = bm.npk.normalize(entry['path'])
            if name in result:
                raise ValueError(f'重复目录项 {path} {name}')
            result[name] = (original_name, digest)
    return result


class BattleMageResources(unittest.TestCase):
    """将固定版本的静态资源证据与脚本、原始 NPK 及 Rust 客户端分开核对。"""

    @classmethod
    def setUpClass(cls):
        """共用当前 PVF 与打包结果，只读源包。"""
        cls.pvf = bm.Archive.open(bm.ROOT_DIR / 'Script.pvf')
        cls.images = read_document('battle-mage-resources.json')
        cls.audio = read_document('battle-mage-audio.json')

    def test_resource_closure(self):
        """原指令重取表项与模板，再以实际挂载关系检查 IMG、声音随机组和已确认的缺项。"""
        report = bm.collect(self.pvf)
        self.assertFalse(report['missing'])
        self.assertFalse(report['rejected_animations'])
        self.assertEqual(report['scripts'], self.images['scripts'])
        evidence = json.loads(bm.EVIDENCE.read_bytes())
        self.assertEqual(evidence['exe_sha256'], bm.npk.EXE_SHA256)
        self.assertEqual(evidence['direct_calls_4ba080'], bm.flip_references())
        for key in ('pvf_sha256', 'native', 'images', 'sound_tags'):
            self.assertEqual(evidence[key], report[key])
        self.assertEqual(evidence['script_references'], [list(e) for e in report['edges']])
        self.assertEqual(set(report['images']) - bm.mounted_images(bm.ROOT_DIR, bm.GROUP),
                         set(self.images['image_candidates']))
        self.assertFalse(set(report['images']) - bm.mounted_images(bm.ROOT_DIR, ''))
        xml = (bm.ROOT_DIR / 'audio.xml').read_bytes()
        missing = set(report['sound_tags']) - registered_tags(xml).keys()
        self.assertEqual(missing, {'RAIDP_CHARGE'})
        self.assertEqual(missing, set(self.audio['missing_roots']))
        expected = resolve(xml, set(report['sound_tags']) - missing)
        mounted = set(read_document('audio-resources.json')['tags'])
        for path in bm.ROOT_DIR.glob('*-audio.json'):
            mounted.update(read_document(path)['tags'])
        self.assertFalse(expected.keys() - mounted)

    def test_duel_mounts(self):
        """从单独的决斗场入口取清单，避免测试依赖先前地下城或选角留下的图像。"""
        source = (ROOT / 'crates/client/src/dungeon/pvp.rs').read_text(encoding='utf-8')
        load = source.split('fn load_pvp(', 1)[1].split('let local = active.actor_id;', 1)[0]
        bundles = set(re.findall(r'"([a-z0-9-]+-resources\.json)"', load))
        bundles.add('job-resources.json')
        paths = {bm.npk.normalize(row['path'])
                 for name in bundles for pack in read_document(name).get('packages', [])
                 for row in pack['entries']}
        evidence = json.loads(bm.EVIDENCE.read_bytes())
        self.assertFalse(set(evidence['images']) - paths)

    def test_weapon_layers(self):
        """检查每份法师武器 EQU 的覆盖关系，显式保留官方未提供的 A、B 层和空白帧。"""
        weapons = {row['id'] for row in bm.item_registry(self.pvf, 'equipment/equipment.lst')
                   if row['path'].startswith('equipment/character/mage/weapon/')}
        self.assertEqual(len(weapons), 596)
        images, missing, owners, _ = dependencies(self.pvf, ordinary=True, selected_ids=weapons)
        self.assertEqual(set.union(*owners.values()), {33043, 33343, 33643, 33944})
        self.assertFalse(set(missing) - read_document('equipment-runtime.json')['missing_ani'].keys())
        mounted = bm.mounted_images(bm.ROOT_DIR, '')
        mounted.update(row['path'] for pack in read_document('default-weapon-resources.json')['packages']
                       for row in pack['entries'])
        self.assertFalse({s for s in images if s.startswith('sprite/character/')} - mounted)
        folders = {p.rsplit('/', 1)[0] for p in self.pvf.by_path
                   if p.startswith('equipment/character/mage/weapon/') and p.endswith('/battlemageattack1.ani')}
        self.assertEqual(len(folders), 20)
        body, layer = (re.findall(r'`([^`]*)`', bm.section(self.pvf.read(path).decode('cp949'), 'etc motion'))
                       for path in (bm.CHARACTER, 'equipment/character/mage.lay'))
        for index in bm.MOTIONS:
            template = parse(self.pvf.read(bm.relative(bm.CHARACTER, body[index])))
            for folder in sorted(folders):
                name = layer[index].lower() % folder
                visual = parse(self.pvf.read(name))
                self.assertEqual(len(visual['frames']), len(template['frames']) - int(index == 17), name)
                self.assertEqual(not visual['image_paths'], index in (17, 19), name)
                if index in (17, 19):
                    self.assertFalse(any(box['code'] == 15 for frame in visual['frames']
                                         for box in frame['boxes']), name)

    def test_weapon_geometry(self):
        """执行原 748835 至 7488D3，与两端 Rust 读取的同一份逐件边距对照。"""
        result = weapon.report(self.pvf)
        self.assertEqual(result, json.loads(weapon.EVIDENCE.read_bytes()))
        self.assertEqual(len(result['measured']), 592)
        self.assertEqual(set(map(int, result['missing'])), {33043, 33343, 33643, 33944})
        for row in result['samples']:
            if row['layers']:
                self.assertNotEqual(row['right'], max(v['attack_right'] for v in row['layers']))
        machine = weapon.NativePokeThrow()
        frame = dict(xy=[-100, 0], trim=[10, 0], size=[52, 15], scale=[1.25, 1.], flip=1)
        self.assertEqual(machine.extent(None), 0)
        self.assertEqual(machine.extent(None, 123), 123)
        self.assertEqual(machine.extent([], 123), 0)
        self.assertEqual(machine.extent([None, frame]), 112)
        self.assertEqual(machine.extent([dict(frame, flip=2)]), 0)
        self.assertEqual(machine.extent([dict(frame, size=[1, 1], canvas=10)]), 0)

    def test_bellatrix_standing_frame(self):
        """真实待机 ANI、IMG 经原 4CBDCB/5AF5BB 取身高与全宽，4B1BA0 用相同高度计算姓名坐标。"""
        machine = NativeHeight()
        scene = machine.manager + 0x9000
        machine.write(0x108c6f0, scene)
        machine.write(scene + 8, 1)
        for frame, (height, width) in zip(waiting_frames(self.pvf), [(134, 114), (84, 32)], strict=True):
            self.assertEqual(machine.measure(frame), [height, width])
            self.assertEqual(machine.call(0x4b1ba0, 0, 340, machine.manager), 340 - height - 12)

    def test_packed_sources(self):
        """Python 独立读回来源和输出的名称、正文，Rust 工具核对目录并抽解每张 IMG 一帧。"""
        client = bm.load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        target = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target'))
        tool = target / 'debug' / ('npk-tool.exe' if os.name == 'nt' else 'npk-tool')
        if not tool.is_file():
            subprocess.run(['cargo', 'build', '--locked', '--offline', '-j1', '-p', 'dnf-tools',
                            '--bin', 'npk-tool'], cwd=ROOT, check=True)
        for package in self.images['packages'] + self.audio['packages']:
            file = bm.ROOT_DIR / (package.get('output') or package['path'])
            self.assertEqual(hashlib.sha256(file.read_bytes()).hexdigest(), package['sha256'])
            output = directory(file, key)
            native = json.loads(subprocess.check_output([tool, 'list', file]))
            self.assertEqual(list(output), [bm.npk.normalize(x['path']) for x in native])
            if 'output' in package:
                sources = {v['path']: 'ImagePacks2/' + v['source'] for v in package['entries']}
                self.assertGreater(len(set(sources.values())), 1)
                for name in output:
                    img = json.loads(subprocess.check_output([tool, 'img', file, name]))
                    first = next(i for i, f in enumerate(img['frames']) if f.get('empty') is False)
                    sample = json.loads(subprocess.check_output([tool, 'frame', file, name, str(first)]))
                    self.assertGreater(sample['pixel_bytes'], 0, name)
            else:
                sources = dict.fromkeys(package['entries'], package['source'])
            self.assertEqual(set(sources), set(output))
            for source in set(sources.values()):
                original = directory(client / source, key)
                self.assertNotEqual(original, output)
                for name, path in sources.items():
                    if path == source:
                        self.assertEqual(original[name], output[name], name)

    def test_all_wav(self):
        """逐个解析增量包内的 PCM8，包括随机组在一次实际播放中可能没有选中的分支。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        names = set()
        for package in self.audio['packages']:
            file = bm.ROOT_DIR / package['path']
            with file.open('rb') as stream:
                for entry in read_index(stream, file.stat().st_size, key):
                    name = bm.npk.normalize(entry['path'])
                    self.assertNotIn(name, names)
                    names.add(name)
                    stream.seek(entry['offset'])
                    with wave.open(io.BytesIO(stream.read(entry['bytes']))) as wav:
                        self.assertEqual((wav.getframerate(), wav.getnchannels(), wav.getsampwidth()),
                                         (44100, 1, 1), name)
                        samples = wav.readframes(wav.getnframes())
                        self.assertEqual(len(samples), wav.getnframes())
                        self.assertGreater(max(samples) - min(samples), 1, name)
        self.assertEqual(len(names), 74)


if __name__ == '__main__':
    unittest.main()
