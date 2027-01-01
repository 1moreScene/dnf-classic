"""用首轮审查表、战场 TLK、统一发布表和独立解码器检查战场的两份增量图包。"""
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import re
import struct
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tools'), str(ROOT / 'tests')]
from client_images import CLIENT, baseline, inspect_pack, normalize, sprite
from reference_font import BitmapFont
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive


class WarRoomResources(unittest.TestCase):
    """无须原安装目录，直接检查重建结果。"""

    def test_picture_text(self):
        """从实际装载的中文表核对字面和占位符，防止改用系统字体才能显示缺字。"""
        config = json.loads((CLIENT / 'npc-dialog-font.json').read_bytes())
        self.assertEqual(config['family'], 'MSungPRC-Xbold')
        path = CLIENT / config['path']
        self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), config['sha256'])
        font = BitmapFont(path, config['face_index'])
        table = {}
        for name, encoding in [('ui-numbered-zh.str', 'gbk'), ('ui-numbered-override.str', 'utf-8-sig')]:
            for line in (CLIENT / 'native' / name).read_text(encoding=encoding).splitlines():
                key, sep, text = line.partition('>')
                if sep and key.isnumeric():
                    table[int(key)] = text
        self.assertEqual(table[21153], '返回城镇')
        labels = [table[i] for i in (1900, 21086, 21240, 6513)]
        labels.extend(('最后方战线', '后方战线', '中东部战线'))
        lines = (CLIENT / 'native/warroom-zh.str').read_text(encoding='utf-8-sig').splitlines()
        pairs = [line.split('>', 1) for line in lines if line and not line.startswith('//')]
        entries = dict(pairs)
        self.assertEqual(len(entries), len(pairs))
        self.assertEqual(set(entries), {'battledungeon.54', 'countdown.35', 'countdown.40',
                                       'result.7', 'result.8', 'result.60',
                                       'result.77', *(f'battlestep.{i}' for i in range(12, 18))})
        self.assertEqual(entries['battledungeon.54'] % 2, '（2人以上）')
        self.assertEqual(entries['countdown.35'], '点击购买复活币')
        self.assertEqual(entries['countdown.40'], '点击使用复活币')
        for key, text in entries.items():
            number = key in {'battledungeon.54', 'battlestep.12', 'battlestep.13', 'result.77'}
            self.assertEqual(text.count('%d'), int(number), key)
            labels.append(text.replace('%d', '0123456789'))
        self.assertFalse({c for c in ''.join(labels) if not font.glyph_id(c)})
        self.assertNotRegex(''.join(labels), '[가-힣]')

    def test_frames(self):
        """逐图检查 IMG 正文与所有帧，主窗口和阶段提示的加载范围不能混用。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        published = baseline()
        sizes = {
            'warroom-resources.json': {'': 56, '_lankinglist': 27, '_result': 89, '_resultbg': 1},
            'warroom-talk-resources.json': {'_battlestep': 18},
        }
        for owner, counts in sizes.items():
            expected = {f'sprite/interface/battledungeon/battledungeon{k}.img': n
                        for k, n in counts.items()}
            manifest = json.loads((CLIENT / owner).read_bytes())
            self.assertEqual(set(manifest['image_candidates']), set(expected))
            pack, = manifest['packages']
            self.assertEqual(pack['source'], 'ImagePacks2/sprite_interface_battledungeon.NPK')
            self.assertNotEqual(pack['sha256'], pack['source_sha256'])
            self.assertEqual(sorted(inspect_pack(CLIENT, key, owner, pack)),
                             [row for row in published if row.owner == owner])
            package = CLIENT / pack['output']
            with package.open('rb') as stream:
                for entry in read_index(stream, package.stat().st_size, key):
                    path = normalize(entry['path'])
                    stream.seek(entry['offset'])
                    data = stream.read(entry['bytes'])
                    original, = manifest['image_candidates'][path]
                    self.assertEqual(hashlib.sha256(data).hexdigest(), original['sha256'])
                    image = parse_img(data)
                    self.assertEqual(len(image['frames']), expected.pop(path))
                    for index in range(len(image['frames'])):
                        decode_pixels(data, image, index)
            self.assertFalse(expected)

    def test_button_captions(self):
        """独立检查原图的文字与阴影范围，按压后仍不能涂到边框或交叉剑。"""
        manifest = json.loads((CLIENT / 'warroom-resources.json').read_bytes())
        pack, = manifest['packages']
        package = CLIENT / pack['output']
        with package.open('rb') as stream:
            key = filename_key(ROOT / 'raw-exe/DNF.exe')
            entry, = [e for e in read_index(stream, package.stat().st_size, key)
                      if normalize(e['path']).endswith('/battledungeon.img')]
            stream.seek(entry['offset'])
            data = stream.read(entry['bytes'])
        image = parse_img(data)
        for index in (43, 44, 46, 47, 48):
            frame = image['frames'][index]
            _, pixels = decode_pixels(data, image, index)
            w, h = frame['width'], frame['height']
            shift = int(index in (44, 48))
            self.assertEqual((frame['trim_x'], frame['trim_y']), (0, 0))
            if index in (43, 44):
                self.assertEqual(frame['color'], 15)
                columns = {x for x in range(w) if max(pixels[x*2+1::w*2]) >> 4}
                self.assertEqual(set(range(w)) - columns, {i+shift for i in (26, 27, 120, 121)})
                continue
            self.assertEqual((w, h, frame['color']), (104, 26, 14))
            # 由字首取当前帧的字色，黑色阴影和文字须落在同一矩形内。
            words = struct.unpack(f'<{w*h}H', pixels)
            foreground = words[(8+shift)*w + 16+shift]
            points = [(x, y) for y in range(5, 22) for x in range(12, 92)
                      if words[y*w+x] in (foreground, 0x8000)]
            xx, yy = zip(*points)
            self.assertEqual((min(xx), min(yy), max(xx), max(yy)),
                             (16+shift, 8+shift, 85+shift, 18+shift))

    def test_touch_revival_captions(self):
        """原版购买和使用窗的 X 键指引只占首行，触屏替字必须保留叹号和下面的价格。"""
        manifest = json.loads((CLIENT / 'pvp-match-resources.json').read_bytes())
        pack, = [p for p in manifest['packages'] if p['source'] == 'ImagePacks2/sprite_interface1.NPK']
        package = CLIENT / pack['output']
        with package.open('rb') as stream:
            key = filename_key(ROOT / 'raw-exe/DNF.exe')
            entry, = [e for e in read_index(stream, package.stat().st_size, key)
                      if normalize(e['path']) == 'sprite/interface/countdown.img']
            stream.seek(entry['offset'])
            data = stream.read(entry['bytes'])
        image = parse_img(data)
        for index, icon_end, first, last in ((35, 64, 73, 208), (40, 55, 60, 173)):
            frame = image['frames'][index]
            self.assertEqual((frame['color'], frame['trim_x'], frame['trim_y']), (16, 0, 0))
            _, pixels = decode_pixels(data, image, index)
            w, h = frame['width'], frame['height']
            words = struct.unpack(f'<{w*h}I', pixels)
            # 原图暗底有少量透明度变化，只取完全不透明的米黄色正文与黑边。
            top = {(x, y): words[y*w+x] for y in range(6, 31) for x in range(icon_end, w-6)}
            self.assertEqual(Counter(top.values()).most_common(1)[0][0], 0xcc000000)
            for inset, colors in enumerate(({0xffffeebb, 0xff000000}, {0xffffeebb})):
                xx, yy = zip(*(p for p, color in top.items() if color in colors))
                self.assertEqual((min(xx), min(yy), max(xx), max(yy)),
                                 (first+inset, 12+inset, last-inset, 24-inset))

    def test_talk(self):
        """原版对话与首轮审查、当前发布使用同一张图，四段战场提示均有消息帧。"""
        with (ROOT / 'docs/resources/client-img-review.tsv').open(encoding='utf8', newline='') as f:
            added = {r['IMG'] for r in csv.DictReader(f, delimiter='\t')
                     if r['结论'] == '已补齐' and r['范围'] == '战场对话'}
        self.assertEqual(added, {row.path for row in baseline()
                                 if row.owner == 'warroom-talk-resources.json'})
        pvf = Archive.open(CLIENT / 'Script.pvf')
        data = pvf.read('dungeon/warroom/warroombattletalk.tlk').decode('utf-8-sig')
        self.assertEqual({sprite(p) for p in re.findall(r'`([^`]+\.img)`', data, re.I)}, added)
        message_frames = [int(i) for i in re.findall(r'`\[img\]`\s+\d+\s+(\d+)', data)]
        self.assertEqual(message_frames, [12, 13, 14, 15, 12, 16, 17])


if __name__ == '__main__':
    unittest.main()
