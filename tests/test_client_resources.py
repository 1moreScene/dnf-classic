"""迁移与发布都要能在启动客户端之前报告文件缺失。"""
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from verify_client_resources import DUNGEON_IMAGES, check_audio, check_dungeon_dependencies, verify


class ClientResources(unittest.TestCase):
    """使用真实清单和临时目录，确认旧电脑的文件不会掩盖迁移漏项。"""

    def test_installed_files(self):
        """逐份核对本机已声明的资源及实际文件摘要。"""
        verify(ROOT / 'dnf-client', windows=sys.platform == 'win32')

    def test_first_dungeon_supplement(self):
        """旧目录允许逐组补包。重复构建排除自身，不能忽略缺失的基础图包。"""
        from noirpera_apc_resources import mounted_images
        from verify_client_resources import DUNGEON_IMAGE_SUPPLEMENTS, MAGE_IMAGES
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder)
            missing = {f'{name}-resources.json' for name in DUNGEON_IMAGE_SUPPLEMENTS}
            for source in (ROOT / 'dnf-client').glob('*.json'):
                if source.name not in missing:
                    (target / source.name).write_bytes(source.read_bytes())
            base = mounted_images(target, exclude='dungeon-antberr')
            self.assertTrue(base)
            for group in MAGE_IMAGES:
                with self.subTest(first=group):
                    self.assertEqual(mounted_images(target, exclude=group), base)
            name = 'dungeon-antberr-resources.json'
            raw = (ROOT / 'dnf-client' / name).read_bytes()
            (target / name).write_bytes(raw)
            self.assertEqual(mounted_images(target, exclude='dungeon-antberr'), base)
            images = {row['path'] for pack in json.loads(raw)['packages'] for row in pack['entries']}
            self.assertEqual(mounted_images(target, exclude='dungeon-gbl'), base | images)
            (target / 'dungeon-monsters-resources.json').unlink()
            with self.assertRaises(FileNotFoundError):
                mounted_images(target, exclude='dungeon-gbl')

    def test_duplicate_audio_id(self):
        """原 XML 重复 ID 只取首条。后登记的同名样本也不能掩盖首条丢失。"""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'audio.xml').write_bytes((ROOT / 'dnf-client/audio.xml').read_bytes())
            for path, expected in [('sounds/char/wizard/effect/shu_die.wav', []),
                                   ('sounds/mon/act6/shu_die.wav', ['SHU_DIE 未挂载 sounds/char/wizard/effect/shu_die.wav'])]:
                errors = []
                check_audio(root, [dict(tags=['SHU_DIE'], packages=[dict(entries=[path])], music=[])], errors)
                self.assertEqual(errors, expected)

    def test_incomplete_transfer(self):
        """丢失图包和音乐哈希损坏应一次报告，不能从根目录之外取文件替代。"""
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder)
            for name in ('dungeon-entry-resources.json', 'dungeon-entry-audio.json'):
                (target / name).write_bytes((ROOT / 'dnf-client' / name).read_bytes())
            music = target / 'Music/hameln.ogg'
            music.parent.mkdir()
            music.write_bytes(b'')
            entry = json.loads((target / 'dungeon-entry-resources.json').read_bytes())
            with self.assertRaises(ValueError) as result:
                verify(target)
            self.assertIn('缺少 ' + entry['packages'][0]['output'], str(result.exception))
            self.assertIn('摘要不一致 Music/hameln.ogg', str(result.exception))
            self.assertIn('缺少 dungeon-antberr-resources.json', str(result.exception))
            for name in ('grappler-storm-resources', 'counted-gauge-resources', 'witch-resources',
                         'pvp-90cn-resources', 'striker-skill-audio', 'gunner-skill-audio'):
                self.assertIn(f'缺少 {name}.json', str(result.exception))

    def test_omitted_dependencies(self):
        """模拟抽取阶段整条引用消失，缺失的附层和声音都必须由 PVF 独立查出。"""
        root = ROOT / 'dnf-client'
        images = {name: json.loads((root / f'{name}-resources.json').read_bytes())
                  for name in (*DUNGEON_IMAGES, 'dungeon-entry')}
        audio = [json.loads(p.read_bytes()) for p in root.glob('*audio*.json')]
        image = 'sprite/monster/peterthepiper/b-fly.img'
        body = 'sprite/monster/mouseheadsue/mouseheadsue.img'
        for manifest in images.values():
            manifest['image_candidates'].pop(image, None)
            manifest['image_candidates'].pop(body, None)
            for pack in manifest['packages']:
                pack['entries'] = [row for row in pack['entries'] if row['path'].lower() not in (image, body)]
        scripts = images['dungeon-entry']['scripts']
        for path in list(scripts):
            if path.endswith(('/mouseheadsue.mob', '/peterthepiper.mob', '/moth_around.obj', '/moth_straight.obj', '/motharound_light.ani',
                              '/mothstraight_light.ani')):
                del scripts[path]
        for manifest in audio:
            manifest['tags'] = [tag for tag in manifest['tags']
                                if tag not in ('M_HAMELN', 'MOTH_ATK_LOOP', 'ZIEG_FLOAT_LOOP', 'ZIEG_DMG_01')]
        errors = []
        check_dungeon_dependencies(root, images, audio, errors)
        self.assertIn('monster/thief/mouseheadsueanimation/stay.ani 未打包 ' + body, errors)
        for name in ('motharound_light', 'mothstraight_light'):
            self.assertIn(f'passiveobject/monster/peterthepiper/ani/{name}.ani 未打包 {image}', errors)
        self.assertTrue(any(row.endswith(' 未挂载 M_HAMELN') for row in errors))
        self.assertTrue(any(row.endswith(' 未挂载 MOTH_ATK_LOOP') for row in errors))
        self.assertIn('怪物原生动作 未挂载 ZIEG_FLOAT_LOOP', errors)
        self.assertIn('怪物原生动作 未挂载 ZIEG_DMG_01', errors)

    def test_missing_ice_appendage(self):
        """删除冰光环受体的图集和声音，直接从怪物脚本发现缺失。"""
        root = ROOT / 'dnf-client'
        images = {name: json.loads((root / f'{name}-resources.json').read_bytes())
                  for name in (*DUNGEON_IMAGES, 'dungeon-entry')}
        image = 'sprite/common/etc/iceauraminionparticle.img'
        for data in images.values():
            for pack in data['packages']:
                pack['entries'] = [row for row in pack['entries'] if row['path'].lower() != image]
        audio = [json.loads(path.read_bytes()) for path in root.glob('*audio*.json')]
        for data in audio:
            data['tags'] = [tag for tag in data['tags'] if tag != 'AURA_ICE_DMG']
        errors = []
        check_dungeon_dependencies(root, images, audio, errors)
        self.assertTrue(any(row.endswith(' 未打包 ' + image) for row in errors))
        self.assertTrue(any(row.endswith('/sati/action/magic.act 未挂载 AURA_ICE_DMG') for row in errors))

    def test_object_dependencies(self):
        """删除实际摆放行的附加动画、销毁粒子、通道变化和音效，不能靠初始外观通过。"""
        root = ROOT / 'dnf-client'
        images = {name: json.loads((root / f'{name}-resources.json').read_bytes())
                  for name in (*DUNGEON_IMAGES, 'dungeon-entry')}
        audio = [json.loads(p.read_bytes()) for p in root.glob('*audio*.json')]
        removed = {'sprite/map/act3/behecloud_1st_01.img',
                   'sprite/map/village/cartel/object/groznyinside/stone_destroy.img',
                   'sprite/map/realskycastle/bigjar_particle.img',
                   'sprite/map/breakableobject/skycastle/motorfandestroy.img',
                   'sprite/map/pathgate/act4/04exitleft05.img'}
        for data in images.values():
            for pack in data['packages']:
                pack['entries'] = [e for e in pack['entries'] if e['path'].lower() not in removed]
        for data in audio:
            data['tags'] = [tag for tag in data['tags'] if tag not in ('VM_MINE', 'SPINNER_DMG')]
        errors = []
        check_dungeon_dependencies(root, images, audio, errors)
        self.assertEqual({e.split(' 未打包 ')[1] for e in errors if ' 未打包 ' in e}, removed)
        self.assertEqual({e.split(' 未挂载 ')[1] for e in errors if ' 未挂载 ' in e},
                         {'VM_MINE', 'SPINNER_DMG'})

    def test_catalog_gaps(self):
        """原包登记缺口须精确对应原始声明。入口新增同一怪物或遗漏现有图集依旧报错。"""
        from reference_pvf import Archive
        from verify_client_resources import reviewed_monster_gaps
        root = ROOT / 'dnf-client'
        images = {name: json.loads((root / f'{name}-resources.json').read_bytes())
                  for name in (*DUNGEON_IMAGES, 'dungeon-entry')}
        audio = [json.loads(p.read_bytes()) for p in root.glob('*audio*.json')]
        errors = []
        actual = check_dungeon_dependencies(root, images, audio, errors)
        self.assertFalse(errors)
        self.assertEqual(actual, reviewed_monster_gaps(Archive.open(root / 'Script.pvf')))
        self.assertEqual(len(actual), 16)
        # 同一目录中原包实际提供的主体不能套用 light 附层的结论。
        body = 'sprite/monster/cartel/engineer.img'
        for pack in images['dungeon-monster-objects']['packages']:
            pack['entries'] = [row for row in pack['entries'] if row['path'].lower() != body]
        check_dungeon_dependencies(root, images, audio, errors)
        self.assertTrue(any(e.endswith(' 未打包 ' + body) for e in errors))
        errors.clear()
        catalog = images['dungeon-monster-objects']['scripts']
        for name in ('engineer/engineer.mob', 'silkhat/silkhat.mob'):
            path = 'monster/newmonsters/cartel/' + name
            images['dungeon-entry']['scripts'][path] = catalog[path]
        check_dungeon_dependencies(root, images, audio, errors)
        self.assertTrue(any(e.endswith(' 未打包 sprite/monster/cartel/engineer_light.img') for e in errors))
        self.assertTrue(any(e.endswith(' 未登记 OBJ 8871') for e in errors))
        self.assertTrue(any(e.endswith(' 未登记 MOB 61460') for e in errors))

    def test_missing_shared_sample(self):
        """保留场景标签，模拟换机时漏掉提供 WAV 的清单，不依赖原始打包顺序。"""
        root = ROOT / 'dnf-client'
        sample = 'sounds/effect/amb/wind_amb_02.wav'
        manifests = [json.loads(p.read_bytes()) for p in root.glob('*audio*.json')]
        for manifest in manifests:
            for package in manifest['packages']:
                if sample in package['entries']:
                    package['entries'].remove(sample)
        errors = []
        check_audio(root, manifests, errors)
        self.assertEqual(errors, ['WIND_AMB_02 未挂载 ' + sample])
