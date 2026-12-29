"""移动端物品栏与 157/158 号窗口回放。使用临时账号、数据库和正式客户端事件分派。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_characters as chars
from test_dungeon_session import gate_events
from test_mobile_touch import ENTER, LORIEN, WAIT, play, save, tick, touch
from test_town_presence import enter_street


# 854 × 480 视口的中间 640 列为游戏坐标原点。左侧第一列位于原点左边。
OPEN = ENTER + [dict(type='key', key='I')]
FIRST, SECOND, THIRD = (-35, 184), (17, 184), (70, 184)
AVATAR, JEWEL = (229, 135), (284, 135)
INLAY, ACCEPT = (455, 373), (613, 373)
HOLE_ONE, HOLE_TWO = (497, 168), (497, 234)
BACK, REPLACE = (197, 320), (429, 320)


def tap(point):
    """真实触点的按下与抬起，不直接激活控件。"""
    return [touch(11, 'start', point), touch(11, 'end', point)]


def drag(start, end, delay=0, cancel=False):
    """按场景时钟等待，检查滚动与移物的先后判定。"""
    return [touch(11, 'start', start), tick(delay), touch(11, 'move', end),
            touch(11, 'cancel' if cancel else 'end', end)]


def bag(state):
    """只读取正式物品快照，暂放预览不能提前扣除堆叠。"""
    return state['game_ui']['data']['inventory']['spaces']


def sockets(a, b):
    """红色双孔实例，颜色和旧徽章编号按真实孔序写入。"""
    return struct.pack('<HIHI', 1, a, 1, b).ljust(30, bytes(1))


class TouchInventory(unittest.TestCase):
    """每种手势分别核对业务窗口、服务端响应和重建后的物品坐标。"""
    setUp = chars.CharacterTests.setUp
    start = chars.CharacterTests.start
    stop = chars.CharacterTests.stop
    tearDown = chars.CharacterTests.tearDown
    peer = chars.CharacterTests.peer

    def seed(self, rows):
        """仅给本次回环测试角色加入真实物品，不访问本机游戏账号。"""
        peer = self.peer()
        peer.roster()
        peer.create('触控物品')
        peer.close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets) '
                           'SELECT character_id,?,?,?,?,?,? FROM characters', rows)

    def test_equipment(self):
        """横划跨格保持浏览，超时不穿戴，同件双击穿脱，长按换位与取消。"""
        self.seed([(0, 9, 27000, 111, 35, b''), (0, 10, 27000, 222, 35, b'')])
        events = OPEN + [save('touch-bag', self.root)]
        events += drag(FIRST, SECOND) + [save('browse')] + tap(SECOND) + [tick(326)] + tap(SECOND)
        events += [save('late')] + tap(SECOND) + [WAIT, save('equip', self.root)]
        events += tap((-42, 89)) * 2 + [WAIT, save('off')]
        events += drag(FIRST, THIRD, 379) + [save('early')]
        events += drag(FIRST, THIRD, 380, True) + [save('cancelled')]
        events += drag(FIRST, (-92, 448), 420) + [save('outside')]
        events += [touch(11, 'start', FIRST), tick(415), dict(type='window_focus', value=False),
                   dict(type='window_focus', value=True), touch(11, 'end', THIRD), save('focus')]
        events += drag(FIRST, THIRD, 380) + [WAIT, save('moved', self.root)]
        frames = play(self.root, events, self.address)
        self.assertIn('inventory:touch-use', frames['touch-bag']['control_names'])
        self.assertEqual(frames['browse']['ui']['item_hover']['slot'], 10)
        self.assertEqual(bag(frames['late']), bag(frames['touch-bag']))
        self.assertNotIn('10', bag(frames['equip'])['0'])
        self.assertEqual(bag(frames['off'])['0']['10']['additional'], 222)
        for name in ('early', 'cancelled', 'outside', 'focus'):
            self.assertEqual(bag(frames[name]), bag(frames['off']), name)
            self.assertNotIn('discard:accept', frames[name]['control_names'])
        self.assertEqual(bag(frames['moved'])['0']['11']['additional'], 111)
        self.assertNotIn('9', bag(frames['moved'])['0'])

    def test_sockets(self):
        """整片区域滚动、两孔选择、撤回、长按拖入、覆盖确认取消与最终提交。"""
        self.seed([(1, 0, 39000, 1, 1, sockets(0, 2055)), (0, 169, 2050, 2, 0, b''),
                   (0, 170, 2056, 2, 0, b''), (0, 171, 2051, 1, 0, b'')])
        events = OPEN + tap(AVATAR) + [save('avatar', self.root)]
        events += drag(FIRST, (-35, 125)) + [save('scroll')]
        events += drag((20, 189), (20, 300)) + [save('restored')]
        events += tap(FIRST) + tap(INLAY) + [save('inlay', self.root)]
        events += tap(HOLE_TWO) + tap(FIRST) + [save('reserved', self.root)]
        events += tap((663, 233)) + [save('undo')]
        events += tap(HOLE_TWO) + tap(FIRST) + drag(SECOND, HOLE_ONE, 410)
        events += [save('both', self.root)] + tap(ACCEPT) + [save('replace', self.root)]
        events += tap(FIRST) + tap(BACK) + [save('back')]
        events += tap(ACCEPT) + tap(REPLACE) + [WAIT, save('applied', self.root)]
        events += tap(FIRST) * 2 + [WAIT, save('avatar-worn')]
        events += tap((-40, 77)) * 2 + [WAIT, save('avatar-off')]
        frames = play(self.root, events, self.address)
        self.assertIn('inventory:touch-inlay', frames['avatar']['control_names'])
        self.assertNotIn('inventory:avatar-item:0', frames['scroll']['control_names'])
        self.assertIn('inventory:avatar-item:0', frames['restored']['control_names'])
        self.assertIn('jewel:select:1', frames['inlay']['control_names'])
        self.assertIn('jewel:undo:1', frames['reserved']['control_names'])
        self.assertNotIn('jewel:undo:1', frames['undo']['control_names'])
        for key in ('both', 'back'):
            self.assertIn('jewel:undo:0', frames[key]['control_names'])
            self.assertIn('jewel:undo:1', frames[key]['control_names'])
        self.assertIn('jewel:confirm:old:1', frames['replace']['control_names'])
        self.assertIn('jewel:confirm:new:1', frames['replace']['control_names'])
        for key in ('scroll', 'reserved', 'undo', 'both', 'replace', 'back'):
            self.assertEqual(bag(frames[key]), bag(frames['avatar']), key)
        snapshot = bag(frames['applied'])
        self.assertEqual(bytes(snapshot['1']['0']['avatar_sockets']), sockets(2056, 2050))
        self.assertEqual([snapshot['0'][slot]['additional'] for slot in ('169','170')], [1, 1])
        self.assertNotIn('0', bag(frames['avatar-worn']).get('1', {}))
        self.assertEqual(bytes(bag(frames['avatar-off'])['1']['0']['avatar_sockets']), sockets(2056, 2050))

    def test_consumables(self):
        """药剂在城镇禁用。副本中短按快捷物品、双击消耗品，长按和移出不扣除。"""
        self.seed([(0, 3, 1000, 2, 0, b''), (0, 4, 1001, 2, 0, b''), (0, 41, 1002, 2, 0, b'')])
        quick, same_group = (215, 435), (257, 435)
        potions = (16, 125)
        events = gate_events()
        events[3:3] = tap(quick) + [WAIT, dict(type='key', key='I')] + tap(potions) + tap(FIRST)*2 + [
            WAIT, save('in-town'), dict(type='key', key='I')]
        events += LORIEN + [save('in-room'), touch(2, 'start', quick), tick(400), save('held-item', self.root),
                            touch(2, 'end', quick)]
        events += drag(quick, same_group) + [WAIT, save('cancel-item')]
        events += tap(quick) + [WAIT] + tap(same_group) + [WAIT, save('quick-used', self.root)]
        events += [dict(type='key', key='I')] + tap(potions) + tap(FIRST) + [save('preview-item', self.root)]
        events += tap(FIRST) + [WAIT, save('used-item', self.root)]
        frames = play(self.root, events, self.address)
        for key in ('in-town', 'in-room', 'held-item', 'cancel-item'):
            self.assertEqual([bag(frames[key])['0'][s]['additional'] for s in ('3', '4', '41')], [2, 2, 2], key)
        for key in ('quick-used', 'preview-item'):
            self.assertEqual([bag(frames[key])['0'][s]['additional'] for s in ('3','4','41')], [1, 2, 2], key)
        self.assertEqual(frames['held-item']['ui']['item_info']['id'], 1000)
        self.assertEqual(bag(frames['used-item'])['0']['41']['additional'], 1)

    def test_window_lists(self):
        """手势只滚动起点所在的任务或学习列表，学习行第一次轻点只显示详情。"""
        self.seed([])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
            db.execute('UPDATE character_progress SET skill_points=30,sp_awarded_level=2')
            db.executemany('INSERT INTO character_quests SELECT character_id,?,1 FROM characters',
                           [(quest,) for quest in range(101, 108)])

        def click(control):
            """测试准备只打开窗口，具体业务区域使用真实触点。"""
            return dict(type='click', control=control)

        def value(frame, control):
            """从原窗口控件取滚动行号。"""
            return frame['ui']['states'][frame['control_names'].index(control)]['value']

        events = ENTER + [click('hud:menu'), click('myinfo:quests')]
        events += drag((160, 227), (160, 358)) + [save('quest-top')]
        events += drag((161, 361), (161, 253)) + [save('quest-list', self.root), click('game-window:quests:close')]
        events += tap((373, 202)) + [click('npc:learn'), click('skills:page:4'), save('learn-top')]
        events += drag((190, 272), (190, 124)) + [save('learn-scroll', self.root)]
        events += tap((198, 340)) + [save('learn-preview', self.root)]
        events += drag((370, 370), (370, 249)) + [save('learn-detail', self.root)]
        events += tap((198, 340)) + [save('learn-confirm')]
        frames = play(self.root, events, self.address)
        self.assertEqual(value(frames['quest-top'], 'game-window:quests:scroll'), 0)
        self.assertEqual(value(frames['quest-list'], 'game-window:quests:scroll'), 2)
        self.assertNotIn('game-window:quest-info:close', frames['quest-list']['control_names'])
        self.assertEqual(value(frames['learn-top'], 'learn:scroll'), 0)
        for key in ('learn-scroll','learn-preview','learn-detail'):
            self.assertEqual(value(frames[key], 'learn:scroll'), 5)
            self.assertNotIn('learn:accept', frames[key]['control_names'])
        for key in ('learn-preview', 'learn-detail'):
            self.assertEqual(frames[key]['ui']['skill_info']['skill'], 190)
        self.assertIn('learn:accept', frames['learn-confirm']['control_names'])

    def test_skill_help(self):
        """三段斩说明跨越多行，拖动仅滚动说明本身，反向拖回开头。"""
        self.seed([])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
            db.executemany('INSERT INTO character_tutorial_modules SELECT character_id,? FROM characters',
                           [(45,), (46,)])
            db.execute('UPDATE character_progress SET skill_points=30,sp_awarded_level=2')
        events = ENTER + enter_street() + tap((30, 235))
        events += [dict(type='click', control='npc:learn'), dict(type='click', control='learn:page:1')]
        events += tap((198, 212)) + [save('touch-skill-start', self.root)]
        events += drag((367, 265), (367, 131)) + [save('touch-skill-end', self.root)]
        events += drag((367, 131), (367, 265)) + [save('help-reset')]
        frames = play(self.root, events, self.address)
        entries = {}
        for name in ('touch-skill-start', 'touch-skill-end', 'help-reset'):
            self.assertNotIn('learn:accept', frames[name]['control_names'])
            info = frames[name]['ui']['skill_info']
            self.assertEqual(info['skill'], 8)
            entries[name] = info['entries'][0]['text']
        self.assertNotEqual(entries['touch-skill-start'], entries['touch-skill-end'])
        self.assertEqual(entries['touch-skill-start'], entries['help-reset'])

    def test_discard(self):
        """拖出、按住后取消都不丢弃，点击独立丢弃按钮只能进入二次确认。"""
        self.seed([(0, 9, 27000, 111, 35, b'')])
        events = OPEN + drag(FIRST, (160, 462), 450) + [save('cancel-move')]
        events += tap((450, 365)) * 2 + [save('discard-review', self.root)]
        events += [dict(type='click', control='discard:cancel'), WAIT, save('discard-cancelled')]
        frames = play(self.root, events, self.address)
        self.assertNotIn('discard:accept', frames['cancel-move']['control_names'])
        self.assertIn('discard:accept', frames['discard-review']['control_names'])
        self.assertNotIn('discard:accept', frames['discard-cancelled']['control_names'])
        for frame in frames.values():
            self.assertEqual(bag(frame)['0']['9']['additional'], 111)

    def test_drill(self):
        """无孔装扮不展示镶嵌。生成器不接受误双击，显式使用仍需选择与确认。"""
        self.seed([(1, 0, 40681, 0, 0, b''), (0, 41, 7421, 2, 0, b'')])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
        events = OPEN + tap(AVATAR) + [save('no-holes')]
        events += tap((17, 125)) + tap(FIRST) * 2 + [save('generator')]
        events += tap((610, 365)) + [save('pick-avatar', self.root)]
        events += tap(FIRST) + [save('drill-review', self.root)]
        events += [dict(type='click', control='drill:accept'), WAIT, save('drilled'),
                   dict(type='click', control='drill:ok'), save('new-holes', self.root)]
        frames = play(self.root, events, self.address)
        self.assertNotIn('inventory:touch-inlay', frames['no-holes']['control_names'])
        self.assertIn('inventory:touch-use', frames['generator']['control_names'])
        self.assertIn('inventory:touch-cancel', frames['pick-avatar']['control_names'])
        self.assertIn('drill:accept', frames['drill-review']['control_names'])
        self.assertEqual(bag(frames['drill-review'])['0']['41']['additional'], 2)
        self.assertEqual(bag(frames['drilled'])['0']['41']['additional'], 1)
        self.assertIn('inventory:touch-inlay', frames['new-holes']['control_names'])


if __name__ == '__main__':
    unittest.main()
