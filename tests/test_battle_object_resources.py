"""用原始 PVF 声明、完整 KEY 表与独立 IMG 读取器回归物件补包。"""
import csv
import json
from pathlib import Path
import re
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tools'), str(ROOT / 'tests')]
from battle_object_resources import CLIENT, OWNER, additional, dependencies
from client_images import baseline, normalize, sprite
from audit_death_actions import registry
from monster_act_objects import script_dependencies
from reference_ani import parse
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive


class BattleObjectResources(unittest.TestCase):
    """当前项目安装目录即可复查，无需读取本机原包或历史 artifacts。"""

    @classmethod
    def setUpClass(cls):
        """读取补包、统一清单与首轮逐图判据，防止仅从当前磁盘枚举后自证。"""
        cls.pvf = Archive.open(CLIENT / 'Script.pvf')
        cls.doc = json.loads((CLIENT / OWNER).read_bytes())
        with (ROOT / 'docs/resources/client-img-review.tsv').open(encoding='utf8', newline='') as stream:
            rows = list(csv.DictReader(stream, delimiter='\t'))
        cls.review = {r['IMG']: r for r in rows}
        cls.count = len(rows)
        # 后续的称号与战场清单分别用 test_title_resources、test_warroom_resources 独立核对。
        cls.added = {n for n, r in cls.review.items() if r['结论'] == '已补齐'
                     and r['范围'] not in ('称号', '称号表情', '战场对话')}

    def test_review(self):
        """首轮 1,092 项必须各有判定。补齐的路径必须出现在发布总表和真实脚本中。"""
        self.assertEqual((self.count, len(self.review)), (1092, 1092))
        self.assertTrue(all(all(r.values()) for r in self.review.values()))
        expected = {r.path for r in baseline() if r.owner == OWNER}
        self.assertEqual(self.added, expected)
        images, scripts = dependencies(self.pvf)
        self.assertEqual(scripts, self.doc['scripts'])
        self.assertEqual(additional(CLIENT, images), self.added)
        self.assertEqual(set(self.doc['image_candidates']), self.added)

    def test_key_creations(self):
        """遍历全部 KEY 的物件创建块，避免只从已登记 MAP 或角色 ANI 反查而漏掉 APC。"""
        objects = registry(self.pvf, 'passiveobject')
        monsters = registry(self.pvf, 'monster')
        requests = set()
        for path in self.pvf.by_path:
            if path.endswith('.key'):
                for block in re.findall(rb'\[CREATE PASSIVEOBJECT\](.*?)\[/CREATE PASSIVEOBJECT\]',
                                        self.pvf.read(path), re.S | re.I):
                    requests.add(int(re.search(rb'\[INDEX\]\s*(\d+)', block, re.I)[1]))
        self.assertTrue(requests)
        sources = [objects[i] for i in requests if i in objects]
        images, _, _ = script_dependencies(self.pvf, sources, objects, monsters)
        required = {n for n, r in self.review.items() if r['范围'] == 'APC 动作'}
        self.assertEqual(set(images) & self.review.keys(), required)
        self.assertTrue(required <= self.added)

    def test_all_frames(self):
        """逐个核对新增 IMG 的全部帧和 ANI 引用的索引，检查链接帧以及非空像素。"""
        used = {path: set() for path in self.added}
        for script in self.doc['scripts']:
            if not script.endswith('.ani'):
                continue
            clip = parse(self.pvf.read(script))
            for f in clip['frames']:
                index = f['image_path_index']
                if index >= 0:
                    name = sprite(clip['image_paths'][index]['text'])
                    if name in used:
                        used[name].add(f['image_frame'])
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        total = selected = 0
        for package in self.doc['packages']:
            path = CLIENT / package['output']
            with path.open('rb') as stream:
                for entry in read_index(stream, path.stat().st_size, key):
                    name = normalize(entry['path'])
                    stream.seek(entry['offset'])
                    data = stream.read(entry['bytes'])
                    image = parse_img(data)
                    frames = used.pop(name)
                    decoded = {i for i in range(len(image['frames']))
                               if decode_pixels(data, image, i)[1] is not None}
                    self.assertTrue(frames and frames <= set(range(len(image['frames']))), name)
                    self.assertTrue(frames & decoded, name)
                    total += len(image['frames'])
                    selected += len(frames)
        self.assertFalse(used)
        print(f'逐帧检查 {len(self.added)} 张 IMG，{total} 帧，ANI 实际引用 {selected} 个图集帧')


if __name__ == '__main__':
    unittest.main()
