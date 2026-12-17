"""用正式城镇、选图、首房和回城流程核对装备的常驻属性与战斗效果。"""
from collections import Counter
from contextlib import closing
from hashlib import sha256
import sqlite3
import struct
import sys
import unittest

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
import test_characters as characters
import test_dungeon_session as session

sys.path.insert(0, str(characters.ROOT / 'tools'))
from exe_disasm import load_pe
from item_script_research import Archive, EXE_HASH, ROOT, decode, lex, registry


class EquipmentSources(unittest.TestCase):
    """同版本客户端的场景分派、恢复重置与全注册表扫描。"""

    def test_scene_dispatch(self):
        """从虚表读取更新入口，核对城镇速度、角色恢复、定时事件和入场时钟。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(sha256(raw).hexdigest(), EXE_HASH)
        engine = Cs(CS_ARCH_X86, CS_MODE_32)

        def pointer(address):
            """按 PE 节表读取虚函数地址。"""
            return struct.unpack_from('<I', raw, offset(address))[0]

        def instruction(address):
            """只在已核对的指令边界解码一条指令。"""
            start = offset(address)
            op = next(engine.disasm(raw[start:start+15], address, count=1))
            return op.mnemonic, op.op_str

        self.assertEqual(instruction(0x4a8b75), ('call', 'dword ptr [eax + 0x194]'))
        town = pointer(0xd0a8c4 + 0x194)
        self.assertEqual(town, 0x4b6ff0)
        self.assertEqual(instruction(0x4b7081), ('lea', 'ecx, [eax + 0x388]'))
        calls = {i.op_str for i in engine.disasm(raw[offset(town):offset(0x4b78ca)], town)
                 if i.mnemonic == 'call'}
        self.assertIn('0x4ba0e0', calls)
        self.assertTrue(calls.isdisjoint({'0x4ec9b0', '0x4cbd70', '0x4bca10'}))
        self.assertEqual(pointer(0xdf1844 + 0x194), 0x787780)
        self.assertEqual(instruction(0x7877a3), ('call', '0x4cf040'))
        self.assertEqual(instruction(0x4cf128), ('call', '0x4ec9b0'))
        self.assertEqual(instruction(0x4eca1e), ('call', '0x4cbd70'))
        self.assertEqual(instruction(0x4cc010), ('call', 'dword ptr [edx + 0x59c]'))
        self.assertEqual(pointer(0xdf1844 + 0x59c), 0x4da920)
        self.assertEqual(instruction(0x4da958), ('jmp', '0x4bca10'))
        self.assertEqual(instruction(0x4cd06e), ('push', '9'))
        self.assertEqual(instruction(0x4cd072), ('call', 'dword ptr [edx + 0x1d0]'))
        self.assertEqual(instruction(0x51f313), ('call', 'dword ptr [edx + 0x10]'))
        self.assertEqual(pointer(0xdf1844 + 0x10), 0x4d3ce0)
        self.assertEqual(instruction(0x4d3d17), ('jmp', '0x4e5c50'))
        self.assertEqual(instruction(0x4e5cfb), ('call', '0x4bdb60'))
        self.assertEqual(instruction(0x4bdc09), ('lea', 'ecx, [esi + 0x80]'))

    def test_registry(self):
        """逐编号扫描全部 EQU，包含套装和装扮，不将说明、注释或反引号参数当作标签。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        rows = registry(archive, 'equipment/equipment.lst')
        self.assertEqual(len(rows), 24332)
        counts, modules, negative = Counter(), set(), []
        for row in rows:
            tokens, _, errors = lex(decode(archive.read(row['path']))[1])
            self.assertFalse(errors, row)
            for i, token in enumerate(tokens):
                if token['kind'] != 'tag':
                    continue
                tag = token['value'].lower()
                counts[tag] += 1
                if tag in ('[hp regen speed]', '[mp regen speed]'):
                    rate = int(tokens[i+1]['value'])
                    if rate < 0:
                        negative.append((row['id'], tag, rate))
                if tag == '[module]':
                    for arg in tokens[i+1:]:
                        if arg['kind'] == 'tag':
                            break
                        modules.add(arg['value'].strip(chr(96)))
        self.assertEqual(negative, [(27564, '[hp regen speed]', -340)])
        self.assertEqual(modules, {'[dungeon]', '[warroom]', '[dead tower]', '[pvp]'})
        for tag, count in {'[hp regen speed]': 264, '[mp regen speed]': 2617,
                           '[if]': 1305, '[then]': 1305, '[item aura]': 53, '[aura active]': 7,
                           '[time]': 6, '[room list move speed rate]': 10}.items():
            self.assertEqual(counts[tag], count, tag)


class TownEquipment(unittest.TestCase):
    """临时账号与离屏客户端走正式的频道通知和场景时钟。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    create = session.DungeonSession.create

    def equip(self, items, stamina=100):
        """仅在临时数据库装入穿戴实例，属性和效果由生产代码从 PVF 取得。"""
        self.create()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_progress(character_id,stamina) '
                       'SELECT character_id,? FROM characters', (stamina,))
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                           'SELECT character_id,3,?,?,? FROM characters', items)

    def test_apophis(self):
        """城镇停留、跨区和加载不扣血，首房只结算进图后的时间，放弃回城后停止。"""
        self.equip([(9, 27564, 35)])
        events = session.gate_events()
        events[3:3] = [dict(type='checkpoint', name='start'),
                       dict(type='tick', milliseconds=30000), dict(type='checkpoint', name='town')]
        events += [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='checkpoint', name='entry'),
            dict(type='tick', milliseconds=500), dict(type='checkpoint', name='fight'),
            dict(type='key', key='Escape'), dict(type='click', control='system:town'),
            dict(type='wait_server'), dict(type='wait_status', stamina=10, used_fatigue=1),
            dict(type='checkpoint', name='back'), dict(type='tick', milliseconds=5000),
            dict(type='checkpoint', name='end')]
        report, _ = self.ui(events)
        points = report['checkpoints']
        self.assertEqual(points['entry']['flow']['page'], 'dungeon')
        self.assertEqual(points['back']['flow']['page'], 'town')
        status = {k: v['game_ui']['status'] for k, v in points.items()}
        self.assertEqual(status['start']['attributes']['values']['[hp regen speed]']['base'], -340)
        for name in ('town', 'gate', 'entry'):
            self.assertEqual(status[name]['hp'], status['start']['hp'], name)
        self.assertEqual(status['fight']['hp']['value'], status['entry']['hp']['value'] - 1)
        for resource in ('hp', 'mp'):
            self.assertEqual(status['back'][resource], status['end'][resource])

    def test_title_and_aura(self):
        """虚弱时保留称号的城镇移速，跨过 40 秒不会发动定时属性、光环或正向恢复。"""
        self.equip([(10, 26228, 0), (16, 20027, 0)], stamina=10)
        report, _ = self.ui([
            dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
            dict(type='checkpoint', name='before'), dict(type='tick', milliseconds=41000),
            dict(type='checkpoint', name='after')])
        points = report['checkpoints']
        before = points['before']['game_ui']['status']
        values = before['attributes']['values']
        self.assertEqual(before['attributes']['stamina'], 10)
        self.assertEqual(values['[hp regen speed]']['base'], 50)
        self.assertEqual(values['[mp regen speed]']['base'], 49)
        self.assertAlmostEqual(points['after']['town']['player']['speed_multiplier'], 1.15)
        self.assertEqual(points['after']['game_ui']['status'], before)


if __name__ == '__main__':
    unittest.main()
