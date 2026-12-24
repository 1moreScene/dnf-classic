"""逐行核对精英怪和领主原攻击槽、初始开关和 Citris-60 的派生类。"""
import csv
from pathlib import Path
import re
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))

from monster_reaction_evidence import Constructors
from audit_death_actions import registry, relative
from reference_pvf import Archive


def dispatch(image, index):
    """执行 7C22C0，从最终写入的虚表读取 RTTI、更新、换状态和 AI 入口。"""
    image.selected = None
    image.call(0x7C22C0, 0, index, 18, 0, 0)
    _, ctor = image.selected
    tables = [int(args.split(', ')[1], 16) for _, op, args in image.code(ctor)
              if op == 'mov' and re.fullmatch(r'dword ptr \[e[sd]i\], 0x[0-9a-f]+', args)
              and int(args.split(', ')[1], 16) >= 0xDF0000]
    table = tables[-1]
    name = bytes(image.cpu.mem_read(image.read(image.read(table - 4) + 12) + 8, 90))
    entries = [ctor, table, *(image.read(table + n) for n in (0x194, 0x238, 0x60C))]
    return [name.split(b'\0')[0].decode()[4:-2], *(f'{n:x}' for n in entries)]


class MonsterSlots(unittest.TestCase):
    def test_passive_factory(self):
        """执行 610710，核对派生类的实际构造入口和更新虚表。"""
        from unicorn import UC_HOOK_CODE
        image = Constructors()
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61A03C)
        for index, site, constructor in (
            (22209, 0x613DA6, 0x5F6410),
            (30023, 0x61644B, 0x6047F0), (30024, 0x616485, 0x604860),
            (30035, 0x616622, 0x604860), (30077, 0x616A29, 0x6047F0),
            (30078, 0x616A63, 0x604860), (30200, 0x6172AD, 0x605920),
            (30028, 0x616CEC, 0x604EE0), (30250, 0x6190F1, 0x5F12C0),
            (48012, 0x618CEA, 0x5F0970), (8857, 0x610BD3, 0x439EA0),
            (8169, 0x610BD3, 0x439EA0), (8172, 0x61243A, 0x5F3E80),
        ):
            with self.subTest(index=index):
                image.selected = None
                image.call(0x610710, 0, index, 0)
                self.assertEqual(image.selected, (site, constructor))
        self.assertEqual(image.read(0xD66520 + 0x10), 0x577E00)
        self.assertEqual(image.read(0xD88BA4 + 0x194), 0x6CB990)
        self.assertEqual(image.read(0xD58C44 + 0x194), 0x6B62F0)
        self.assertEqual(image.read(0xD58C44 + 0x374), 0x6B5C70)
        self.assertEqual(image.read(0xEC3BF4 + 4), 0x5B8FF0)
        self.assertEqual(image.read(0xE7A51C + 0x10), 0x843E00)

    def test_consumers(self):
        """核对当前动作的施法分支、附层、投掷和粒子消费者，避免仅凭脚本推断。"""
        import hashlib
        self.assertEqual(hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        image = Constructors()
        for address, op, args in (
            (0x7D8E33, 'test', 'eax, eax'), (0x7D8E35, 'setle', 'al'),
            (0x7D8E90, 'test', 'eax, eax'), (0x7D8E92, 'setle', 'cl'),
            (0x85087E, 'je', '0x8508b8'), (0x850953, 'je', '0x850962'),
            (0x84FF78, 'inc', 'dword ptr [ebx + 0x3080]'),
            (0x84FF80, 'mov', 'byte ptr [ebx + 0x3014], 1'),
            (0xAF4EBA, 'push', '0xec7600'), (0xAF2BC0, 'call', '0xaf32d0'),
            (0x5B9055, 'call', 'dword ptr [ebx + 0x40c]'),
            (0x5B9067, 'call', '0x578ea0'),
            (0x4A8B4D, 'call', '0xae7840'), (0x4A8B6C, 'call', '0xae7840'),
            (0xAE7AB2, 'call', 'dword ptr [eax + 0x110]'),
            (0xAE7AB8, 'cmp', 'esi, eax'), (0xAE7ABA, 'je', '0xae7add'),
            (0x7ABAC3, 'call', 'dword ptr [edi + 0x3b0]'),
            (0x7ABAD0, 'call', 'dword ptr [edi + 0x104]'),
            (0x7ABAF6, 'call', 'dword ptr [edi + 0x108]'),
            (0x6C0B0C, 'call', '0xbc7400'), (0x6C0B3E, 'call', '0x522130'),
            (0x6C0BDF, 'add', 'edi, 0x18'), (0x6CBAB6, 'call', '0x520160'),
            (0x6CA233, 'call', '0x6ca070'), (0x84428A, 'call', '0x844ea0'),
            (0x8429DB, 'push', '0x1b58'), (0x843E38, 'cmp', 'eax, 0x1e0'),
            (0x84409D, 'push', '0x762a'), (0x8440D9, 'push', '0xbb8c'),
            (0x6B6470, 'call', '0x6748e0'), (0x8440DF, 'call', '0x4fa3a0'),
        ):
            self.assertEqual(image.code(address)[0], (address, op, args))
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        mobs = registry(archive, 'monster')
        for index in (56103, 61806):
            self.assertNotIn(b'[proc action]', archive.read(mobs[index]).lower())

    def test_factory(self):
        """旧表固定原槽，不依赖本轮战斗模板筛选结果。每个 MOB 单独执行一次原工厂。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        monsters = registry(archive, 'monster')
        image = Constructors()
        checked, seen = {}, set()
        with (ROOT / 'docs/pvf-script/evidence/monster-slots.tsv').open(encoding='utf8') as f:
            for row in list(csv.reader(f, delimiter='\t'))[1:]:
                index, slot = map(int, row[:2])
                self.assertNotIn((index, slot), seen)
                seen.add((index, slot))
                if index not in checked:
                    checked[index] = dispatch(image, index)
                self.assertEqual(checked[index], row[3:9], index)
                owner = monsters[index]
                text = archive.read(owner).decode('cp949', 'replace')
                fields = {}
                for tag, block in re.findall(r'(?ms)^\[([^\]]+)\](.*?)(?=^\[|\Z)', text):
                    fields['attack action' if tag == 'action list' else tag] = block
                names = {tag: re.findall(r'`([^`]*)`', fields.get(tag, ''))
                         for tag in ('attack motion', 'attack action', 'attack info')}
                kinds = fields.get('attack kind', '').split()
                actions = names['attack motion'] or names['attack action']
                self.assertEqual(relative(owner, actions[slot]), row[9], (index, slot))
                enabled = slot * 12 >= len(kinds) or int(kinds[slot * 12 + 3]) != 0
                self.assertEqual(str(enabled), row[2], (index, slot))
                self.assertIn(row[9], archive.by_path)
        self.assertEqual((len(checked), len(seen)), (38, 68))


if __name__ == '__main__':
    unittest.main()
