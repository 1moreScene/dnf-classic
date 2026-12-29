"""四个离屏触屏客户端在独立临时频道验证队伍血条、长名和成员菜单。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
import mysql_database
import subprocess
import unittest

import test_mobile_touch as mobile
import test_party as party
from test_touch_hud import RIGHT, tap
from test_town import TownReference
from viewport import HEIGHT, INSET, SIZE, WIDTH


def wait(**conditions):
    """等待频道同步到给定状态。"""
    return dict(type='wait_status', **conditions)


def click(control):
    """通过原控件完成测试所需的入队、选图和返回城镇。"""
    return dict(type='click', control=control)


def room_widths(point):
    """按每个客户端自己的局内数值独立计算该角色在队伍条的宽度。"""
    data = point['dungeon']
    max_mp = point['game_ui']['status']['attributes']['values']['[mp max]']['base']
    return 59*data['hp']//data['max_hp'], 59*data['mp']//max_mp


class TouchParty(unittest.TestCase):
    """沿用组队测试的临时角色、频道及数据库。"""
    setUp = party.PartyTests.setUp
    start = party.PartyTests.start
    stop = party.PartyTests.stop
    tearDown = party.PartyTests.tearDown
    player = party.PartyTests.player

    def peer(self, login=True):
        """并行编译时注册、登录的密码验证偶尔超过通用测试的 5 秒。"""
        peer = party.PartyTests.peer(self, login)
        peer.sock.settimeout(30)
        return peer

    def clients(self, accounts, scripts):
        """分别使用独立配置目录和账号，四端均通过正式触屏入口离屏运行。"""
        def run(index):
            """为一个客户端运行入队、进图和触屏回放。"""
            folder = self.root / str(index)
            folder.mkdir()
            path = folder / 'events.json'
            path.write_text(json.dumps(scripts[index]), encoding='utf-8')
            args = [mobile.chars.CLIENT, '--characters', '--touch-pad', '--account', accounts[index],
                    '--server', '%s:%d' % self.address, '--events', path, '--inspect']
            env = dict(os.environ, DNF_CONFIG_DIR=str(folder), DNF_PASSWORD=mobile.chars.FIXTURE_PASSWORD)
            result = subprocess.run(args, cwd=mobile.chars.ROOT, env=env, capture_output=True, timeout=120)
            self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', 'replace'))
            return json.loads(result.stdout)['checkpoints']

        with ThreadPoolExecutor(len(accounts)) as pool:
            results = list(pool.map(run, range(len(accounts))))
        screenshots = mobile.checked_screenshots(event for events in scripts for event in events)
        if os.environ.get('DNF_TOUCH_REPORT') == '1':
            output = mobile.chars.ROOT / 'artifacts' / 'mobile-party' / 'verified'
            output.mkdir(parents=True, exist_ok=True)
            for path in screenshots:
                (output / path.name).write_bytes(path.read_bytes())
        return results

    def assert_single_line(self, point, key, available):
        """核对真实渲染参数，限制姓名的可用宽度并保留整行。"""
        style = point['ui']['parameters'][point['control_names'].index(key)]['parameters']
        self.assertEqual(style['line_limit'], 1)
        self.assertGreater(style['width'], 0, key)
        # Font::lines 允许实际行宽超过参数五像素，留白应覆盖这部分。
        self.assertLessEqual(style['width'] + 5, available, key)

    def assert_bars(self, point, names, town=False):
        """核对两行四席与移动控件的间隔、显示身份和真实触摸区域。"""
        states = dict(zip(point['control_names'], point['ui']['states']))
        own = point['party']['own']
        self.assertIn('hud:touch-settings', states)
        obstacles = [(key, state['position'] + state['size']) for key, state in states.items()
                     if key.startswith(('hud:', 'game-window:dungeon-map:')) and state['size']]
        for hit in point['ui']['hits']:
            name = point['control_names'][hit['control']]
            if name.startswith(('hud:', 'game-window:dungeon-map:', 'dungeon-map-toggle')):
                obstacles.append((name, hit['rect']))
        for seat, actor in enumerate(own['members']):
            x, y = 282 + seat % 2 * 95, 4 + seat // 2 * 35
            key = f'party-bar-{seat}'
            self.assertEqual(states[key+'-background']['position'], [x, y])
            self.assertEqual(states[key+'-end']['position'], [x+88, y+13])
            self.assertEqual(states[key+'-hp']['position'], [x+29, y+15])
            self.assertEqual(states[key+'-mp']['position'], [x+29, y+23])
            self.assertEqual(key+'-leader' in states, seat == own['leader'])
            label = f'{key}-name-{actor}'
            self.assertEqual(states[label]['text'], names[actor])
            self.assertEqual(states[label]['position'], [x+31, y])
            self.assert_single_line(point, label, 92-31)
            idx = point['control_names'].index(label)
            hits = [hit['rect'] for hit in point['ui']['hits'] if hit['control'] == idx]
            enabled = town or actor != point['active_character']['status']['actor_id']
            self.assertEqual(hits, [[x, y, 92, 29]] if enabled else [])
            for name, (left, top, w, h) in obstacles:
                self.assertTrue(x+92 <= left or left+w <= x or y+29 <= top or top+h <= y, (key, name))

    def assert_gauges(self, reference, scene, point, widths):
        """独立读取 Base.img，在 854 列画面逐行比较裁剪后的血蓝和未填充背景。"""
        width, height, rows = mobile.png(self.root / (scene+'.png'))
        self.assertEqual((width, height), SIZE)
        states = dict(zip(point['control_names'], point['ui']['states']))
        for seat, actor in enumerate(point['party']['own']['members']):
            x, y = states[f'party-bar-{seat}-background']['position']
            x += mobile.INSET
            hp, mp = widths[actor]
            reference.canvas = bytearray(WIDTH*HEIGHT*3)
            reference.sprite('interface/base.img', 173, (0, 0), clip=(0, 0, 88, 29))
            for frame, dy, count, extent in ((176, 15, 5, hp), (177, 23, 3, mp)):
                reference.sprite('interface/base.img', frame, (29, dy), clip=(0, 0, 29+extent, 29))
                for row in range(dy, dy+count):
                    offset = (row*WIDTH+INSET+29)*3
                    self.assertEqual(rows[y+row][(x+29)*3:(x+88)*3], reference.canvas[offset:offset+59*3],
                                     (scene, actor, row, extent))

    def test_four_clients(self):
        """以满四席长名组队，城镇和副本中实际点击第四席，进图后触摸技能消耗蓝量。"""
        names = ['同房'+ch+'准备走向洛兰地下城' for ch in '甲乙丙丁']
        accounts = [self.player(name, False) for name in names]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_progress SET stamina=37 WHERE character_id IN ('
                       'SELECT character_id FROM characters WHERE name=?)', (names[-1],))

        def save(name):
            """仅队长保存图片，避免四个进程写入同名文件。"""
            return mobile.save(name, self.root)

        gate = party.gate_events()
        roster, sync = dict(type='key', key=']'), mobile.WAIT
        start = gate[:-6] + [wait(town_players=3)]
        load = [wait(room=True), mobile.tick(1000), sync, mobile.tick(2400)]
        ready = wait(party_size=4, connected=True)
        member = (395, 56)
        leader = start + [roster, click('party-edit'), click('party-save'), sync, wait(party_size=1)]
        leader += [wait(invitation=True), click('party-yes'), sync]*3 + [ready, save('town')]
        leader += tap(member) + [save('town-menu')] + tap((300, 200)) + gate[-6:]
        leader += [click('worldmap-start'), sync] + load + [save('room')]
        leader += tap(member) + [save('room-menu')] + tap((300, 200))
        # 真实点击圆形地图右上角，在展开时使用导航入口，再点击图框内的关闭按钮。
        menu = (RIGHT-132, 40)
        leader += tap((RIGHT-23, 35)) + [save('expanded')] + tap(menu) + [save('navigation')]
        leader += tap(menu) + [mobile.save('dismissed')] + tap((620, 94)) + [mobile.save('closed')]
        leader += tap(mobile.SKILL) + [save('skill'), wait(party_size=1)]
        guest = start + [wait(party_count=1), roster, click('party-details-1'), click('party-join-1'), sync, ready]
        guest += load + [mobile.save('room'), wait(member_skill=True), mobile.MENU, click('system:town'), sync]
        results = self.clients(accounts, [leader] + [guest]*3)
        host = results[0]
        ids = [result['room']['active_character']['status']['actor_id'] for result in results]
        actors = dict(zip(ids, names))
        for scene in ('town', 'room'):
            point = host[scene+'-menu']
            fourth = point['party']['own']['members'][3]
            self.assertEqual(point['party']['menu'], [fourth, list(member)])
            self.assertEqual(point['ui']['states'][point['control_names'].index('party-target')]['text'], actors[fourth])
            self.assertIn('party-inspect', point['control_names'])
            self.assertEqual('party-kick' in point['control_names'], scene == 'town')
            self.assert_single_line(point, 'party-target', 100-20)
        self.assert_bars(host['town'], actors, town=True)
        self.assert_bars(host['expanded'], actors)
        expanded = host['expanded']
        self.assertIn('dungeon-map-player', expanded['control_names'])
        states = dict(zip(expanded['control_names'], expanded['ui']['states']))
        top = states['game-window:dungeon-map:frame-0-0']['position'][1]
        for key in ('hud:touch-settings', 'hud:inventory', 'hud:menu'):
            self.assertGreaterEqual(top, states[key]['position'][1] + states[key]['size'][1], key)
        self.assertIn('myinfo:inventory', host['navigation']['control_names'])
        self.assertIn('dungeon-map-player', host['dismissed']['control_names'])
        self.assertNotIn('dungeon-map-player', host['closed']['control_names'])
        self.assertNotIn('myinfo:inventory', host['closed']['control_names'])
        for result in results:
            self.assert_bars(result['room'], actors)
        reference = TownReference()
        town = {actor: (59*37//100,)*2 if actor == ids[-1] else (59, 59) for actor in ids}
        self.assert_gauges(reference, 'town', host['town'], town)
        room = {actor: room_widths(result['room']) for actor, result in zip(ids, results)}
        self.assert_gauges(reference, 'room', host['room'], room)
        data = host['skill']['dungeon']
        self.assertLess(data['mp'], host['room']['dungeon']['mp'])
        room[ids[0]] = room_widths(host['skill'])
        self.assert_gauges(reference, 'skill', host['skill'], room)


if __name__ == '__main__':
    unittest.main()
