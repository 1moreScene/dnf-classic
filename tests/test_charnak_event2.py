"""斯顿雪域两种活动声明的原指令、原 DGN 和参考服调用边界。"""
import re
import unittest
from collections import Counter
from io import BytesIO
from zipfile import ZipFile

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from audit_death_actions import registry, relative
from exe_disasm import load_pe
from noirpera_event2_evidence import PATTERNS, ROOT, SOURCE, server_package
from reference_noirpera_event2_exe import event_readers
from reference_pvf import Archive
from test_monster_slot_evidence import Constructors, dispatch
from version_manifest import load_sources

CHANCES = {
    40: (10000, 8000), 41: (1500, 1500), 42: (10000, 8000),
    43: (9000, 7000), 44: (9000, 7000), 45: (10000, 7000), 141: (1000, 1000),
}


class CharnakEvent2(unittest.TestCase):
    """分别读取 8AD0A8 和 8ACF69 并定位参考服实际消费的标签。"""

    @classmethod
    def setUpClass(cls):
        """全部活动相关引用只读同版 PVF。"""
        cls.original = Archive.open(load_sources()['client'] / 'Script.pvf')

    def test_seven_declarations(self):
        """完整比较原客户端与本地同名 DGN，再按标签送各自的原生路径。"""
        original = self.original
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')
        dgn = registry(original, 'dungeon')
        cases = []
        for index, (first, second) in CHANCES.items():
            path = dgn[index]
            body = original.read(path)
            self.assertEqual(local.read(path), body)
            fields = re.findall(rb'\[(event monster2?)\](.*?)\[/\1\]', body, re.S)
            self.assertEqual([tag for tag, _ in fields], [b'event monster', b'event monster2'])
            numbers = [list(map(int, values.split())) for _, values in fields]
            self.assertEqual(numbers, [[1, first, 61728, 1, 300, 80, 1],
                                       [1, second, 61459, 1, 300, 1, 1]])
            cases.extend([[row] for row in numbers])
        # 原验证器按两种读取器分别执行全部输入。每份声明只取自己标签对应的分支。
        result = event_readers(cases)
        for i, (values,) in enumerate(cases):
            kind = i % 2
            row = result[i + kind*len(cases)]
            self.assertEqual(row['kind'], kind+1)
            self.assertEqual(row['stages'], [dict(input=values, accepted=True, total_weight=300,
                                                   header=values[:2], entries=[values[2:]])])
        mob = registry(original, 'monster')[61459]
        self.assertEqual(mob, 'monster/newmonsters/eventbak/eventbak3.mob')
        self.assertEqual(local.read(mob), original.read(mob))
        motions = re.findall(r'`([^`]+\.(?:act|ai))`', original.read(mob).decode('cp949'), re.I)
        names = Counter(m.lower() for m in motions)
        self.assertEqual(names, {**{'action/' + name + '_.act': 1 for name in
                                   ('die', 'stay', 'move', 'damage1', 'damage2')},
                                 **{'ai/' + name + '.ai': 4 for name in
                                    ('event', 'destinationselect', 'action', 'movemethod')}})
        for name in names:
            path = relative(mob, name)
            self.assertEqual(local.read(path), original.read(path))

    def test_positions(self):
        """对七个地下城的普通、封印和指定地图均只核对可用坐标，保持原活动标志。"""
        maps = registry(self.original, 'map')
        for start, end, seal, counts in [
                (5601, 5611, 60028, {4: 12}), (5801, 5803, None, {4: 3}),
                (9000, 9011, 60030, {3: 4, 4: 9}), (9200, 9211, 60032, {3: 8, 4: 5}),
                (9100, 9108, 60029, {3: 4, 4: 6}), (9300, 9310, 60031, {3: 4, 4: 8}),
                (16010, 16024, 60027, {3: 5, 4: 11})]:
            totals = Counter()
            for index in [*range(start, end+1)] + ([seal] if seal else []):
                doc = self.original.read(maps[index])
                body, = re.findall(rb'\[event monster position\](.*?)\[/event monster position\]', doc, re.S)
                coords = list(map(int, body.split()))
                self.assertEqual(len(coords) % 3, 0)
                totals[len(coords)//3] += 1
                self.assertNotRegex(doc, rb'(?<!\d)61459(?!\d)')
            self.assertEqual(totals, counts)

    def test_original_factory_and_references(self):
        """核对 7C22C0 原工厂与整个原 PE 中的 61459 常量，排除相对转移操作数。"""
        self.assertEqual(dispatch(Constructors(), 61459),
                         ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'])
        raw, base, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
        for value in (b'61459', '61459'.encode('utf-16le'), (61459).to_bytes(4, 'little'),
                      (1246546800).to_bytes(4, 'little')):
            self.assertNotIn(value, raw)
        refs = {base+m.start() for m in re.finditer((61459).to_bytes(2, 'little'), raw)}
        decoder = Cs(CS_ARCH_X86, CS_MODE_32)
        for addr in (0x51fe48, 0x533168, 0x6dc688, 0x6f5528, 0x79aae8, 0x8db498,
                     0x8deb86, 0xa4fc68, 0xb3bbcb, 0xcf4776):
            _, length, mnemonic, _ = next(decoder.disasm_lite(raw[off(addr):off(addr)+5], addr))
            self.assertEqual((length, mnemonic), (5, 'jmp' if addr == 0xcf4776 else 'call'))
            refs.remove(addr + (2 if addr in (0xa4fc68, 0xcf4776) else 1))
        self.assertEqual(refs, set())

    def test_gourd_and_expiry(self):
        """区分打破葫芦的表现、历史物品截止时间、任务正文和怪物生成时间。"""
        a = self.original
        directory = 'monster/newmonsters/eventbak/'
        mob = a.read(directory+'eventbak3.mob')
        self.assertRegex(mob, rb'\[attack action\]\s*\[/attack action\]')
        self.assertIn(b'`[fixture]`', mob)
        for name, value in [('event', -1), ('destinationselect', -1), ('action', -1), ('movemethod', 0)]:
            lines = a.read(directory+'ai/'+name+'.ai').decode('cp949').splitlines()
            self.assertEqual(lines, ['[ai pattern]', '[return]', str(value), '[/ai pattern]'])
        death = ' '.join(a.read(directory+'action/die_.act').decode('cp949').split())
        self.assertIn('[CREATE PASSIVEOBJECT] [INDEX] 8889', death)
        self.assertIn('[LEVEL] 0 [POS] 0 0 60', death)
        self.assertEqual(death.count('[PARTICLE]'), 4)
        self.assertNotIn('[SUMMON MONSTER]', death)
        boom = registry(a, 'passiveobject')[8889]
        self.assertIn(b'[DESTROY]', a.read(relative(boom, 'Action/FireExplosion.act')))
        drop = mob.split(b'[independent drop]')[1].split(b'[/indepandant drop]')[0].split()
        self.assertEqual([int(n) for n in drop[::11]], [7595, 7597, 7598, 7600])
        items = a.read('stackable/stackable.lst').splitlines()
        for n in (7595, 7600):
            item = items[items.index(str(n).encode())+1].decode().strip('`')
            self.assertRegex(a.read('stackable/'+item.lower()), rb'\[expiration date\]\s+1246546800\b')
        self.assertNotIn(b'09_200_', a.read('quest/quest.lst').lower())
        for k, item in ((1, 7595), (2, 7600)):
            text = a.read(f'quest/event/09_200_{k}.qst').decode('cp949')
            self.assertIn(f'[int data] {item} 200 [/int data]', ' '.join(text.split()))
        self.assertIn(b'100 Fatigue Points', a.read('quest/quest.kor.str'))

    def test_reference_server(self):
        """固定完整参考服包并反查活动 36 的读者。负检索不外推其他发行版。"""
        package = server_package()
        self.assertEqual(package['sha256'], '3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d')
        self.assertEqual((len(package['files']), package['decoded_text_files']), (227, 211))
        self.assertFalse(any(entry['managed_candidate'] for entry in package['files']))
        self.assertEqual({k: len(v) for k, v in package['hits'].items()},
                         {'event_monster2': 0, 'monster_61459': 0, 'event_monster': 6})
        with ZipFile(SOURCE) as archive:
            for filename, lines in {
                'VillageSiegeAndEvents.cs': {722: 'new(36, Effect.EventMonsters, 0)'},
                'DungeonEntryHandler.cs': {790: 'prepareObjectDrops(dungeon, false, roomMembers)'},
                'CharacterStore.DungeonState.cs': {17: 'start_time<=?1 AND end_time=0'},
                'CharacterStore.EventsAndSiege.cs': {449: 'start_time<=?1 AND end_time=0'},
                'DropAndLootRules.cs': {426: '7595', 429: 'ReadItemExpiry', 431: 'expiry.Absolute <= now'},
                'DungeonRoomsHandler.cs': {9: 'AppendEventMonsters(', 17: 'effects.EventMonsters',
                                           19: '"[event monster]"', 21: 'ReadEventMonsterRules(values',
                                           48: 'PlanEventMonsters(rules, rooms, random)',
                                           495: 'AppendEventMonsters(services, world, room)'},
            }.items():
                path, = [p for p in archive.namelist() if p.split('/')[-1] == filename]
                source = archive.read(path).decode('utf-8-sig').splitlines()
                for number, text in lines.items():
                    self.assertIn(text, source[number-1])
            with ZipFile(BytesIO(archive.read('Citris60-Server/config/strings_zh_cn.zip'))) as names:
                texts = [names.read(p).decode('gb18030') for p in names.namelist()]
                self.assertEqual(len(texts), 20)
                self.assertEqual([line for text in texts for line in text.splitlines()
                                  if re.search(r'event_bak3|200万大奖|(?<!\d)61459(?!\d)|event[ _]?monster[ _]?2',
                                               line, re.I)], ['event_bak3>200万大奖'])
        local_sources = list((ROOT / 'references/Citris60-Server/src').rglob('*.cs'))
        self.assertTrue(local_sources)
        for file in local_sources:
            content = file.read_text(encoding='utf-8-sig')
            for key in ('event_monster2', 'monster_61459'):
                self.assertIsNone(re.search(PATTERNS[key], content, re.I), str(file))


if __name__ == '__main__':
    unittest.main()
