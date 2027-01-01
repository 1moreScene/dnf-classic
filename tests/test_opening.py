"""通过正式频道验证开场房、教学状态与返回。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_characters as characters
from reference_dungeon_exe import DungeonMachine, loading_data
from viewport import INSET, SIZE


class OpeningSource(unittest.TestCase):
    """只读核对原程序的教学跳表、职业素材和声音引用。"""

    def test_native_tables(self):
        """追踪 push 的实际字符串指针和减五后的两级分派。"""
        import hashlib
        from exe_disasm import load_pe
        raw, _, _, off = load_pe(characters.ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')

        def string_at(address):
            """从 push imm32 取 UTF-16 字面量。"""
            self.assertEqual(raw[off(address)], 0x68)
            pos = off(struct.unpack_from('<I', raw, off(address) + 1)[0])
            return raw[pos:pos+160].decode('utf-16le', errors='replace').split(chr(0))[0]

        jobs = ['Swordman', 'Fighter', 'Gunner', 'Mage', 'Priest', 'FemaleGunner']
        sites = [0x9EE749, 0x9EE758, 0x9EE76C, 0x9EE77B, 0x9EE78F, 0x9EE79E]
        for address, job in zip(sites, jobs, strict=True):
            self.assertEqual(string_at(address), f'Interface/Tutorial02/ComicCut{job}.img')
        self.assertEqual(string_at(0x9EF267), 'M_TUTORIAL')
        self.assertEqual(string_at(0x9EF326), 'TUTORIAL')
        self.assertEqual(string_at(0xA0D7D2) + string_at(0xADE095), 'UI/Tutorial/DashButtonLeft1.ani.als')
        for module, target in [(5, 0xA7A1B6), (33, 0xA7A1C6), (11, 0xA7A5BC)]:
            index = raw[off(0xA7A71C) + module - 5]
            self.assertEqual(struct.unpack_from('<I', raw, off(0xA7A6BC) + index * 4)[0], target)
        for site, module in [(0xA7A1B6, 33), (0xA7A1C6, 1), (0xA7A5C8, 31)]:
            self.assertEqual(raw[off(site):off(site)+2], bytes([0x6A, module]))


class Opening(unittest.TestCase):
    """使用独立数据库和本机随机端口。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    opening = True

    def test_migration(self):
        """升级只标记旧角色，重启后新增角色仍待教学。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('旧版角色')[0], b'\1')
        p.close()
        self.stop()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE schema_version SET version=2')
        self.start()
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('新版角色')[0], b'\1')
        p.close()
        self.stop()
        self.start()
        p = self.peer()
        p.roster()
        p.send(4, b'\0')
        self.assertEqual(p.receive()[2][85:87], bytes([1, 30]))
        p.read_player_sync()
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        p.send(4, b'\1')
        self.assertEqual(p.receive()[2][85], 0)
        p.read_player_sync()
        self.assertEqual(p.receive(), (0, 136, b'0000000'))

    def test_reconnect(self):
        """预加载断开仍可进入，30 已落库后重选则补齐 31。"""
        import time
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('教学重连')[0], b'\1')
        for attempt in range(3):
            if attempt:
                p = self.peer()
                p.roster()
            # 旧连接释放租约可能晚于新连接登录。
            for _ in range(50):
                p.send(4, b'\0')
                result = p.receive()
                if result != (1, 4, b'\0\x13'):
                    break
                time.sleep(.02)
            self.assertEqual(result[:2], (1, 4))
            if attempt == 2:
                self.assertEqual(result[2][85:88], bytes([2, 30, 31]))
                return
            self.assertEqual(result[2][83:86], bytes([1, 0, 0]))
            p.read_player_sync()
            self.assertEqual(p.receive(), (0, 136, b'0000000'))
            p.send(15)
            self.assertEqual(p.receive(), (1, 15, b'\0\x15'))
            p.send(16, struct.pack('<HBB', 10000, 0, 0))
            self.assertEqual(p.receive()[:2], (0, 28))
            self.assertEqual(p.receive()[:2], (0, 29))
            if attempt:
                p.send(153, struct.pack('<IB', 30, 1))
                self.assertEqual(p.receive(), (1, 153, b'\1\0'))
            p.close()

    def test_return(self):
        """命令 45 和模块 31 均回房，持久化一次，校准疲劳且不虚弱。"""
        for job in range(6):
            p = self.peer()
            p.roster()
            name = '教学角色' + str(job)
            self.assertEqual(p.create(name, job)[0], b'\1')
            p.send(4, bytes([job]))
            self.assertEqual(p.receive()[2][83:86], bytes([1, 0, 0]))
            p.read_player_sync()
            self.assertEqual(p.receive(), (0, 136, b'0000000'))
            p.send(15)
            self.assertEqual(p.receive(), (1, 15, b'\0\x15'))
            p.send(16, struct.pack('<HBB', 10000, 0, 0))
            kind, op, info = p.receive()
            self.assertEqual((kind, op, info[:2]), (0, 28, struct.pack('<H', 10000)))
            kind, op, room = p.receive()
            self.assertEqual((kind, op, room[:2], struct.unpack_from('<HB', room, 8)), (0, 29, bytes(2), (61000, 4)))
            p.send(153, struct.pack('<IB', 30, 1))
            self.assertEqual(p.receive(), (1, 153, b'\1\0'))
            p.send(40, DungeonMachine().loading(*loading_data(self.root, name), 0x5566))
            self.assertEqual(p.receive()[:2], (0, 36))
            self.assertEqual(p.receive()[:2], (0, 30))
            if job % 2:
                p.send(45)
            else:
                request_reward = job != 0
                p.send(153, struct.pack('<IB', 31, request_reward))
                if request_reward:
                    self.assertEqual(p.receive(), (1, 153, b'\1\0'))
            seen = []
            while 3 not in seen:
                kind, op, body = p.receive()
                self.assertNotEqual(op, 153)
                if op == 24:
                    self.assertEqual(body[:2], b'\1\1')
                seen.append(op)
            self.assertIn(24, seen)
            self.assertEqual(p.friend_list, b'\0')
            with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                self.assertEqual(db.execute('SELECT tutorial_completed,used_fatigue,cumulative_fatigue,stamina FROM characters JOIN character_progress USING(character_id) WHERE name=?', (name,)).fetchone(), (1, 0, 0, 100))
                self.assertEqual(db.execute('SELECT module FROM characters JOIN character_tutorial_modules USING(character_id) WHERE name=? ORDER BY module', (name,)).fetchall(), [(30,), (31,)])
            p.close()

    def test_rescue(self):
        """只用正式客户端的键盘移动和攻击，最后一只死亡由频道确认。"""
        import json
        import math
        import os
        import subprocess
        import time
        from test_dungeon_battle import walk, route

        p = self.peer()
        p.roster()
        p.create('森林救援')
        p.close()
        events = self.root / 'opening.json'
        enter = dict(type='key', key='Enter')
        wait = dict(type='wait_server')
        actions = self.start_room() + [
            dict(type='key', key='Escape'), enter, dict(type='tick', milliseconds=600),
            dict(type='click', control='npc-dialog:skip'), dict(type='click', control='tutorial:accept'),
            dict(type='stream_inputs'), dict(type='tick', milliseconds=800),
            dict(type='checkpoint', name='rescue'),
            dict(type='tick', milliseconds=5000), enter, dict(type='checkpoint', name='thanks'),
            dict(type='tick', milliseconds=5000), enter, wait,
        ]
        events.write_text(json.dumps(actions), encoding='utf8')
        command = [str(characters.CLIENT), '--characters', '--account', 'test', '--server',
                   f'{self.address[0]}:{self.address[1]}', '--events', str(events), '--inspect']
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              encoding='utf8', cwd=characters.ROOT, env=dict(os.environ,
                              DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root))) as client:
            try:
                held, grid, path, goal = [], None, [], None
                keys = {}
                for i in range(1800):
                    keys = {k: k in held for k in set(held) | set(keys)}
                    client.stdin.write(json.dumps(dict(ms=40, keys=keys, passable=grid is None)) + '\n')
                    client.stdin.flush()
                    r = json.loads(client.stdout.readline())
                    grid = r.get('passable', grid)
                    mobs = r['battle']['monsters']
                    self.assertEqual(len(mobs), 4)
                    if all(m['confirmed'] for m in mobs):
                        break
                    held = []
                    alive = [m for m in mobs if m['hp'] > 0]
                    if not alive:
                        time.sleep(.01)
                        continue
                    x, y, _ = r['position']
                    mob = min(alive, key=lambda m: math.dist((x, y), m['position'][:2]))
                    tx, ty, _ = mob['position']
                    dx, dy = tx-x, ty-y
                    if abs(dx) > 84 or abs(dy) > 32:
                        if not path or math.dist(goal, (tx, ty)) > 64:
                            goal = tx, ty
                            path = route(grid, (x, y), goal)
                        while path and math.dist(path[-1], (x, y)) <= 10:
                            path.pop()
                        if path:
                            held = walk(path[-1][0]-x, path[-1][1]-y)
                            continue
                    face = 'Left' if dx < 0 else 'Right'
                    if abs(dy) > 5:
                        held.append('ArrowUp' if dy < 0 else 'ArrowDown')
                    if abs(dx) > 25 or r['facing'] != face:
                        held.append('Arrow' + face)
                    if abs(dy) <= 13 and abs(dx) <= 70 and r['facing'] == face and i % 2 == 0:
                        held.append('KeyZ' if not r['z_cooling'] and i % 6 == 4 else 'KeyX')
                else:
                    self.fail((r['position'], [(m['position'], m['hp'], m['confirmed']) for m in mobs]))
                result, _ = client.communicate('null\n', timeout=20)
                self.assertEqual(client.returncode, 0)
                report = json.loads(result)
                for name in ('rescue', 'thanks'):
                    self.assertEqual(report['checkpoints'][name]['game_ui']['npc_dialog']['tutorial'], 11)
                self.assertEqual(report['flow']['page'], 'town')
            finally:
                if client.poll() is None:
                    client.kill()

    def start_room(self):
        """等待通知 30 后走完首房插图。"""
        wait = dict(type='wait_server')
        return [wait, dict(type='key', key='Enter'), wait, dict(type='tick', milliseconds=1050),
                wait, dict(type='tick', milliseconds=2450)]

    def test_dialog_guides(self):
        """逐句读完首段，核对教学分派、键位帧与 ALS 三条附加动画。"""
        p = self.peer()
        p.roster()
        jobs = ['Swordman', 'Fighter', 'Gunner', 'Mage', 'Priest', 'atGunner']
        for job in range(len(jobs)):
            self.assertEqual(p.create('教学引导' + str(job), job)[0], b'\1')
        p.close()
        strings = (characters.ROOT / 'dnf-client/Strings/etc.txt').read_text(encoding='gbk')
        dialogs = dict(line.split('>', 1) for line in strings.splitlines() if line.startswith('dialog_') and '>' in line)
        for job, name in enumerate(jobs):
            with self.subTest(job=name):
                modules = []
                for module in [0, 5, 33, 1, 2, 3, 4, 10, 6, 7, 8, 9]:
                    pages = 1
                    if module in (0, 2, 4, 6, 7, 8, 9):
                        pages += dialogs[f'dialog_{name}_{module + 1}'].count(r'\n')
                    modules.extend([module] * pages)
                self.check_guides(job, modules)

    def check_guides(self, job, modules):
        """按职业对白实际换行数推进，检查发言切换和图层。"""
        enter = dict(type='key', key='Enter')
        actions = self.start_room()
        actions[1:1] = [dict(type='key', key='ArrowRight')] * job
        actions += [
            dict(type='tick', milliseconds=20001), dict(type='checkpoint', name='auto'),
            dict(type='key', key='Escape'), enter, dict(type='tick', milliseconds=600),
        ]
        def key_event(key, down):
            """与窗口使用同一物理键入口，区分按下、持续与松开。"""
            return dict(type='physical_key_state', key=key, down=down)

        # 选取与 Z 不同的另一项初始主动技能，验证按槽位施放。
        keys = {5: 'ArrowRight', 33: 'ArrowRight', 6: 'KeyX', 7: 'KeyC', 8: 'KeyZ',
                9: 'KeyA' if job in (0, 3) else 'KeyS'}
        for i, module in enumerate(modules):
            actions += [dict(type='tick', milliseconds=3800), dict(type='checkpoint', name=str(i))]
            if job == 0 and i == modules.index(module) and module in (0, 5):
                # 剧情发言及教学的跳过确认层都必须继续拦截角色按键。
                if module == 5:
                    actions.append(dict(type='key', key='Escape'))
                actions += [key_event('ArrowRight', True), dict(type='tick', milliseconds=100),
                            dict(type='checkpoint', name=f'blocked-{module}'), key_event('ArrowRight', False)]
                if module == 5:
                    actions.append(dict(type='key', key='Escape'))
            if module in keys and i == modules.index(module):
                key = keys[module]
                if module == 33:
                    actions += [key_event(key, True), dict(type='tick', milliseconds=45),
                                key_event(key, False), dict(type='tick', milliseconds=45)]
                actions += [key_event(key, True), dict(type='tick', milliseconds=45),
                            dict(type='checkpoint', name=f'practice-{module}'), key_event(key, False)]
                actions += [dict(type='tick', milliseconds=100)] * 16
            actions.append(enter)
        data, _ = self.ui(actions, f"guide-{job}")
        states = data['checkpoints']
        self.assertEqual(states['auto']['comic']['page'], 1)
        for i, module in enumerate(modules):
            state = states[str(i)]
            self.assertEqual(state['game_ui']['npc_dialog']['tutorial'], module)
            ui = dict(zip(state['control_names'], state['ui']['states'], strict=True))
            if module in (5, 6, 7, 8):
                key = ui['npc-dialog:key']
                self.assertEqual(key['image']['frame'], {5: 13, 6: 5, 7: 6, 8: 4}[module])
            elif module == 33:
                for suffix, frame in zip(['', ':bl2', ':br1', ':br2'], [1, 1, 0, 0], strict=True):
                    layer = ui['npc-dialog:dash' + suffix]
                    self.assertEqual(layer['position'], [200, 143])
                    self.assertEqual(layer['animation']['frame'], frame)
                    self.assertGreater(layer['animation']['loops'], 0)
        if job == 0:
            for module in (0, 5):
                self.assertEqual(states[f'blocked-{module}']['dungeon']['position'],
                                 states[str(modules.index(module))]['dungeon']['position'])
            self.assertIn('tutorial:accept', states['blocked-5']['control_names'])
        for module in keys:
            before = states[str(modules.index(module))]['dungeon']
            practice = states[f'practice-{module}']
            self.assertEqual(practice['game_ui']['npc_dialog']['tutorial'], module)
            after = practice['dungeon']
            if module in (5, 33):
                self.assertGreater(after['position'][0], before['position'][0])
                if module == 33:
                    self.assertEqual(after['state'], 'Running')
            elif module in (6, 7):
                self.assertEqual(after['state'], 'NormalAttack' if module == 6 else 'Jump')
            else:
                self.assertLess(after['mp'], before['mp'])
                if module == 8:
                    self.assertTrue(after['z_cooling'])
            self.assertEqual([m['position'] for m in after['battle']['monsters']],
                             [m['position'] for m in states['0']['dungeon']['battle']['monsters']])
        self.assertIsNone(data['game_ui']['npc_dialog'])
        self.assertEqual(data['flow']['page'], 'dungeon')

    def test_comic_viewport(self):
        """在选角时定位指针，漫画初次显示、空闲、确认、取消后均保留游戏手形。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('开场画面')[0], b'\1')
        p.close()
        events = self.start_room()
        events.insert(1, dict(type='pointer', x=300, y=215))
        events += [dict(type='checkpoint', name='first'), dict(type='tick', milliseconds=4200),
                   dict(type='key', key='Escape'), dict(type='checkpoint', name='question'),
                   dict(type='key', key='Escape')]
        data, png = self.ui(events)
        for d in [*data['checkpoints'].values(), data]:
            cursor = d['ui']['cursor']
            self.assertEqual(cursor['position'], [300, 215])
            self.assertEqual((cursor['visible'], cursor['owns_pointer'], cursor['frame']), (True, True, 62))
        width, height, rows = characters.png(png)
        self.assertEqual((width, height), SIZE)
        # 漫画保留原插图。宽屏两端由场景遮罩覆盖，正文边缘不能被遮罩截去。
        left, right = INSET * 3, (width - INSET) * 3
        mask = bytes([16, 16, 16]) * INSET
        for row in rows:
            self.assertEqual((row[:left], row[right:]), (mask, mask))
            self.assertTrue(any(row[left:left+3]) and any(row[right-3:right]))
        for row in (rows[0], rows[-1]):
            self.assertTrue(any(row[left:left+192 * 3]) and any(row[right-192 * 3:right]))

    def test_comic_and_giveup(self):
        """逐职业走前后翻页、取消、跳过、提前回城与重新选择。"""
        wait = dict(type='wait_server')
        enter = dict(type='key', key='Enter')
        esc = dict(type='key', key='Escape')
        p = self.peer()
        p.roster()
        for job in range(6):
            self.assertEqual(p.create('教学漫画' + str(job), job)[0], b'\1')
        p.close()
        for job, (name, count) in enumerate(zip(
                ['swordman', 'fighter', 'gunner', 'mage', 'priest', 'femalegunner'],
                [20, 15, 20, 19, 16, 22], strict=True)):
            with self.subTest(job=job):
                start = self.start_room()
                start[1:1] = [dict(type='key', key='ArrowRight')] * job
                actions = start + [
                    dict(type='checkpoint', name='comic'),
                    dict(type='click', control='comic-next'), dict(type='tick', milliseconds=1000),
                    dict(type='checkpoint', name='next'), dict(type='key', key='ArrowLeft'),
                    dict(type='click', control='comic-skip'), esc, dict(type='checkpoint', name='cancel'),
                    esc, enter, dict(type='tick', milliseconds=600), dict(type='checkpoint', name='intro'),
                    dict(type='click', control='npc-dialog:skip'), dict(type='click', control='tutorial:accept'),
                    dict(type='tick', milliseconds=200), esc, dict(type='click', control='system:town'), wait,
                    dict(type='checkpoint', name='home'),
                    esc, dict(type='click', control='system:character'), wait, enter, wait,
                ]
                data, _ = self.ui(actions, name)
                states = data['checkpoints']
                comic = states['comic']['comic']
                self.assertEqual(comic['image'], f'interface/tutorial02/comiccut{name}.img')
                self.assertEqual(comic['count'], count)
                self.assertEqual(states['next']['comic']['page'], 1)
                self.assertEqual(states['cancel']['comic']['page'], 0)
                self.assertFalse(states['cancel']['comic']['confirm'])
                self.assertEqual(states['intro']['game_ui']['npc_dialog']['tutorial'], 0)
                self.assertEqual(states['intro']['dungeon']['map_index'], 61000)
                self.assertEqual(states['intro']['dungeon']['field_npcs'][0][1], [1068, 273, 0])
                for state in [states['home'], data]:
                    self.assertEqual(state['flow']['page'], 'town')
                    self.assertIsNone(state['comic'])
                    self.assertIsNone(state['dungeon'])
                    self.assertEqual(state['ui']['path'], 'map/elvengard/gate.map')
