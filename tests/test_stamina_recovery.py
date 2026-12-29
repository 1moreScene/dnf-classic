"""按固定映像、原 PVF 和回环会话核对虚弱图标及金币恢复。"""
from contextlib import closing
from pathlib import Path
import mysql_database
import struct
import unittest
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
import test_characters as characters
import test_town_presence as town
from test_item_hover import ENTER, click
from test_skill_info import checkpoint
from test_skill_quickslot import pointer

ROOT = Path(__file__).resolve().parents[1]


class RecoveryRules(unittest.TestCase):
    def test_original_notice_positions(self):
        """执行 A4F520 和 BC9630，读取原控件坐标，在刷新可见性前停止。"""
        native = OriginalGameWindows()
        start = native.manager + 0x2000
        buttons = [start + (i + 1) * 0x100 for i in range(6)]
        native.write(start, *buttons)
        native.write(native.manager + 0x135C, start, start + 4 * len(buttons))
        native.cpu.reg_write(UC_X86_REG_ECX, native.manager)
        native.cpu.reg_write(UC_X86_REG_ESP, native.stack)
        native.cpu.emu_start(0xA4F520, 0xA4F58E, count=1000)
        self.assertEqual(native.cpu.reg_read(UC_X86_REG_EIP), 0xA4F58E)
        self.assertEqual([(native.read(b + 0x14), native.read(b + 0x18)) for b in buttons],
                         [(271, 411), (291, 411), (311, 411), (331, 411), (351, 411), (271, 391)])

    def test_native_prices(self):
        """对原表逐级调用 9B2D60，覆盖表外等级、满值、临界值和整数除法。"""
        native = OriginalGameWindows()
        data = Archive.open(ROOT/'dnf-client/Script.pvf').read('etc/serverparameter.etc')
        costs = list(map(int, data.split(b'[stamina recovery cost]')[1].split(b'[/stamina recovery cost]')[0].split()))
        start = native.manager + 0x1000
        native.write(start, *costs)
        native.write(native.manager+0x50c, start, start+len(costs)*4)
        self.assertEqual(costs[17], 11543)
        for level in range(1, len(costs)+3):
            for value in (10, 19, 55, 99, 100):
                expected = costs[min(level, len(costs))-1]*(100-value)//90
                self.assertEqual(native.call(0x9B2D60, native.manager, level, value), expected)


