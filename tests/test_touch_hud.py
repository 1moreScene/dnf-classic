"""用真实频道与移动端触点入口回放 HUD，不依赖系统窗口或在线角色。"""
from contextlib import closing
import mysql_database
import unittest

import test_mobile_touch as touch
from test_ui_runtime import png


RIGHT = touch.RIGHT
LEFT = -touch.INSET
MENU_X = RIGHT - 524


def tap(point):
    """在同一点按下和松开第一指，走实际触摸派发。"""
    return [touch.touch(1, 'start', point), touch.touch(1, 'end', point)]


def move_skill(start, end):
    """通过会话命令 30 完成一次真实触屏拖放，等待服务器确认。"""
    return [touch.touch(1, 'start', start), touch.touch(1, 'move', end),
            touch.touch(1, 'end', end), touch.WAIT]


def bar(state):
    """读取客户端重建后绑定的快捷技能对象，排除面板中的普通技能格。"""
    return {item['slot']: item['icon']['id'] for item in state['game_ui']['hud']['skill_slots']
            if item['icon'] and (item['slot'] < 6 or item['slot'] >= 216)}


class TouchHud(unittest.TestCase):
    """复用角色测试的独立端口、证书和临时数据库。"""
    setUp = touch.MobileWorld.setUp
    start = touch.MobileWorld.start
    stop = touch.MobileWorld.stop
    tearDown = touch.MobileWorld.tearDown
    peer = touch.MobileWorld.peer
    create = touch.MobileWorld.create

    def test_empty_fatigue(self):
        """疲劳耗尽后图标仍完整，等级区和说明区各自独立，点图标不会使用道具。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60, fatigue_day=(UNIX_TIMESTAMP()+7200) DIV 86400, used_fatigue=156')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,0,3,7518,1,0 FROM characters')
        icon = (LEFT + 180, 61)
        level = (LEFT + 141, 61)
        states = touch.play(self.root, [
            *touch.ENTER, touch.save('exhausted', self.root),
            touch.touch(1, 'start', icon), touch.tick(600), touch.save('fatigue-help'),
            touch.touch(1, 'end', icon), *tap(level), touch.save('level-stays'),
        ], self.address)
        point = states['fatigue-help']
        self.assertEqual(point['ui']['help']['control'], point['control_names'].index('hud:fatigue'))
        point = states['level-stays']
        controls = dict(zip(point['control_names'], point['ui']['states']))
        self.assertEqual(controls['hud:level']['text'], 'Lv.60')
        self.assertEqual(controls['hud:fatigue-value']['text'], '0/156')
        self.assertIsNone(controls['hud:fatigue'].get('clip'))
        self.assertEqual(controls['hud:fatigue']['size'], [16, 16])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=7518').fetchone(), (1,))

    def test_status_and_notice(self):
        """经验药和虚弱同时出现，轻点图标显示来源与时长，通知仍能打开原恢复弹窗。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_progress SET stamina=19')
            db.execute('INSERT INTO character_timed_items(character_id,item_id,kind,group_id,expires_at) '
                       'SELECT character_id,7559,1,?,UNIX_TIMESTAMP()+600 FROM characters', ((1 << 32) | 99,))
        buff, stamina = (LEFT + 35, 94), (LEFT + 266, 35)
        events = [
            *touch.ENTER, touch.save('hud-buff', self.root),
            *tap(buff), touch.save('hud-buff-detail', self.root),
            touch.tick(1100), touch.save('hud-buff-later', self.root),
            *tap(buff), touch.save('hud-buff-dismissed'),
            *tap(stamina), touch.save('hud-stamina', self.root),
        ]
        states = touch.play(self.root, events, self.address)
        self.assertIn('hud:stamina', states['hud-buff']['control_names'])
        self.assertIn('hud:status:0:1', states['hud-buff']['control_names'])
        self.assertIn('hud:status-detail:1', states['hud-buff-detail']['control_names'])
        self.assertIn('hud:status-detail:1', states['hud-buff-later']['control_names'])
        self.assertNotIn('hud:status-detail', states['hud-buff-dismissed']['control_names'])
        self.assertIn('stamina:yes', states['hud-stamina']['control_names'])

    def test_hud(self):
        """核对数值条、决斗切换、五组入口、物品栏和技能快捷槽的实际显隐。"""
        self.create()
        menu = (RIGHT - 132, 40)
        bag = (RIGHT - 178, 40)
        portrait = (LEFT + 44, 39)
        events = [
            *touch.ENTER, touch.save('hud-home', self.root),
            *tap(portrait), touch.save('hud-rank', self.root), *tap(portrait),
            *tap(menu), touch.save('hud-personal', self.root),
            *tap((MENU_X + 128, 94)), touch.save('hud-community'),
            *tap((MENU_X + 208, 94)), touch.save('hud-contents'),
            *tap((MENU_X + 288, 94)), touch.save('hud-service'),
            *tap((MENU_X + 368, 94)), touch.save('hud-system', self.root),
            *tap((MENU_X + 368, 94)), touch.save('hud-dismiss'),
            *tap(menu), *tap((MENU_X + 205, 138)), touch.save('hud-skills', self.root),
            *move_skill((257, 435), (425, 395)), touch.save('hud-extended', self.root),
            *move_skill((425, 395), (215, 435)), touch.save('hud-exchanged'),
            dict(type='click', control='game-window:skills:close'), touch.save('hud-closed'),
            *tap(bag), touch.save('hud-bag', self.root),
        ]
        states = touch.play(self.root, events, self.address)
        home = states['hud-home']['control_names']
        self.assertTrue({'hud:hp', 'hud:mp', 'hud:hp:value', 'hud:mp:value', 'hud:level',
                         'hud:sp', 'hud:fatigue', 'hud:experience', 'hud:inventory', 'hud:menu',
                         'hud:touch-settings'}.issubset(home))
        self.assertIn('hud:rank', states['hud-rank']['control_names'])
        self.assertNotIn('hud:level', states['hud-rank']['control_names'])
        self.assertNotIn('hud:fatigue-track', home)
        controls = dict(zip(home, states['hud-home']['ui']['states']))
        images = dict(zip(home, states['hud-home']['ui']['parameters']))
        potion = images['hud:fatigue']['parameters']['sprite']
        self.assertEqual((potion['path'].lower(), potion['frame']), ('item/stackable/consumption.img', 355))
        icon = controls['hud:fatigue']
        level = controls['hud:level']
        value = controls['hud:fatigue-value']
        self.assertEqual(level['text'], 'Lv.1')
        self.assertEqual(level['position'][1], value['position'][1])
        self.assertLess(controls['hud:sp']['position'][0], level['position'][0])
        self.assertLess(level['position'][0] + images['hud:level']['parameters']['width'], icon['position'][0])
        self.assertLess(icon['position'][0] + icon['size'][0], value['position'][0])
        self.assertEqual(icon['size'], [16, 16])
        # 放大后仍落在蓝条底框与状态面板下缘之间。
        track = controls['hud:mp:track']
        panel = controls['hud:status-panel']
        self.assertGreaterEqual(icon['position'][1], track['position'][1] + track['size'][1])
        self.assertLess(icon['position'][1] + icon['size'][1], panel['position'][1] + panel['size'][1])
        for key, group, count in [('personal', 'myinfo', 8), ('community', 'community', 9),
                                  ('contents', 'contents', 3), ('service', 'service', 3),
                                  ('system', 'system', 6)]:
            state = states['hud-' + key]
            self.assertTrue(state['touch_pad']['blocked'])
            self.assertTrue(all('hud:navigation:' + str(i) in state['control_names'] for i in range(5)))
            commands = [name for name in state['control_names'] if name.startswith(group + ':')
                        and name.count(':') == 1 and not name.endswith((':panel', ':dismiss'))]
            self.assertEqual(len(commands), count, commands)
        self.assertFalse(states['hud-dismiss']['touch_pad']['blocked'])
        self.assertEqual(bar(states['hud-skills']), {0: 5, 1: 46, 2: 169})
        self.assertEqual(bar(states['hud-extended']), {0: 5, 2: 169, 221: 46})
        self.assertEqual(bar(states['hud-exchanged']), {0: 46, 2: 169, 221: 5})
        for i in range(6):
            slot, skill = f'hud:item-slot:{i}', f'hud:skill:{i}'
            self.assertIn(slot, home)
            self.assertNotIn(f'hud:item-key:{i}', home)
            self.assertNotIn(skill, home)
            self.assertIn(skill, states['hud-skills']['control_names'])
            self.assertNotIn(slot, states['hud-skills']['control_names'])
            self.assertIn(slot, states['hud-closed']['control_names'])
        self.assertIn('game-window:inventory:close', states['hud-bag']['control_names'])
        w, h, rows = png(self.root / 'hud-home.png')
        self.assertEqual((w, h), touch.SIZE)
        # 点头像只切换右侧等级和段位，内圈像素不变。
        rank = png(self.root / 'hud-rank.png')[2]
        self.assertEqual([r[30*3:58*3] for r in rows[27:55]], [r[30*3:58*3] for r in rank[27:55]])
        self.assertNotEqual([r[122*3:161*3] for r in rows[54:70]], [r[122*3:161*3] for r in rank[54:70]])
        # 只取条带左侧的实色部分，避开随角色和字体变化的数字及右侧空槽。
        red, _, blue = rows[23][84 * 3:85 * 3]
        self.assertGreater(red, blue * 2)
        red, _, blue = rows[41][84 * 3:85 * 3]
        self.assertGreater(blue, red * 2)


if __name__ == '__main__':
    unittest.main()
