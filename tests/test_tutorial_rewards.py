"""教学命令 153、已读持久化、奖励事务和 179 号窗口的隔离频道回放。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_consumable_recovery as recovery
import test_options as opts
import test_town_presence as town
from test_options import click, point, save, tap
from reference_game_windows_exe import OriginalGameWindows
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EDI


class OriginalTutorialReward(unittest.TestCase):
    """固定版本 EXE 中命令 153 的消费与奖励窗口尺寸。"""

    def test_packet(self):
        """执行 41F6D0 分支，替换字节流读取、日志和窗口边界，检查空、单项和多项回包。"""
        exe = OriginalGameWindows()
        exe.write(0x108C6F0, exe.manager)
        exe.write(exe.manager+0x64, exe.manager+0x1000)
        exe.write(0x107F5AC, exe.stop+32)
        widths = {0xBC8210:1, 0xBC8250:2, 0xBC82A0:4}
        for entry in [*widths, exe.stop+32, 0xA77AF0]:
            exe.cpu.mem_write(entry, b'\xc3')
        exe.cpu.mem_write(0x422AB0, b'\xc2\x0c\x00')

        def capture(cpu, address, size, data):
            """按原调用约定读取小端字段，记录 422AB0 入队参数和 A77AF0 调用。"""
            args = cpu.reg_read(UC_X86_REG_ESP)+4
            if address in widths:
                n = widths[address]
                cpu.mem_write(exe.read(args), bytes(payload[:n]))
                del payload[:n]
            elif address == 0x422AB0:
                rows.append(tuple(exe.read(args+i) for i in (0,4,8)))
            elif address == 0xA77AF0:
                opened.append(len(rows))

        exe.cpu.hook_add(UC_HOOK_CODE, capture)
        for items in [[], [(41,1016,1)], [(41,1106,1), (42,1112,1)]]:
            payload = bytearray([len(items)])
            for item in items:
                payload.extend(struct.pack('<HII',*item))
            rows, opened = [], []
            exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack-0x1000)
            exe.write(exe.stack+12,1)
            exe.cpu.emu_start(0x41F6D0,0x41FFD5,count=1200)
            self.assertFalse(payload)
            self.assertEqual(rows,items)
            self.assertEqual(opened,[len(items)] if items else [])

    def test_cells(self):
        """在原窗口虚表 +20 调用之前截取两项尺寸参数。"""
        exe = OriginalGameWindows()
        for count in (1,2):
            exe.cpu.reg_write(UC_X86_REG_EDI, exe.manager)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            exe.cpu.reg_write(UC_X86_REG_EAX, count)
            exe.cpu.emu_start(0xA3AFA9, 0xA3AFB4, count=10)
            self.assertEqual((exe.read(exe.stack-8),exe.read(exe.stack-4)), (20,7+3*count))


class TutorialRewards(unittest.TestCase):
    """每条用例使用临时账号、角色库及随机本机端口。"""
    setUp, start, stop, peer, ui = opts.Options.setUp, opts.Options.start, opts.Options.stop, opts.Options.peer, opts.Options.ui

    def selected(self):
        """消费完整选角快照和首次进入私人房间通知。"""
        peer = self.peer()
        peer.roster()
        town.TownPresence.select(self, peer, 0)
        return peer

    def test_items_and_gold(self):
        """多项、金币、已持有的堆叠、跳过和重复请求均使用实际协议。"""
        peer = self.selected()

        def read(module):
            """检查每项十字节格式，不接受混入的额外通知。"""
            peer.send(153, struct.pack('<IB', module, 1))
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, body[0]), (1, 153, 1))
            rows = list(struct.iter_unpack('<HII', body[2:]))
            self.assertEqual(len(rows), body[1])
            return rows

        self.assertEqual(read(57), [(41, 1106, 1), (42, 1112, 1)])
        self.assertEqual(read(57), [])
        self.assertEqual(read(42), [(43, 1001, 1)])
        self.assertEqual(read(62), [(43, 1001, 2), (44, 1065, 1)])
        self.assertEqual(read(34), [(0, 0, 80)])
        self.assertEqual(read(34), [])
        peer.send(153, struct.pack('<IB', 51, 0))
        self.assertEqual(read(51), [])
        self.assertEqual(read(46), [])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(), (80,))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_items WHERE item_id=1016').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_tutorial_modules').fetchone(), (6,))

    def test_full(self):
        """只剩一格时第二件放不下，第一件和已读位一起回滚。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,1016,1 FROM characters', [(i,) for i in range(41,72)])
        peer = self.selected()
        peer.send(153, struct.pack('<IB', 57, 1))
        with self.assertRaises((EOFError, ConnectionError)):
            peer.receive()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_items WHERE item_id IN (1106,1112)').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_tutorial_modules').fetchone(), (0,))

    def test_delilah(self):
        """进入洛兰，用原物品召唤德利拉，经坐标点击和正常阅读领取 51 的奖励，重登核对。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=50')
            db.execute('INSERT INTO character_quests SELECT character_id,105,1 FROM characters')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                       'SELECT character_id,0,3,2600154,1 FROM characters')
        wait = dict(type='wait_server')

        def tick(ms):
            """通过离屏逻辑时钟推进加载、淡入及对话打字。"""
            return dict(type='tick', milliseconds=ms)

        events = recovery.dungeon.gate_events()+[click('worldmap-dungeon-0'), wait, tick(1000), wait,
                 tick(2400), tick(16), wait, tick(16), recovery.key('Digit1',True),
                 recovery.key('Digit1',False), wait, tick(32), tick(1700), wait, tick(280), save('field')]
        events += point(472,368)+[save('talk')]
        for _ in range(3):
            events += [tick(5500), tap('Enter'), wait]
        events += [save('reward'), click('tutorial-result:accept'), save('closed')]
        cp = self.ui(events)[0]['checkpoints']
        self.assertTrue(any(n.endswith(':tutorial:light') for n in cp['field']['control_names']))
        self.assertEqual(cp['talk']['game_ui']['npc_dialog']['tutorial'], 51)
        self.assertIn('shop:buy', cp['talk']['control_names'])
        self.assertFalse(any(n.endswith(':tutorial:light') for n in cp['reward']['control_names']))
        self.assertIn('tutorial-result:icon:0', cp['reward']['control_names'])
        sounds = [row.get('Play', {}).get('tag') for row in cp['reward']['audio']['commands']]
        self.assertEqual(sounds.count('POTION_TOUCH'), 1)
        self.assertEqual(cp['reward']['game_ui']['tutorial_rewards'], [[1016,1]])
        self.assertNotIn('tutorial-result:accept', cp['closed']['control_names'])
        self.assertIn('shop:buy', cp['closed']['control_names'])
        for key in ('reward','closed'):
            item = cp[key]['game_ui']['data']['inventory']['spaces']['0']['41']
            self.assertEqual((item['id'],item['additional']), (1016,1))
        self.stop()
        self.start()
        after = self.ui(opts.ENTER+[save('restored')], 'relogin')[0]['checkpoints']['restored']['game_ui']
        self.assertIn(51, after['completed_modules'])
        self.assertEqual(after['tutorial_rewards'], [])
        self.assertEqual(after['data']['inventory']['spaces']['0']['41']['id'],1016)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=1016').fetchall(), [(1,)])
            self.assertEqual(db.execute('SELECT module FROM character_tutorial_modules').fetchall(), [(51,)])
