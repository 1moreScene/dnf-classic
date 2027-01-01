"""从实际发行素材构造小目录，覆盖整组缺失、目录漂移、延迟读取与同名冲突。"""
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import client_images as images
import package_desktop as desktop
import package_android as android
import package_ohos as ohos
import package_windows as windows
from resource_inventory import DIALOG_FONT, DIALOG_PROFILE, WARROOM_CAPTIONS


class ClientImages(unittest.TestCase):
    """所有破坏性用例只修改临时目录的独立副本。"""

    def setUp(self):
        """取单图清单作为最小的可挂载安装目录，保留一份未被声明的同内容旧包。"""
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name) / 'dnf-client'
        (self.root / 'ImagePacks2').mkdir(parents=True)
        self.owner = 'premium-resources.json'
        self.doc = json.loads((images.CLIENT / self.owner).read_bytes())
        self.save()
        self.pack = self.doc['packages'][0]
        self.output = self.pack['output']
        self.old = 'ImagePacks2/old.npk'
        for name in (self.output, self.old):
            shutil.copyfile(images.CLIENT / self.output, self.root / name)
        self.rows = [r for r in images.baseline() if r.owner == self.owner]
        self.assertEqual(len(self.rows), 1)

    def save(self, owner=None):
        """保存本次故障注入的独立清单。"""
        (self.root / (owner or self.owner)).write_text(json.dumps(self.doc), 'utf8')

    def test_staging(self):
        """检查各平台共用的发行筛选，不带入本机其他 OTF 或未挂载的图包和声音包。"""
        required = (DIALOG_FONT, DIALOG_PROFILE, WARROOM_CAPTIONS)
        for name in required:
            target = self.root / name
            target.parent.mkdir(exist_ok=True)
            shutil.copyfile(images.CLIENT / name, target)
        (self.root / 'Fonts/other.otf').write_bytes(b'other')
        sound = 'SoundPacks/current.npk'
        (self.root / 'SoundPacks').mkdir()
        (self.root / sound).write_bytes(b'current')
        (self.root / 'SoundPacks/old.npk').write_bytes(b'old')
        with patch.object(desktop, 'RESOURCES', self.root), \
             patch.object(desktop, 'verify_resources', return_value={self.output, sound}), \
             patch.object(images, 'baseline', return_value=self.rows):
            for platform, stager in [('macOS-iOS', desktop), ('android', android),
                                     ('ohos', ohos), ('windows', windows)]:
                with self.subTest(platform=platform):
                    destination = self.root.parent / platform
                    if stager is windows:
                        destination = stager.stage_windows_resources(destination)
                    else:
                        stager.stage_resources(destination, False)
                    self.assertFalse((destination / self.old).exists())
                    self.assertFalse((destination / 'SoundPacks/old.npk').exists())
                    self.assertEqual((destination / sound).read_bytes(), b'current')
                    self.assertFalse((destination / 'Fonts/other.otf').exists())
                    self.assertEqual(images.verify_images(destination), self.rows)
                    for name in required:
                        self.assertEqual((destination / name).read_bytes(), (self.root / name).read_bytes())
            for pattern, omitted in [('native/*.str', WARROOM_CAPTIONS), (DIALOG_FONT, DIALOG_FONT),
                                     ('SoundPacks/*.npk', sound)]:
                with self.subTest(omitted=omitted), patch.object(
                        desktop, 'PATTERNS', [p for p in desktop.PATTERNS if p != pattern]):
                    with self.assertRaisesRegex(ValueError, omitted):
                        desktop.stage_resources(self.root.parent / Path(omitted).name, False)
            with patch.object(desktop, 'PATTERNS', []):
                with self.assertRaisesRegex(ValueError, '缺少 premium-resources.json'):
                    desktop.stage_resources(self.root.parent / 'empty', False)

    def test_missing_provider(self):
        """整份清单被删、改为空数组或真实 NPK 消失，孤立的同名 IMG 均不能补位。"""
        (self.root / self.owner).unlink()
        with self.assertRaisesRegex(ValueError, '缺少 premium-resources.json'):
            images.verify_images(self.root, expected=self.rows)
        self.doc['packages'] = []
        self.save()
        with self.assertRaisesRegex(ValueError, 'premiumservice.img'):
            images.verify_images(self.root, expected=self.rows)
        self.doc['packages'] = [self.pack]
        self.save()
        (self.root / self.output).unlink()
        with self.assertRaisesRegex(ValueError, '缺少 ImagePacks2/'):
            images.verify_images(self.root, expected=self.rows)

    def test_declaration_formats(self):
        """同一实际正文分别用普通清单、无逐图摘要的清单和装备清单索引。"""
        path = self.pack.pop('image').upper().replace('/', '\\')
        digest = self.pack.pop('image_sha256')
        for entries in ([path], [dict(path=path, sha256=digest)]):
            self.pack['entries'] = entries
            self.save()
            self.assertEqual(images.catalog(self.root), self.rows)
        (self.root / self.owner).unlink()
        self.pack['entries'] = {path: digest}
        self.doc.update(missing_ani={}, unresolved_images={})
        self.save('equipment-runtime.json')
        self.assertEqual(images.catalog(self.root)[0].mode, '按需')
        self.pack['entries'][path] = '0' * 64
        self.save('equipment-runtime.json')
        with self.assertRaisesRegex(ValueError, 'IMG 摘要不一致'):
            images.catalog(self.root)

    def test_directory_and_duplicates(self):
        """保持整包摘要正确，分别造出目录两侧的漏项、重复声明和跨组重复。"""
        path = self.pack.pop('image')
        self.pack.pop('image_sha256')
        for entries, reason in (([], '未声明 IMG'), (['sprite/absent.img'], '缺少 IMG'),
                                ([path, path.upper()], '重复声明')):
            self.pack['entries'] = entries
            self.save()
            with self.assertRaisesRegex(ValueError, reason):
                images.catalog(self.root)
        self.pack['entries'] = [path]
        self.save()
        self.save('other.json')
        self.assertEqual(len(images.catalog(self.root)), 2)
        self.doc['packages'].append(self.pack)
        self.save()
        with self.assertRaisesRegex(ValueError, '重复挂载'):
            images.catalog(self.root)

    def test_body_and_embedded(self):
        """损坏正文先被整包校验挡住，内嵌图也不能顶替外部路径。"""
        with (self.root / self.output).open('ab') as stream:
            stream.write(b'!')
        with self.assertRaisesRegex(ValueError, '摘要不一致'):
            images.catalog(self.root)
        with self.assertRaisesRegex(ValueError, '缺少或更改'):
            images.check([self.rows[0]._replace(mode='内嵌')], self.rows)

    def test_mount_metadata(self):
        """即使 IMG 和整包摘要都相同，清单本身也必须符合 Assets 挂载接口。"""
        del self.doc['files']
        self.save()
        with self.assertRaisesRegex(ValueError, '无法挂载.*files'):
            images.catalog(self.root)

    def test_image_aliases(self):
        """脚本拼写别名只读同包正文，实际图集数不变。"""
        path = self.pack['image']
        self.doc['image_aliases'] = {'alias.img': path}
        self.save()
        self.assertEqual(images.catalog(self.root), self.rows)
        for aliases in ({path: path}, {'alias.img': 'unmounted.img'},
                        {'alias.img': path, 'SPRITE/ALIAS.IMG': path},
                        {'alias.img': path, 'chain.img': 'alias.img'}):
            self.doc['image_aliases'] = aliases
            self.save()
            with self.assertRaisesRegex(ValueError, '图像别名'):
                images.catalog(self.root)

    def test_runtime_owners(self):
        """实际引用覆盖整份总表，伪造的未挂载清单不能作为额外的图包提供者。"""
        rows = images.baseline()
        images.check_owners(rows)
        with self.assertRaisesRegex(ValueError, 'unmounted.json'):
            images.check_owners(rows + [self.rows[0]._replace(owner='unmounted.json')])


if __name__ == '__main__':
    unittest.main()
