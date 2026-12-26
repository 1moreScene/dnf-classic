"""从实际挂载清单独立核对武器声音与可破坏对象的粒子。"""
import hashlib
import json
import re
import sys
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / 'dnf-client'
sys.path.insert(0, str(ROOT / 'tools'))
from reference_pvf import Archive
from npk_img_probe import filename_key, read_index
from version_manifest import load_sources


def contents(path):
    """按只读目录逐条计算正文摘要，不使用重打包器的解析结果。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    result = {}
    with path.open('rb') as stream:
        for entry in read_index(stream, path.stat().st_size, key):
            stream.seek(entry['offset'])
            name = entry['path'].lower().replace('\\', '/')
            result[name] = hashlib.sha256(stream.read(entry['bytes'])).hexdigest()
    return result


class CombatResources(unittest.TestCase):
    """检查非初始武器和空字符串后仍应收集的真实资源。"""

    def test_weapon(self):
        """检查太刀随机分支和末击的实际 WAV，并排除重复打包。"""
        manifest = json.loads((DATA / 'equipment-weapon-audio.json').read_bytes())
        self.assertTrue({'R_KATANAA', 'KATANAB', 'KATANAB_HIT'} <= set(manifest['roots']))
        self.assertTrue({'KATANAA_01', 'KATANAA_02', 'KATANAA_03'} <= set(manifest['tags']))
        files = set()
        for package in manifest['packages']:
            names = contents(DATA / package['path']).keys()
            self.assertEqual(names, set(package['entries']))
            self.assertFalse(files & names)
            files.update(names)
        for name in ('kata_01', 'kata_02', 'kata_03', 'katb', 'katb_hit'):
            self.assertIn(f'sounds/char/swordman/weapon/{name}.wav', files)

    def test_attack_hits(self):
        """核对陨石命中声的源包正文，确认犬类命中声在原始表中没有声明。"""
        source = load_sources()['client']
        xml = (source / 'audio.xml').read_bytes()
        self.assertEqual((DATA / 'audio.xml').read_bytes(), xml)
        ids = {node.attrib['ID'] for node in ET.fromstring(xml)}
        monster = json.loads((DATA / 'monster-hit-audio.json').read_bytes())
        # 直接按注册表逐行核对声明，不依赖打包器的收集结果。
        from item_script_research import registry
        archive = Archive.open(DATA / 'Script.pvf')
        damage = set()
        for row in registry(archive, 'monster/monster.lst'):
            text = archive.read(row['path']).decode('cp949', 'replace')
            damage.update(re.findall(r'(?im)^\[damage sound\]\s+`([^`]+)`', text))
        self.assertIn('SWD_GUARDED', damage)
        self.assertTrue(damage <= set(monster['roots']) | set(monster['missing_roots']))
        self.assertIn('SWD_GUARDED', monster['roots'])
        # 罪恶之眼的冲击波由 CNEvilEye 直接创建，MOB 的四个攻击资料槽均为空。
        objects = json.loads((DATA / 'dungeon-monster-objects-resources.json').read_bytes())
        quake = 'passiveobject/monster/evileye/attackinfo/evileyequake.atk'
        self.assertIn(quake, objects['scripts'])
        self.assertIn(b'[hit wav]\r\n`LASER_HIT`', archive.read(quake))
        hits = {tag.decode('ascii') for path in objects['scripts'] if path.endswith('.atk')
                for tag in re.findall(rb'\[hit wav\]\s+`([^`]+)`', archive.read(path))}
        self.assertFalse(hits - set(monster['roots']) - set(monster['missing_roots']))
        self.assertIn('LASER_HIT', monster['tags'])
        laser = 'sounds/effect/laser_hit.wav'
        package, = [p for p in monster['packages'] if laser in p['entries']]
        original = source / 'SoundPacks' / Path(package['path']).name.removeprefix('monster_hit_')
        self.assertEqual(contents(DATA / package['path'])[laser], contents(original)[laser])
        self.assertTrue(set(monster.get('missing_children', ())).isdisjoint(ids))
        self.assertIn('R_KATANA_HIT', monster['missing_roots'])
        self.assertNotIn('R_KATANA_HIT', ids)
        self.assertIn('R_KATANAA_HIT', ids)
        passive = json.loads((DATA / 'passive-hit-audio.json').read_bytes())
        self.assertIn('SSTAR_DMG', passive['roots'])
        files = set()
        for package in passive['packages']:
            path = DATA / package['path']
            original = source / 'SoundPacks' / path.name.removeprefix('passive_hit_')
            entries = contents(path)
            self.assertEqual(entries.keys(), set(package['entries']))
            self.assertTrue(entries.items() <= contents(original).items())
            files.update(entries)
        self.assertIn('sounds/effect/magic/sstar_dmg.wav', files)

    def test_created_objects(self):
        """从实际 ACT 和登记表复查编号引用，包含龙蛋与图腾再次创建的子对象。"""
        archive = Archive.open(DATA / 'Script.pvf')
        report = json.loads((DATA / 'dungeon-breakable-resources.json').read_bytes())
        objects = {int(i): 'passiveobject/' + name.decode('cp949').lower().replace('\\', '/')
                   for i, name in re.findall(rb'(\d+)\s+`([^`]+)`', archive.read('passiveobject/passiveobject.lst'))}
        created = set()
        for path in report['scripts']:
            if not path.endswith('.act'):
                continue
            for block in re.findall(rb'\[CREATE PASSIVEOBJECT\](.*?)\[/CREATE PASSIVEOBJECT\]',
                                    archive.read(path), re.I | re.S):
                index = int(re.search(rb'\[INDEX\]\s+(\d+)', block, re.I)[1])
                self.assertIn(objects[index], report['scripts'], path)
                created.add(index)
        self.assertTrue({8146, 8441, 8443, 8444} <= created)
        for suffix in ('action/scasaegg_fluiddisappear.act', 'animation/scasaegg_fluiddisappear.ani'):
            self.assertIn('passiveobject/actionobject/breakableobject/' + suffix, report['scripts'])
        self.assertIn('sprite/map/breakableobject/scasaegg_fluid.img', report['image_candidates'])

    def test_entry_sources(self):
        """读取重封包实际目录与原版 NPK 正文，确保清单没有丢图或更换内容。"""
        source = load_sources()['client']
        originals = {}
        for group in ('entry', 'breakable'):
            report = json.loads((DATA / f'dungeon-{group}-resources.json').read_bytes())
            target, = report['packages']
            path = DATA / target['output']
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), target['sha256'])
            actual = contents(path)
            self.assertEqual(actual.keys(), report['image_candidates'].keys())
            for name, digest in actual.items():
                item = report['image_candidates'][name][0]
                pack = item['source']
                if pack not in originals:
                    originals[pack] = contents(source / pack)
                self.assertEqual(digest, originals[pack][name], name)

    def test_particle(self):
        """从 OBJ 后续槽位到 PTL、ANI 和 IMG 都须进入破坏对象清单。"""
        manifest = json.loads((DATA / 'dungeon-breakable-resources.json').read_bytes())
        prefix = 'passiveobject/mapobject/breakableobject/'
        self.assertIn(prefix + 'particle/actiontreesunderlanddamage.ptl', manifest['scripts'])
        self.assertIn(prefix + 'animation/actiontree/sunderland/actiontreeparticle2.ani', manifest['scripts'])
        images = manifest['image_candidates']
        self.assertIn('sprite/map/breakableobject/actiontree/actiontreeparticle-sunderland2.img', images)
        # 普通 MAP 行的初始外观由地图包提供，销毁时还要能取到每个粒子槽位。
        prefix = 'passiveobject/actionobject/breakableobject/'
        for name in ('icecolumn', 'iceflower'):
            self.assertIn(prefix + name + '.obj', manifest['scripts'])
            self.assertIn(prefix + f'particle/{name}destroy.ptl', manifest['scripts'])
            for index in range(1, 7):
                self.assertIn(prefix + f'animation/{name}particle{index}.ani', manifest['scripts'])
            self.assertIn(f'sprite/map/act5/{name}_ptl.img', images)
        actual = {}
        for package in manifest['packages']:
            actual.update(contents(DATA / package['output']))
        self.assertEqual(actual, {name: sources[0]['sha256'] for name, sources in images.items()})


if __name__ == '__main__':
    unittest.main()
