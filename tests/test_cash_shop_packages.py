"""从 Citris-60 在售货号逐层读取礼包，独立核对结算应答应包含的物品。"""
from collections import Counter
from functools import cache
import json
import re
import struct
from typing import NamedTuple
import unittest

from consumable_research import declarations
from item_script_research import Archive, ROOT, load_sources, registry


class Package(NamedTuple):
    """保留商城物品编号、点券价格和按脚本顺序展开的发放明细。"""
    item: int
    price: int
    rewards: tuple[tuple[int, int], ...]


@cache
def _catalog():
    """只读启用的商城表和可达的 STK、EQU，不按礼包名称或物品编号范围推断奖励。"""
    source = Archive.open(load_sources()['client'] / 'Script.pvf')
    tables = ('etc/newcashshop.etc', 'stackable/stackable.lst', 'equipment/equipment.lst')
    scripts = {path: source.read(path) for path in tables}
    paths = {r['id']: r['path'] for table in tables[1:] for r in registry(source, table)}
    packages, contents, types = {}, {}, {}

    def expand(item, count=1, parents=()):
        """本版在售礼包只有固定编号和数量对，出现其他奖励段时要求重新核实。"""
        path = paths[item]
        if path not in scripts:
            scripts[path] = source.read(path)
        fields = declarations(scripts[path])
        if fields.get('[stackable type]', [None])[0] != '[cera package]':
            types[item] = fields['[equipment type]'][0]
            yield item, count
            return
        tags = {k for k in fields if k.startswith('[package data')}
        if item in parents or tags != {'[package data]'} or '[/package data]' not in fields:
            raise ValueError(f'循环引用或未核对的礼包奖励段 {path}')
        contents[item] = fields
        values = iter(map(int, fields['[package data]']))
        for child, amount in zip(values, values, strict=True):
            yield from expand(child, count * amount, (*parents, item))

    rows = declarations(scripts[tables[0]])['[package]']
    for offset in range(0, len(rows), 10):
        goods, item, gold, medal, price, _, sticker, limit, first, second = rows[offset:offset + 10]
        if (gold, medal, sticker, limit, first, second) != ('0', '0', '2', '0', '-1', '-1'):
            raise ValueError(f'在售礼包条件发生变化 {goods}')
        if int(goods) in packages:
            raise ValueError(f'商城货号重复 {goods}')
        packages[int(goods)] = Package(int(item), int(price), tuple(expand(int(item))))
    return packages, contents, types, scripts


def cash_packages():
    """频道测试按货号取出原始 PVF 的价格和完整物品明细。"""
    return _catalog()[0]


class CashShopPackages(unittest.TestCase):
    """核对本版全部在售礼包和原始中文说明之间的差异。"""

    def test_rewards(self):
        """逐项核对最终物品和件数，保留只含头套及含子礼包的商品。"""
        packages, contents, types, _ = _catalog()
        self.assertEqual((len(packages), len(contents), len(types)), (421, 443, 3264))
        self.assertEqual(len(set(contents) - {p.item for p in packages.values()}), 22)
        self.assertEqual(Counter(p.price for p in packages.values()),
                         {6000: 32, 19800: 73, 34800: 228, 34900: 88})
        self.assertEqual(Counter(len(p.rewards) for p in packages.values()),
                         {1: 32, 5: 27, 7: 12, 8: 124, 9: 226})
        slots = Counter()
        for goods, package in packages.items():
            self.assertIn(package.item, contents)
            self.assertEqual(len(dict(package.rewards)), len(package.rewards), goods)
            for item, count in package.rewards:
                self.assertEqual(count, 1, (goods, item))
                slots[types[item]] += count
        self.assertEqual(sum(slots.values()), 3277)
        self.assertEqual(slots, {
            '[hat avatar]': 421, '[coat avatar]': 389, '[shoes avatar]': 389,
            '[pants avatar]': 372, '[waist avatar]': 365, '[hair avatar]': 362,
            '[breast avatar]': 355, '[face avatar]': 350, '[skin avatar]': 274,
        })

    def test_dream_fighter(self):
        """中文说明提及两种称号，原主包只指向子包，子包只列九件装扮。"""
        packages, contents, types, _ = _catalog()
        text = (load_sources()['client'] / 'Strings/stackable.txt').read_text('gbk')
        labels = dict(re.findall(r'(?m)^(explain_\d+)>(.*)$', text))
        mentioned = {}
        for goods, package in packages.items():
            fields = contents[package.item]
            for key in fields.get('[explain]', []):
                explanation = labels[key.removeprefix('<13::').removesuffix('>')]
                if '称号' in explanation:
                    self.assertIn('梦幻斗士白金', explanation)
                    self.assertEqual(explanation.count('称号'), 2)
                    mentioned[goods] = package.item
        self.assertEqual(mentioned, dict(zip(range(80001089, 80001112, 2), range(163, 186, 2))))
        for goods, item in mentioned.items():
            self.assertEqual(contents[item]['[package data]'], [str(item + 1), '1'])
            rewards = packages[goods].rewards
            self.assertEqual(len(rewards), 9)
            self.assertEqual(contents[item + 1]['[package data]'], [str(n) for pair in rewards for n in pair])
            self.assertTrue(all(types[i].endswith(' avatar]') for i, _ in rewards), goods)

    def test_runtime_scripts(self):
        """项目宽屏归档中的三张登记表及全部在售礼包依赖应与本机原版逐字节一致。"""
        scripts = _catalog()[3]
        runtime = Archive.open(ROOT / 'dnf-client/Script.pvf')
        for path, raw in scripts.items():
            self.assertTrue(runtime.read(path) == raw, path)

    def test_previews(self):
        """按原版优先级核对 126、127 号窗的图片和帧号来源，并检查重封清单覆盖范围。"""
        from exe_disasm import load_pe
        packages, contents, _, _ = _catalog()
        items = {p.item for p in packages.values()}
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        legacy = set()
        paths = {'choosukavatar.img', '2008childrensdayeventavatar.img', 'citris_pkg_preview.img'}
        for group in (range(74, 84), (112, *range(115, 132, 2))):
            for item, expected in zip(group, (4, 5, 2, 3, 0, 1, 6, 7, 8, 9), strict=True):
                branch = raw[offset(0xA28F74 + item - 63)]
                dest, = struct.unpack_from('<I', raw, offset(0xA28F48 + 4 * branch))
                self.assertEqual(struct.unpack_from('<I', raw, offset(dest + 6)), (expected,))
                legacy.add(item)
        tag = '[avatar package preview info]'
        script = {i for i in items if tag in contents[i]}
        for item in script:
            path, frame = contents[item][tag]
            self.assertGreaterEqual(int(frame), 0)
            paths.add(path.lower().split('/')[-1])
        client = ROOT / 'dnf-client'
        dll = json.loads((client / 'native/cash-shop-zh.json').read_bytes())['previews']
        self.assertCountEqual(dll.values(), range(368))
        self.assertEqual(set(map(int, dll)), items - script)
        self.assertEqual((len(legacy), len(script), len(items - legacy - script)), (20, 53, 348))
        manifest = json.loads((client / 'cash-shop-preview.json').read_bytes())
        self.assertEqual(set(manifest['image_candidates']), {'sprite/interface/cashshop/' + p for p in paths})


if __name__ == '__main__':
    unittest.main()
