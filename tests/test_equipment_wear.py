"""普通装备所需技能的原指令、声明、客户端说明及事务回归。"""
from contextlib import closing
import itertools
import json
import os
import mysql_database
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from reference_dungeon_exe import DungeonMachine, loading_data
from reference_equipment_stats_exe import OriginalEquipment
from reference_equipment_wear_exe import OriginalWear
from reference_pvf import Archive, fixture
import test_characters as characters
import test_equipment as equipment
from test_equipment import right_click
from test_equipment_parser import HEADER
from test_item_sets import strings
from test_pvf import ROOT, call
from test_skill_info import checkpoint
from test_skill_quickslot import ENTER, drag, pointer
import test_town_presence as presence

PROBE = ROOT / 'target/debug/examples' / ('equipment_wear_probe.exe' if os.name == 'nt' else 'equipment_wear_probe')
JOBS = ['[swordman]', '[fighter]', '[gunner]', '[mage]', '[priest]', '[at gunner]']


class WearRequirements(unittest.TestCase):
    """使用已释放说明字段的正式运行时目录核对所需技能。"""

    @classmethod
    def setUpClass(cls):
        """构建普通装备探针和真实 PVF 工具，初始化同版本原指令。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-game',
                        '--example', 'equipment_wear_probe'], cwd=ROOT, check=True)
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-tools'],
                       cwd=ROOT, check=True)
        cls.native = OriginalWear()

    def probe(self, cases):
        """同一目录依次检查所有记录，读出编号、查询和布尔结果。"""
        result = subprocess.run([PROBE], input=''.join(json.dumps(case) + '\n' for case in cases),
                                cwd=ROOT, capture_output=True, encoding='utf8', timeout=180)
        self.assertEqual(result.returncode, 0, result.stderr)
        return [json.loads(line) for line in result.stdout.splitlines()]

    def test_registered(self):
        """逐件核对 315 件真实 EQU，有无技能、同编号零级、错误职业和最低等级。"""
        subprocess.run([sys.executable, '-X', 'utf8', 'tools/equipment_wear_evidence.py', '--check'],
                       cwd=ROOT, check=True)
        evidence = json.loads((ROOT/'docs/pvf-script/evidence/equipment-wear-exe.json').read_bytes())
        self.assertEqual(len(evidence['equipment']), 315)
        cases, expected = [], []
        for row in evidence['equipment']:
            self.assertEqual(row['type'], '[weapon]')
            job, skill, minimum = JOBS.index(row['job']), row['skill'], row['minimum']
            for actual, level, skills in [(job, max(1, minimum), {skill: 1}), (job, 60, {}),
                                          (job, 60, {skill: 0}), ((job + 1) % len(JOBS), 60, {skill: 1}),
                                          (job, max(1, minimum - 1), {skill: 1})]:
                result, _ = self.native.evaluate(skill, {k: (v, v) for k, v in skills.items()},
                                                 job=actual, jobs=(job,), level=level, minimum=minimum)
                cases.append(dict(item=row['id'], slot=9, job=actual, level=level, skills=skills))
                expected.append((skill, bool(result)))
        for case, result, (required, _, allowed) in zip(cases, expected, self.probe(cases), strict=True):
            self.assertEqual((required, allowed), result, case)

    def test_sentinel_scope_and_effective_level(self):
        """缺省、-1、技能零、边界以外编号、条件内同名字段与实际生效等级。"""
        cases, expected = [], []
        for required, rank in itertools.product((None, -1, -2, 0, 33, 221, 222, 289), (None, 0, 1, -1)):
            suffix = '' if required is None else f'[required skill] {required}\n'
            script = HEADER.decode() + suffix + '[then] [required skill] 99 [/then]'
            skills = {} if rank is None else {required if required is not None else 0: rank}
            accepted, _ = self.native.evaluate(required, {k: (int(v == 0), v) for k, v in skills.items()
                                                           if 0 <= k < 222}, slot=11, minimum=0)
            cases.append(dict(script=script, job=0, slot=11, level=20, skills=skills))
            skill = None if required in (None, -1) else required
            expected.append([skill, skill if skill in range(222) else None, bool(accepted)])
        self.assertEqual(self.probe(cases), expected)
        self.assertEqual(self.native.evaluate(33, {33: (0, 1)}), (1, 0xffffffff))
        self.assertEqual(self.native.evaluate(33, {33: (1, 0)}), (0, 0xff3232ff))
        self.assertEqual(self.native.evaluate(33, {}, local=False), (1, None))
        self.assertEqual(self.native.evaluate(33, {}, job=3, jobs=(0, 1)), (0, 0xff3232ff))
        self.assertEqual(self.native.lookups, [(0, 33)])

    def test_invalid_declarations(self):
        """重复、缺参、多参、整数越界和非整数不得伪装成无限制装备。"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'test.pvf'
            for value in ('', '`33`', '33 34', '2147483648', '-1 [required skill] 33'):
                with self.subTest(value=value):
                    path.write_bytes(fixture([('test.equ', HEADER + f'[required skill] {value}'.encode())]))
                    call('equipment', path, 'test.equ', ok=False)

    def test_unpurified_before_seal(self):
        """原请求和 Rust 判断对照全部增幅选项；数值为 128 不影响选项比较。"""
        cases, expected = [], []
        for option, rank in itertools.product(range(256), (0, 1)):
            unsealed = self.native.request(option, 0, rank)
            sealed = self.native.request(option, 1, rank)
            self.assertEqual(sealed, 'seal' if unsealed == 'continue' else unsealed)
            if not rank:
                self.assertEqual(sealed, 'reject')
            elif option == 128:
                self.assertEqual(sealed, (43, 0x4ac1))
            else:
                self.assertEqual(unsealed, 'continue')
            cases.append(dict(item=28203, job=0, level=20, slot=9, skills={33: rank}, enhance_type=option))
            expected.append([33, 33, unsealed == 'continue'])
        self.assertEqual(self.probe(cases), expected)


