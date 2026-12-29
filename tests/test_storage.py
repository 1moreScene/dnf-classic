"""个人金库的离屏输入、真实回环频道、库存快照及 MySQL 事务。"""
from contextlib import closing
import mysql_database
import struct
import unittest
import test_equipment as equipment
from test_equipment import right_click
from test_skill_quickslot import ENTER, drag, pointer
from test_town import ROOM_CAMERA_X
import test_town_presence
from reference_dungeon_exe import DungeonMachine, loading_data
from viewport import INSET


# Gate.map 的金库位于世界横坐标 293。出生时宽屏投影停在地图最左端。
STORAGE_X = 293 - ROOM_CAMERA_X


def snapshot(name):
    """记录输入回放中的会话与可见控件。"""
    return dict(type='checkpoint', name=name)


def confirm():
    """分量框确认后等待频道的两端通知。"""
    return [dict(type='click', control='stack-number:ok'), dict(type='wait_server')]


def open_storage():
    """点击 MAP 的 NPC 22 贴图，经过实际场景命中与鼠标释放分派。"""
    return ENTER + [pointer(STORAGE_X, 281), dict(type='mouse', down=True),
                    dict(type='mouse', down=False), snapshot('open')]


class StorageSession(unittest.TestCase):
    """每例使用单独的服务进程、临时角色、配置和数据库。"""
    setUp = equipment.EquipmentSession.setUp
    tearDown = equipment.EquipmentSession.tearDown
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def test_npc_hover(self):
        """同一时刻比较金库悬停、离开和被窗口遮住时的描边。"""
        from test_ui_runtime import png
        self.seed([]).close()

        def shot(name):
            """截取离屏绘制结果，避免只检查光标状态。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))

        def outline(name):
            """只数箱体范围内的城镇轮廓色。"""
            rows = png(self.root/(name+'.png'))[2]
            x = STORAGE_X + INSET
            return sum(row[(x-49)*3:(x+51)*3].count(bytes((155,255,0))) for row in rows[248:320])

        events = ENTER + [dict(type='tick', milliseconds=500), pointer(STORAGE_X,281), shot('hover'),
                          dict(type='pointer_leave'), shot('gone')] + open_storage()[len(ENTER):]
        events += [pointer(STORAGE_X,281), shot('covered'), dict(type='key',key='I'), pointer(STORAGE_X,281)]
        points = self.ui(events, 'npc-hover')[0]['checkpoints']
        self.assertIn(points['hover']['ui']['cursor']['frame'], range(120,124))
        self.assertNotIn(points['covered']['ui']['cursor']['frame'], range(120,124))
        self.assertGreater(outline('hover'), outline('gone'))
        self.assertEqual(outline('covered'), outline('gone'))

    def test_withdraw_merge(self):
        """已有材料时拖到另一空格，分量取出和整堆取出都不应产生新图标。"""
        self.seed([(0,73,3037,16,0,b'',0), (2,0,3037,6,0,b'',0), (0,80,3017,1,0,b'',0)]).close()
        events = open_storage() + [dict(type='click', control='inventory:page:2')]
        events += drag((70,302), (378,280)) + [dict(type='text', text='2')] + confirm() + [snapshot('part')]
        events += drag((70,302), (378,280)) + confirm() + [snapshot('all')]
        points = self.ui(events, 'withdraw-merge')[0]['checkpoints']
        for label, count in [('part', 18), ('all', 22)]:
            spaces = points[label]['game_ui']['data']['inventory']['spaces']
            self.assertEqual([(k, v['additional']) for k,v in spaces['0'].items() if v['id']==3037],
                             [('73', count)])
            self.assertEqual(spaces['0']['80']['id'], 3017)
            self.assertEqual(sum(v['additional'] for v in spaces['2'].values()), 22-count)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT space,slot,additional FROM character_items WHERE item_id=3037')
                             .fetchall(), [(0,73,22)])

    def test_withdraw_stack_limits(self):
        """补满快捷栏后跳过期限不同的堆，余量补入后面的同类材料。"""
        self.seed([(0,3,3037,999999,0,b'',0), (0,73,3037,11,0,b'',4102444800),
                   (0,75,3037,14,0,b'',0), (2,0,3037,6,0,b'',0)]).close()
        events = open_storage() + [dict(type='click', control='inventory:page:2')]
        events += drag((70,302), (378,280)) + confirm() + [snapshot('taken')]
        point = self.ui(events, 'withdraw-limits')[0]['checkpoints']['taken']
        spaces = point['game_ui']['data']['inventory']['spaces']
        self.assertFalse(spaces['2'])
        self.assertEqual({k:v['additional'] for k,v in spaces['0'].items() if v['id']==3037},
                         {'3':1000000, '73':11, '75':19})

    def test_withdraw_carry_limit(self):
        """取出不能绕过携带上限。超过剩余额度时不扣库存，分量框只允许取到上限。"""
        peer = self.seed([(0, 41, 1025, 993, 0, b'', 0), (2, 0, 1025, 15, 0, b'', 0)])
        test_town_presence.TownPresence.select(self, peer, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        check = DungeonMachine().inventory(currency, [], [(41, 1025, 993, None, 0)], 7)
        peer.send(19, struct.pack('<BHIIBHII', 2, 0, 1025, 15, 0, 42, 0, check))
        self.assertEqual(peer.receive(), (1, 19, bytes([0, 21, 2, 0])))
        peer.send(7)
        self.assertEqual(peer.receive()[:2], (1, 7))
        peer.close()
        events = open_storage() + [dict(type='click', control='inventory:page:1')]
        events += drag((70, 302), (378, 280)) + confirm() + [snapshot('taken')]
        point = self.ui(events, 'withdraw-carry')[0]['checkpoints']['taken']
        spaces = point['game_ui']['data']['inventory']['spaces']
        self.assertEqual(spaces['0']['41']['additional'], 1000)
        self.assertEqual(spaces['2']['0']['additional'], 8)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT space,slot,additional FROM character_items ORDER BY space')
                             .fetchall(), [(0, 41, 1000), (2, 0, 8)])

    def test_window(self):
        """装备按件移动，保留种子与耐久。双向拖动和右键共用窗口，关闭后不残留。"""
        self.seed([(0, 9, 27000, 123, 25, b'', 0), (0, 41, 1, 7, 0, b'', 0)]).close()
        events = open_storage() + right_click(348, 220) + [snapshot('put')]
        events += drag((70, 302), (130, 302)) + [snapshot('moved')]
        events += drag((130, 302), (378, 220)) + [snapshot('back')]
        events += [dict(type='click', control='inventory:page:1')]
        events += right_click(348, 220) + confirm() + [snapshot('stack')]
        events += right_click(70, 302) + confirm() + [snapshot('take')]
        events += [dict(type='click', control='game-window:storage:close'), snapshot('closed')]
        points = self.ui(events, 'storage')[0]['checkpoints']

        def bag(name, space):
            """使用客户端收到的通知快照检查端点。"""
            return points[name]['game_ui']['data']['inventory']['spaces'][str(space)]

        self.assertIn('storage:slot:7', points['open']['control_names'])
        self.assertNotIn('storage:slot:8', points['open']['control_names'])
        self.assertNotIn('9', bag('put', 0))
        self.assertEqual(bag('put', 2)['0']['additional'], 123)
        self.assertEqual(bag('moved', 2)['2']['durability'], 25)
        self.assertEqual(bag('back', 0)['10']['additional'], 123)
        self.assertEqual(bag('stack', 2)['0']['additional'], 7)
        self.assertEqual(bag('take', 0)['41']['additional'], 7)
        self.assertFalse(bag('take', 2))
        self.assertNotIn('storage:slot:0', points['closed']['control_names'])
        self.assertNotIn('inventory:slot:0', points['closed']['control_names'])

    def test_stack_number(self):
        """部分存入、同空间拆堆、取消和局部取出，按实际剩余数量合并。"""
        self.seed([(0, 41, 1110, 30, 0, b'', 0)]).close()
        events = open_storage() + [dict(type='click', control='inventory:page:1')]
        events += right_click(348, 220) + [snapshot('ask'), dict(type='key', key='Escape'), snapshot('cancel')]
        events += right_click(348, 220) + [dict(type='text', text='16'), dict(type='key', key='Enter'),
                                         dict(type='wait_server'), snapshot('put')]
        events += drag((70, 302), (130, 302)) + [dict(type='click', control='stack-number:minus-ten')]
        events += confirm() + [snapshot('split')]
        events += right_click(130, 302) + [dict(type='click', control='stack-number:minus')]
        events += confirm() + [snapshot('take')]
        events += right_click(70, 302) + [snapshot('again')]
        points = self.ui(events, 'number')[0]['checkpoints']

        def count(label, space, slot):
            """读取真实通知后的堆叠余量。"""
            return points[label]['game_ui']['data']['inventory']['spaces'][str(space)][str(slot)]['additional']

        self.assertIn('stack-number:input', points['ask']['control_names'])
        self.assertNotIn('stack-number:input', points['cancel']['control_names'])
        self.assertEqual(count('cancel', 0, 41), 30)
        self.assertEqual(count('put', 2, 0), 16)
        self.assertEqual(count('split', 2, 2), 6)
        self.assertEqual(count('take', 0, 41), 19)
        self.assertEqual(count('take', 2, 2), 1)
        self.assertEqual(count('again', 2, 0), 10)

    def test_actions(self):
        """存取模式的单击、光标和初始容量，检查空格悬停高亮。"""
        self.seed([(0, 9, 27000, 123, 25, b'', 0)]).close()
        events = open_storage() + [dict(type='click', control='storage:deposit'), pointer(348,220),
                                   dict(type='right_mouse', down=True), dict(type='right_mouse', down=False),
                                   snapshot('cancelled'), dict(type='click', control='storage:deposit'),
                                   pointer(348,220), snapshot('deposit'), dict(type='mouse', down=True), dict(type='mouse', down=False),
                                   dict(type='wait_server'), snapshot('placed')]
        events += [dict(type='click', control='storage:withdraw'), pointer(70,302), snapshot('withdraw'),
                   dict(type='mouse', down=True), dict(type='mouse', down=False), dict(type='wait_server'),
                   pointer(206,309), snapshot('taken')]
        points = self.ui(events, 'actions')[0]['checkpoints']
        self.assertEqual(points['cancelled']['ui']['cursor']['frame'], 62)
        self.assertEqual(points['cancelled']['game_ui']['data']['inventory']['spaces']['0']['9']['id'], 27000)
        self.assertIn(points['deposit']['ui']['cursor']['frame'], range(193,197))
        self.assertIn(points['withdraw']['ui']['cursor']['frame'], range(197,201))
        self.assertEqual(points['withdraw']['ui']['item_info']['id'], 27000)
        self.assertEqual(points['placed']['game_ui']['data']['inventory']['spaces']['2']['0']['additional'], 123)
        self.assertEqual(points['taken']['game_ui']['data']['inventory']['spaces']['0']['9']['additional'], 123)
        self.assertFalse(points['taken']['game_ui']['data']['inventory']['spaces']['2'])

    def test_weight_equipment(self):
        """以 gauntlet.img 第零帧的 2900 克装备复核第五格、栏位、红条和原词条。"""
        self.seed([(0, 9, 29300, 123, 12, b'', 0)]).close()
        events = open_storage() + drag((348,220), (190,302)) + [pointer(94,358),snapshot('hover')]
        point = self.ui(events, 'gauntlet')[0]['checkpoints']['hover']
        self.assertIn('storage:item:4', point['control_names'])
        states = dict(zip(point['control_names'], point['ui']['states']))
        self.assertIn('1/8', states['storage:count']['text'])
        hint = point['ui']['help']['text']
        self.assertIn('仓库负重上限', hint)
        self.assertIn('2.900 kg /8.000 kg', hint)

    def test_weight_sort(self):
        """复现 2.900 kg 的悬浮文字。整理合堆、清空旧槽后仍保留精确重量。"""
        self.seed([(2, 2, 3017, 200, 0, b'', 0), (2, 7, 3017, 90, 0, b'', 0)]).close()
        events = open_storage() + [dict(type='click', control='storage:sort'), dict(type='wait_server'),
                                   pointer(105, 357), snapshot('sorted')]
        point = self.ui(events, 'weight')[0]['checkpoints']['sorted']
        inv = point['game_ui']['data']['inventory']['spaces']['2']
        self.assertEqual(list(inv), ['0'])
        self.assertEqual(inv['0']['additional'], 290)
        hint = point['ui']['help']['text']
        for text in ('仓库负重上限', '2.900', '8.000'):
            self.assertIn(text, hint)

    def test_package(self):
        """重复使用同一种扩容奖励，检查背包、装扮、复活币和扩容的通知。"""
        self.seed([(0, 41, 7331, 2, 0, b'', 0)]).close()
        events = ENTER + [dict(type='key', key='I'), dict(type='click', control='inventory:page:1'), snapshot('before')]
        for label in ('once', 'twice'):
            events += right_click(348, 220) + [snapshot(label), dict(type='click', control='trade-result:accept')]
        events += open_storage()[len(ENTER):]
        points = self.ui(events, 'package')[0]['checkpoints']
        before = points['before']['game_ui']['data']['inventory']['spaces']['0']['1']['additional']
        for n, label in enumerate(('once', 'twice'), 1):
            inv = points[label]['game_ui']['data']['inventory']
            self.assertEqual(inv['cargo_capacity'], 40)
            self.assertEqual(inv['spaces']['0']['1']['additional'], before+20*n)
            self.assertCountEqual([v['id'] for v in inv['spaces']['1'].values()], [39573,40792,41190,41964]*n)
        self.assertIn('storage:slot:39', points['open']['control_names'])
        self.assertNotIn('storage:slot:40', points['open']['control_names'])
        self.assertNotIn('41', points['open']['game_ui']['data']['inventory']['spaces']['0'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT cargo_capacity,revival_coins FROM character_progress').fetchone(),
                             (40,before+40))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_items WHERE space=1').fetchone(), (8,))

    def test_package_full(self):
        """只够放三件时，第四件失败必须回滚已放入的前三件及礼包消耗。"""
        rows = [(1, n, 39573, 0, 0, b'', 0) for n in range(102)]
        peer = self.seed(rows + [(0, 41, 7331, 1, 0, b'', 0)])
        test_town_presence.TownPresence.select(self, peer, 0)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            def state():
                """比较事务前后的物品行和角色进度。"""
                return (db.execute('SELECT * FROM character_items ORDER BY space,slot').fetchall(),
                        db.execute('SELECT cargo_capacity,revival_coins FROM character_progress').fetchall())
            before = state()
            peer.send(170, struct.pack('<H', 41))
            self.assertEqual(peer.receive(), (1, 170, bytes([0, 4])))
            self.assertEqual(state(), before)

    def test_limit(self):
        """八千克整可放入，多二十克拒绝，回选后仍是正确数量。"""
        peer = self.seed([(0, 41, 1110, 3, 0, b'', 0), (2, 0, 3017, 796, 0, b'', 0)])
        test_town_presence.TownPresence.select(self, peer, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        machine = DungeonMachine()
        for amount, remaining, dest in [(3,3,0),(2,3,0),(1,1,1110)]:
            check = machine.inventory(currency, [], [(41, 1110, remaining, None, 0)], 7)
            peer.send(19, struct.pack('<BHIIBHII', 0, 41, 1110, amount, 2, 1, dest, check))
            if amount != 2:
                self.assertEqual(peer.receive(), (1, 19, bytes([0, 21, 0, 2])))
            else:
                self.assertEqual(peer.receive(), (1, 19, struct.pack('<BBHIBH', 1, 0, 41, 2, 2, 1)))
                for _ in range(2):
                    self.assertEqual(peer.receive()[:2], (0, 14))
        peer.send(7)
        self.assertEqual(peer.receive()[:2], (1, 7))
        peer.close()
        point = self.ui(open_storage()+[pointer(105,357), snapshot('full')], 'full')[0]['checkpoints']['full']
        self.assertEqual(point['ui']['help']['text'].count('8.000'), 2)
        self.assertEqual(point['game_ui']['data']['inventory']['spaces']['0']['41']['additional'], 1)

    def test_locked_and_expired(self):
        """锁随存取、整理移动，已到期物品不能占格。最后关闭窗体检查 NPC 光标。"""
        self.seed([(0, 9, 27000, 123, 25, b'', 0), (2, 0, 1110, 9, 0, b'', 1)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_item_locks SELECT character_id,0,9,0 FROM characters')
        events = open_storage() + drag((348,220),(130,302)) + [snapshot('put')]
        events += [dict(type='click', control='storage:sort'),dict(type='wait_server'),snapshot('sort')]
        events += right_click(70,302)+[snapshot('back'),dict(type='key',key='I'),pointer(STORAGE_X-1,281),snapshot('npc')]
        points = self.ui(events, 'room')[0]['checkpoints']
        self.assertFalse(points['open']['game_ui']['data']['inventory']['spaces']['2'])
        for label, position in [('put',(2,2)),('sort',(2,0)),('back',(0,9))]:
            lock, = points[label]['game_ui']['data']['item_locks']
            self.assertEqual((lock['space'],lock['slot']), position)
        self.assertEqual(points['sort']['game_ui']['data']['inventory']['spaces']['2']['0']['additional'],123)
        self.assertEqual(points['back']['game_ui']['data']['inventory']['spaces']['0']['9']['additional'],123)
        self.assertNotIn('storage:slot:0', points['npc']['control_names'])
        self.assertIn(points['npc']['ui']['cursor']['frame'], range(120,124))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_space,slot_index,unlock_at FROM character_item_locks').fetchall(),
                             [(0,9,0)])

    def test_scroll(self):
        """末档滚动到第十五行，落点使用真实编号，Esc 关闭两窗。"""
        self.seed([(2, 119, 27000, 321, 25, b'', 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_progress SET cargo_capacity=120')
        events = open_storage() + [pointer(120, 150), dict(type='wheel', lines=-7), snapshot('last')]
        events += right_click(276, 304) + [snapshot('back'), dict(type='key', key='Escape'), snapshot('closed')]
        points = self.ui(events, 'scroll')[0]['checkpoints']
        self.assertIn('storage:item:119', points['last']['control_names'])
        self.assertNotIn('storage:slot:0', points['last']['control_names'])
        self.assertEqual(points['back']['game_ui']['data']['inventory']['spaces']['0']['9']['additional'], 321)
        self.assertNotIn('storage:scroll', points['closed']['control_names'])

    def test_transaction(self):
        """容量边界、伪造端点、超量和错误分栏不能修改任何一行。部分存入、合堆后重新选角。"""
        peer = self.seed([(0, 41, 1110, 20, 0, b'', 0), (2, 1, 1110, 15, 0, b'', 0)])
        test_town_presence.TownPresence.select(self, peer, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        machine = DungeonMachine()

        def move(a, i, key, amount, b, j, dest, main, ok, actual=None):
            """按实际主背包计算校验值并核对命令应答和两端通知。"""
            check = machine.inventory(currency, [], [(41, 1110, main, None, 0)], 7)
            peer.send(19, struct.pack('<BHIIBHII', a, i, key, amount, b, j, dest, check))
            if not ok:
                self.assertEqual(peer.receive(), (1, 19, bytes([0, 21, a, b])))
                return
            self.assertEqual(peer.receive(), (1, 19, struct.pack('<BBHIBH', 1, a, i, amount, b, j if actual is None else actual)))
            for space in dict.fromkeys([a, b]):
                kind, opcode, body = peer.receive()
                self.assertEqual((kind, opcode, body[0]), (0, 14, space))
                self.assertEqual(len(body), 3 + struct.unpack_from('<H', body, 1)[0] * 21)

        for args in [(0, 41, 1110, 1, 2, 8, 0), (0, 41, 1110, 21, 2, 0, 0),
                     (0, 41, 1110, 2, 2, 1, 0), (2, 1, 1110, 1, 0, 9, 0),
                     (0, 41, 1111, 2, 2, 0, 0), (0, 41, 1110, 0, 2, 0, 0)]:
            move(*args, 20, False)
        move(0, 41, 1110, 5, 2, 0, 0, 20, True)
        move(2, 0, 1110, 5, 2, 1, 1110, 15, True)
        move(2, 1, 1110, 8, 0, 49, 0, 15, True, actual=41)
        peer.send(7)
        self.assertEqual(peer.receive()[:2], (1, 7))
        peer.close()
        points = self.ui(open_storage(), 'reload')[0]['checkpoints']
        inv = points['open']['game_ui']['data']['inventory']
        self.assertEqual(inv['cargo_capacity'], 8)
        self.assertEqual(inv['spaces']['2']['1']['additional'], 12)
        self.assertEqual(inv['spaces']['0']['41']['additional'], 23)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT space,slot,additional FROM character_items ORDER BY space').fetchall(),
                             [(0, 41, 23), (2, 1, 12)])


if __name__ == '__main__':
    unittest.main()