class RecoverySession(unittest.TestCase):
    """使用独占临时数据库和真实频道。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def prepare(self, gold, stamina=19):
        """建立未满体力的十八级角色，时钟在本次选角时开始。"""
        self.path = self.root/'characters.json'
        p = self.peer()
        p.roster()
        p.create('虚弱测试')
        with closing(mysql_database.Session(self.path)) as db, db:
            db.execute('UPDATE characters SET level=18')
            db.execute('UPDATE character_progress SET gold=?,stamina=?',
                       (gold,stamina))
        return p

    def stored(self):
        """读取数据库提交后的金币、体力。"""
        with closing(mysql_database.Session(self.path)) as db:
            return db.execute('SELECT gold,stamina FROM character_progress').fetchone()

    def test_notice_layout(self):
        """三项并存时点击虚弱，恢复后其余按钮保持相对顺序并补位。"""
        self.prepare(20000).close()
        with closing(mysql_database.Session(self.path)) as db, db:
            db.execute("INSERT INTO character_completed_quests SELECT character_id,101 FROM characters")
            db.execute("INSERT INTO character_quests SELECT character_id,102,0 FROM characters")
            db.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,"
                       "attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) "
                       "SELECT character_id,'甲','信件',0,0,0,0,0,0,0,0,0,X'' FROM characters")
        events = ENTER + [checkpoint('before'), click('hud:stamina'), click('stamina:yes'),
                          dict(type='tick', milliseconds=3001), dict(type='wait_server'),
                          dict(type='wait_status', stamina=100), checkpoint('after')]
        pts = self.ui(events, 'notice-layout')[0]['checkpoints']
        notices = ('hud:stamina', 'hud:mail', 'hud:quest-complete')
        order = []
        for name in ('before', 'after'):
            point = pts[name]
            icons = [(key, state['position']) for key, state in
                     zip(point['control_names'], point['ui']['states']) if key in notices]
            if name == 'before':
                order = [key for key, _ in icons]
                self.assertCountEqual(order, notices)
            else:
                self.assertEqual([key for key, _ in icons], [key for key in order if key != 'hud:stamina'])
            self.assertEqual([pos for _, pos in icons], [[271, 411], [291, 411], [311, 411]][:len(icons)])

    def test_purchase(self):
        """实际鼠标命中、取消、重新确认、三秒边界和本人属性、余额变化。"""
        self.prepare(20000).close()
        events = ENTER + [pointer(277,416), checkpoint('tip'),dict(type='mouse',down=True),
                  dict(type='mouse',down=False), checkpoint('open'),click('stamina:no'), checkpoint('no'),
                  click('hud:stamina'), click('stamina:yes'), dict(type='tick',milliseconds=3000),
                  checkpoint('waiting'), dict(type='tick',milliseconds=1), dict(type='wait_server'),
                  dict(type='wait_status',stamina=100), checkpoint('done')]
        result, _ = self.ui(events, 'recovery')
        pts = result['checkpoints']
        self.assertIn('19%', pts['tip']['ui']['help']['text'])
        self.assertNotIn('stamina:yes',pts['no']['control_names'])
        controls = dict(zip(pts['open']['control_names'], pts['open']['ui']['states']))
        self.assertEqual(controls['stamina:cost']['text'],'10388金币')
        self.assertIn('stamina:yes', pts['waiting']['control_names'])
        self.assertNotIn('hud:stamina', pts['done']['control_names'])
        for name, gold in (('no',20000),('waiting',20000),('done',9612)):
            self.assertEqual(pts[name]['game_ui']['data']['inventory']['spaces']['0']['0']['additional'],gold)
        self.assertEqual(self.stored(),(9612,100))

    def test_insufficient(self):
        """差一金币在窗口预检提示，不得提前恢复或扣款。"""
        self.prepare(10387).close()
        result,_ = self.ui(ENTER+[click('hud:stamina'), click('stamina:yes'), checkpoint('error'),
                          click('dialog-ok'),checkpoint('back')], 'short')
        pts = result['checkpoints']
        self.assertIn('金币不足',pts['error']['flow']['modal']['message'])
        self.assertIn('hud:stamina',pts['back']['control_names'])
        self.assertNotIn('stamina:yes',pts['back']['control_names'])
        self.assertEqual(self.stored(),(10387,19))

    def test_channel(self):
        """频道拒绝未入场、非空正文、金额不足和重复购买。自然恢复后只收剩余部分。"""
        p = self.prepare(10387)
        p.send(9, b'')
        self.assertEqual(p.receive(),(1,9,bytes([0,19])))
        town.TownPresence.select(self,p,0)
        p.send(9, bytes(1))
        self.assertEqual(p.receive(),(1,9,bytes([0,19])))
        p.send(9, b'')
        self.assertEqual(p.receive(),(1,9,bytes([0,22])))
        self.assertEqual(self.stored(),(10387,19))
        with closing(mysql_database.Session(self.path)) as db, db:
            db.execute('UPDATE character_progress SET stamina_updated_at=UNIX_TIMESTAMP()-60')
        p.send(9,b'')
        balance = 10387-11543*72//90
        self.assertEqual(p.receive(),(1,9,struct.pack('<BI',1,balance)))
        self.assertEqual(p.receive(),(0,4,bytes([100])))
        self.assertEqual(p.receive()[:2],(0,2))
        p.send(9,b'')
        self.assertEqual(p.receive(),(1,9,bytes([0,18])))
        self.assertEqual(self.stored(),(balance,100))

