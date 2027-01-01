"""从重建后的项目副本检查全部称号和已接入的气球、表情图包与声音。"""
import csv
import io
import json
from pathlib import Path
import sys
import unittest
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from audio_resources import resolve
from client_images import CLIENT, baseline, normalize
from monster_apc_resources import mounted_names
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive
from title_resources_audit import (ALIASES, LIMIT_IMG, ROOT, TABLE, dependencies, groups,
                                   image_data, main_animation, sha, titles)


class TitleResources(unittest.TestCase):
    """不依赖原版目录、网络或历史构建产物，直接检查当前部署的资源。"""

    @classmethod
    def setUpClass(cls):
        """从注册表和两个 ETC 构造期望值，不以生成清单反推脚本选择。"""
        cls.pvf = Archive.open(CLIENT / 'Script.pvf')
        cls.items = titles(cls.pvf)
        cls.balloons, cls.emoticons = dependencies(cls.pvf, cls.items)
        cls.key = filename_key(ROOT / 'raw-exe/DNF.exe')

    def test_equipment(self):
        """登记编号、原始脚本、越界帧及表情逐件对应，保留八件未声明动画的装备。"""
        with TABLE.open(encoding='utf8', newline='') as stream:
            records = list(csv.DictReader(stream, delimiter='\t'))
        self.assertEqual(len(records), 201)
        self.assertEqual([int(r['编号']) for r in records], sorted(self.items))
        self.assertEqual({int(r['编号']) for r in records if not r['ANI']},
                         {26002, 26003, 26004, 26005, 26007, 26008, 26208, 26209})
        self.assertEqual([r['编号'] for r in records if r['ANI'] and not r['动画帧数']], ['26495'])
        self.assertEqual({r['编号']: r['越界图像索引'] for r in records if r['越界图像索引']},
                         {'26067': '15,16,17,18,19', '26119': '75', '26149': '20'})
        self.assertEqual([r['编号'] for r in records if r['图标状态'] == '原包越界'], ['26495'])
        self.assertEqual(len(self.items.keys() & self.balloons.keys()), 50)
        self.assertEqual(self.balloons.keys() - self.items.keys(), {26096, 26097, 26098, 26099})
        for row in records:
            number = int(row['编号'])
            path, tags = self.items[number]
            self.assertEqual((row['EQU'], row['ANI']), (path, main_animation(path, tags)))
            self.assertEqual((row['气球待机'], row['气球移动']), self.balloons.get(number, ('', '')))
            self.assertEqual(row['表情编号'], tags.get('[chat emoticon index]', [''])[0])

    def test_images(self):
        """原包错拼保留原名，核对每个增量包的项目索引、独立解码及缺图帧像素。"""
        required = groups(self.pvf, self.items, self.balloons, self.emoticons)
        with (ROOT / 'docs/resources/client-img-review.tsv').open(encoding='utf8', newline='') as stream:
            added = {r['IMG'] for r in csv.DictReader(stream, delimiter='\t')
                     if r['范围'] in ('称号', '称号表情') and r['结论'] == '已补齐'}
        self.assertEqual(len(added), 66)
        self.assertEqual(added | set(ALIASES.values()),
                         {r.path for r in baseline() if r.owner.removesuffix('-resources.json') in required})
        for name, (scripts, paths) in required.items():
            owner = name + '-resources.json'
            doc = json.loads((CLIENT / owner).read_bytes())
            aliases = doc.get('image_aliases', {})
            self.assertEqual(aliases, ALIASES if name == 'title-extra' else {})
            self.assertEqual(doc['scripts'], scripts)
            selected = {aliases.get(p, p) for p in paths}
            self.assertEqual(selected, {row.path for row in baseline() if row.owner == owner})
            packs = [CLIENT / p['output'] for p in doc['packages']]
            images = image_data(packs, self.key, paths | selected)
            self.assertEqual(selected, images.keys())
            for target in aliases.values():
                self.assertEqual(sha(images[target]), LIMIT_IMG)
            frames = 0
            for data in images.values():
                model = parse_img(data)
                for index in range(len(model['frames'])):
                    decode_pixels(data, model, index)
                    frames += 1
            self.assertEqual((len(images), frames), (57, 545) if name == 'title-extra' else (10, 10))
        path = 'sprite/interface/base.img'
        base, = [CLIENT / r.package for r in baseline() if r.path == path and r.owner == 'town-player-resources.json']
        data = image_data([base], self.key, {path})[path]
        _, pixels = decode_pixels(data, parse_img(data), 91)
        self.assertEqual(sha(pixels), '60dc019aee47002179c124ee9fd43b34b447845f119f377926f1df08b8aa23f1')

    def test_audio(self):
        """RANDOM 的所有叶子都必须是实际挂载的 WAV，不能因语音没有主动画而漏掉。"""
        self.assertEqual(self.emoticons.keys(), set(range(30, 40)))
        self.assertEqual(self.emoticons[30], ('', '0', 'R_DNFRADIO_TITLE'))
        name = 'emoticon-audio.json'
        self.assertIn(name, mounted_names())
        doc = json.loads((CLIENT / name).read_bytes())
        roots = {sound for _, _, sound in self.emoticons.values()}
        tags = resolve((CLIENT / 'audio.xml').read_bytes(), roots)
        self.assertEqual(set(doc['roots']), roots)
        self.assertEqual(set(doc['tags']), tags.keys())
        required = {normalize(tag.attrib['FILE']) for tag in tags.values() if tag.tag == 'EFFECT'}
        self.assertEqual(len(required), 31)
        for pack in doc['packages']:
            path = CLIENT / pack['path']
            with path.open('rb') as stream:
                for row in read_index(stream, path.stat().st_size, self.key):
                    required.remove(normalize(row['path']))
                    stream.seek(row['offset'])
                    with wave.open(io.BytesIO(stream.read(row['bytes']))) as audio:
                        self.assertGreater(audio.getnframes(), 0)
        self.assertFalse(required)


if __name__ == '__main__':
    unittest.main()