class WearSession(unittest.TestCase):
    """通过独立账号、临时库、离屏鼠标和真实回环会话检查客户端与服务端。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    seed = equipment.EquipmentSession.seed

    def setup_items(self, learned=False):
        """角色等级满足光剑要求，手持普通短剑，背包放封装光剑和异职业装备。"""
        peer = self.seed([(0, 9, 28203, 123, 35, b'', 0), (0, 10, 30226, 123, 39, b'', 0),
                          (0, 11, 34214, 123, 35, b'', 0), (3, 9, 27000, 789, 25, b'', 0)])
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=20')
            db.execute('UPDATE character_items SET sealed=1 WHERE space=0')
            if learned:
                db.execute('INSERT INTO character_skills SELECT character_id,33,1 FROM characters')
        return peer

    def rows(self):
        """核对原槽、种子、耐久和封装位，拒绝请求不得提交任何部分结果。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            return db.execute('SELECT space,slot,item_id,additional,durability,sealed FROM character_items '
                              'ORDER BY space,slot').fetchall()

    def option(self, value):
        """只改临时库背包从九号格穿入的增幅类型，保留封装标志。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_items SET enhance_type=? WHERE space=0 AND slot=9', (value,))

    def check_requirement(self, point, key, expected):
        """独立从本机语言表构造 041D 文本，取真实绘制行的颜色。"""
        name = strings('Strings/skill.txt')[key]
        label = strings('native/ui-numbered-zh.str')[str(0x41d)] % name
        entries = point['ui']['item_info']['entries']
        self.assertEqual([e['color'] for e in entries if e['text'] == label], [expected])

    def test_broken_equipment(self):
        """损坏旧件仍能登录和卸下，新穿入按实例检查，快捷键、右键和两向拖放共用。"""
        from test_skill_quickslot import key
        self.seed([(3, 9, 27000, 111, 0, b'', 0), (0, 3, 27000, 222, 0, b'', 0),
                   (0, 9, 27000, 333, 0, b'', 0), (0, 10, 27000, 444, 1, b'', 0)]).close()
        events = ENTER + [dict(type='key', key='I'), pointer(523, 132), checkpoint('broken')]
        events += right_click(348, 220) + [checkpoint('right')]
        events += drag((348, 220), (523, 132)) + [checkpoint('forward')]
        events += drag((523, 132), (348, 220)) + [checkpoint('reverse')]
        events += [key('Digit1', True), key('Digit1', False), dict(type='wait_server'), checkpoint('key')]
        events += right_click(523, 132) + [checkpoint('off')]
        events += right_click(348, 220) + [checkpoint('empty')]
        events += right_click(378, 220) + [checkpoint('working')]
        frames = self.ui(events, 'broken-equipment')[0]['checkpoints']
        entries = frames['broken']['ui']['item_info']['entries']
        line = strings('native/ui-numbered-zh.str')[str(0x40b)] % (0, 35)
        self.assertEqual([e['color'] for e in entries if e['text'] == line], [0xff3232ff])
        for name in ('broken', 'right', 'forward', 'reverse', 'key', 'off', 'empty', 'working'):
            data = frames[name]['game_ui']['data']
            worn = [(i['additional'], i['durability']) for i in data['details'][0]['equipment']]
            expected = [] if name in ('off', 'empty') else [(444, 1)] if name == 'working' else [(111, 0)]
            self.assertEqual(worn, expected, name)
            self.assertEqual(data['inventory']['spaces']['0']['9']['additional'], 333)
        attributes = [frames[k]['game_ui']['status']['attributes'] for k in ('broken', 'off', 'working')]
        self.assertEqual(attributes[0], attributes[1])
        self.assertNotEqual(attributes[1], attributes[2])
        self.assertIn((0, 11, 27000, 111, 0, 0), self.rows())

    def test_repair_clears_mask(self):
        """同一场景修理背包、快捷栏和已穿戴实例，逐像素核对原红色遮罩与属性恢复。"""
        from test_item_hover import click
        from reference_characters import region
        from test_town import TownReference
        from test_npc import click as point
        from test_ui_runtime import png
        self.seed([(3, 9, 27000, 111, 0, b'', 0), (0, 3, 27000, 222, 0, b'', 0),
                   (0, 9, 27000, 333, 0, b'', 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_progress SET gold=10000')
        events = ENTER + presence.enter_street() + point(30, 235) + [click('npc:shop')]
        for name in ('broken', 'fixed'):
            if name == 'fixed':
                events += [click('shop:repair')] + point(348, 220) + [
                    click('repair:accept'), dict(type='wait_server'), click('shop:all'),
                    click('repair:accept'), dict(type='wait_server')]
            events += [dict(type='pointer_leave'),
                       dict(checkpoint(name), screenshot=str(self.root/f'{name}.png'))]
        events += [dict(type='key', key='Escape'), dict(type='key', key='I')] + right_click(348, 220)
        frames = self.ui(events, 'repair-mask')[0]['checkpoints']
        before, after = [b''.join(png(self.root/f'{name}.png')[2]) for name in ('broken', 'fixed')]
        frame = frames['broken']
        self.assertNotEqual(frame['game_ui']['status']['attributes'], frames['fixed']['game_ui']['status']['attributes'])
        reference = TownReference()
        reference.canvas = bytearray(after)
        for control in ('inventory:item:9', 'inventory:equipment:0', 'hud:item:0'):
            x, y = frame['ui']['states'][frame['control_names'].index(control)]['position']
            reference.sprite('interface/iteminventorywindow.img', 4, (x, y), alpha=0x4D)
            if control == 'hud:item:0':
                # A54067 在遮罩上层再绘制默认第一格键帽。
                reference.sprite('interface/option/shortcut.img', 46, (x, y))
            rect = (x, y, 28, 28)
            self.assertNotEqual(region(before, rect), region(after, rect), control)
            self.assertEqual(region(before, rect), region(reference.canvas, rect), control)
        self.assertIn((3, 9, 27000, 333, 35, 0), self.rows())

    def test_full_seal_and_no_maximum(self):
        """满耐久封装光剑提示解封，取消后仍保留封装，无耐久上限的称号正常穿入。"""
        self.setup_items(learned=True).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                       'VALUES(1,0,12,26001,0)')
        events = ENTER + [dict(type='key', key='I')] + right_click(348, 220)
        events += [checkpoint('confirm'), dict(type='click', control='seal:cancel')] + right_click(438, 220)
        frames = self.ui(events, 'full-seal')[0]['checkpoints']
        self.assertIn('seal:accept', frames['confirm']['control_names'])
        self.assertIn((0, 9, 28203, 123, 35, 1), self.rows())
        self.assertTrue(any(row[:3] == (3, 10, 26001) for row in self.rows()))

    def test_broken_transaction(self):
        """已解封的光剑耗尽耐久后，直接请求重新穿入也不能换位或破坏已穿戴行。"""
        peer = self.setup_items(learned=True)
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_items SET sealed=0,durability=0 WHERE space=0 AND slot=9')
        presence.TownPresence.select(self, peer, 0)
        before = self.rows()
        currency, _ = loading_data(self.root, '装扮甲')
        check = DungeonMachine().inventory(currency, [(9, 27000, 1, 0, 25)],
            [(9, 28203, 1, 0, 0), (10, 30226, 1, 0, 39), (11, 34214, 1, 0, 35)], 7)
        peer.send(19, struct.pack('<BHIIBHII', 0, 9, 28203, 1, 3, 9, 27000, check))
        self.assertEqual(peer.receive(), (1, 19, bytes([0, 21, 0, 3])))
        self.assertEqual(self.rows(), before)

    def test_unlearned_no_seal_or_swap(self):
        """右键、双向拖动均先检查技能，不能打开解封弹窗或改变旧件。"""
        self.setup_items().close()
        before = self.rows()
        events = ENTER + [dict(type='key', key='I'), pointer(348, 220), checkpoint('light'),
                          pointer(378, 220), checkpoint('glove'), pointer(408, 220), checkpoint('broom')]
        events += right_click(348, 220) + [checkpoint('right')]
        events += drag((348, 220), (523, 132)) + [checkpoint('forward')]
        events += drag((523, 132), (348, 220)) + [checkpoint('reverse')]
        points = self.ui(events, 'blocked')[0]['checkpoints']
        for name, key in [('light', 'name_17600'), ('glove', 'name_15330'), ('broom', 'equip_broom_name')]:
            self.check_requirement(points[name], key, 0xff3232ff)
        for name in ('right', 'forward', 'reverse'):
            self.assertNotIn('seal:accept', points[name]['control_names'])
        self.assertEqual(self.rows(), before)

    def test_unpurified_message(self):
        """通过技能检查后弹原 43 号消息，确认关闭后再拖动仍受限制，原封装保持。"""
        self.setup_items(learned=True).close()
        self.option(128)
        before = self.rows()
        events = ENTER + [dict(type='key', key='I'), pointer(348, 220), checkpoint('hover')]
        events += right_click(348, 220) + [checkpoint('notice'), dict(type='click', control='dialog-ok'),
                                         checkpoint('closed')]
        events += drag((348, 220), (523, 132)) + [checkpoint('again')]
        points = self.ui(events, 'unpurified')[0]['checkpoints']
        labels = strings('native/ui-numbered-zh.str')
        entries = points['hover']['ui']['item_info']['entries']
        # 原字体换行会消费分界处的一个空格，行内和词条开头的空格仍须保留。
        remaining = labels[str(0x5339)]
        lines = [e['text'] for e in entries if e['color'] == 0xff0000ff]
        self.assertGreater(len(lines), 1)
        for i, line in enumerate(lines):
            if i and not remaining.startswith(line):
                remaining = remaining.removeprefix(' ')
            self.assertTrue(remaining.startswith(line), line)
            remaining = remaining[len(line):]
        self.assertEqual(remaining, '')
        label = labels[str(0x4ac1)]
        for name in ['notice', 'again']:
            self.assertIn('dialog-ok', points[name]['control_names'])
            self.assertNotIn('seal:accept', points[name]['control_names'])
            self.assertIn(label, json.dumps(points[name]['flow']['modal'], ensure_ascii=False))
        self.assertNotIn('dialog-ok', points['closed']['control_names'])
        self.assertEqual(self.rows(), before)

    def test_amplification_info(self):
        """同件装备的不同实例按原 45FDF0 取值，零级也显示，其他选项不显示。"""
        options = [0, 1, 2, 3, 4, 5]
        cases = [dict(id=27040, slot=9, attribute=level, enhance_type=opt, enhance_value=100+opt)
                 for opt, level in zip(options, [0, 0, 5, 9, 12, 0], strict=True)]
        self.seed([(0, 9+i, c['id'], 123, 17, b'', 0) for i, c in enumerate(cases)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany('UPDATE character_items SET attribute=?,enhance_type=?,enhance_value=? '
                           'WHERE space=0 AND slot=?',
                           [(c['attribute'], c['enhance_type'], c['enhance_value'], 9+i)
                            for i, c in enumerate(cases)])
        events = ENTER + [dict(type='key', key='I')]
        for i in options:
            events += [pointer(348+30*i, 220), checkpoint(str(i))]
        points = self.ui(events, 'amplified')[0]['checkpoints']
        labels = strings('native/ui-numbered-zh.str')
        fmt = json.loads((ROOT/'docs/pvf-script/evidence/equipment-wear-exe.json').read_bytes())['EB4CFC']
        native = OriginalEquipment(Archive.open(ROOT/'dnf-client/Script.pvf'))
        for i, case in enumerate(cases):
            entries = points[str(i)]['ui']['item_info']['entries']
            expected = []
            if 1 <= i <= 4:
                expected.append(fmt % (labels[str(0x5339+i)], native.evaluate(case)[2]))
            self.assertEqual([e['text'] for e in entries if e['color'] == 0xfff000ff], expected, case)

    def test_learned_seal_swap_and_remove(self):
        """被动技能无需放在快捷栏，确认后原槽收旧件，卸下不会重新封装。"""
        self.setup_items(learned=True).close()
        events = ENTER + [dict(type='key', key='I'), pointer(348, 220), checkpoint('light')]
        events += drag((523, 132), (348, 220)) + [checkpoint('question'),
                   dict(type='click', control='seal:accept'), dict(type='wait_server'), checkpoint('worn')]
        events += right_click(523, 132) + [checkpoint('removed')]
        points = self.ui(events, 'allowed')[0]['checkpoints']
        self.check_requirement(points['light'], 'name_17600', 0xffffffff)
        self.assertIn('seal:accept', points['question']['control_names'])
        bag = points['worn']['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual((bag['9']['id'], bag['9']['additional']), (27000, 789))
        self.assertIn((0, 12, 28203, 123, 35, 0), self.rows())

    def test_old_worn_can_be_removed(self):
        """已穿戴的旧记录缺少所需技能仍可进城和卸下，回到背包后重新穿入受限。"""
        self.seed([(3, 9, 28203, 123, 35, b'', 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=20')
        events = ENTER + [dict(type='key', key='I'), pointer(523, 132), checkpoint('old')]
        events += right_click(523, 132) + [checkpoint('off')]
        events += right_click(348, 220) + [checkpoint('still_off')]
        points = self.ui(events, 'old_worn')[0]['checkpoints']
        self.check_requirement(points['old'], 'name_17600', 0xff3232ff)
        for name in ('off', 'still_off'):
            bag = points[name]['game_ui']['data']['inventory']['spaces']['0']
            self.assertEqual(bag['9']['id'], 28203)
        self.assertEqual(self.rows(), [(0, 9, 28203, 123, 35, 0)])

    def test_transaction_rechecks_owner_and_level(self):
        """绕过本机按钮直接发合法格式的命令，其他角色已学或本角色零级都不能交换。"""
        peer = self.setup_items()
        peer.create('装扮乙')
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_skills SELECT character_id,33,1 FROM characters WHERE slot_index=1')
        presence.TownPresence.select(self, peer, 0)
        before = self.rows()
        currency, _ = loading_data(self.root, '装扮甲')
        check = DungeonMachine().inventory(currency, [(9, 27000, 1, 0, 25)],
            [(9, 28203, 1, 0, 35), (10, 30226, 1, 0, 39), (11, 34214, 1, 0, 35)], 7)
        body = struct.pack('<BHIIBHII', 0, 9, 28203, 1, 3, 9, 27000, check)
        for level, option in [(None, 0), (0, 0), (1, 128), (1, 0)]:
            self.option(option)
            if level is not None:
                with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                    db.execute('REPLACE INTO character_skills SELECT character_id,33,? '
                               'FROM characters WHERE slot_index=0', (level,))
            peer.send(19, body)
            if not level or option == 128:
                self.assertEqual(peer.receive(), (1, 19, bytes([0, 21, 0, 3])))
                self.assertEqual(self.rows(), before)
            else:
                self.assertEqual(peer.receive(), (1, 19, struct.pack('<BBHIBH', 1, 0, 9, 1, 3, 9)))
                self.assertEqual(peer.receive()[:2], (0, 14))
                for kind in (0, 1):
                    frame = peer.receive()
                    self.assertEqual((frame[:2], frame[2][0]), ((0, 2), kind))
                self.assertIn((3, 9, 28203, 123, 35, 0), self.rows())
