"""用移动端实际触点入口回放。仅验证非战斗页面时可运行本脚本并附加 MobileMenu。"""
from contextlib import closing
import json
import math
import os
from pathlib import Path
import mysql_database
import struct
import subprocess
import tempfile
import unittest

import test_characters as chars
import test_dungeon_session as session
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from test_ui_runtime import png
from viewport import INSET, SIZE, WIDTH, check_frame


# 16:9 的 854 列画布沿用中间 640 列的原点，左侧摇杆按左下锚点对齐。
RIGHT = WIDTH - INSET
STICK = (112 - INSET, 348)
ATTACK = (564 + INSET, 385)
# 普攻与下滑后跳共用 145 毫秒的选择时间，长按检查点留到确认后的下一帧。
HELD_ATTACK_MS = 192
JUMP = (580 + INSET, 274)
SKILL = (453 + INSET, 424)
BUFF = (580 + INSET, 187)
WAIT = dict(type='wait_server')
MENU = dict(type='key', key='Escape')
ENTER = [WAIT, dict(type='key', key='Enter'), WAIT]
LORIEN = [dict(type='click', control='worldmap-start'), WAIT, dict(type='tick', milliseconds=1000),
          WAIT, dict(type='tick', milliseconds=2400), dict(type='pointer_leave'),
          dict(type='tick', milliseconds=16), WAIT]


def touch(finger, phase, point):
    """使用逻辑坐标派发独立触点，不经鼠标或按键注入。"""
    x, y = point
    return dict(type='touch', id=finger, phase=phase, x=x, y=y)


def stick(phase, index=0, radius=0):
    """按设计的顺时针 32 个方向生成手指位置，不复用客户端的反向量化代码。"""
    theta = index * math.tau / 32
    return touch(1, phase, (STICK[0] + round(radius * math.cos(theta)),
                            STICK[1] + round(radius * math.sin(theta))))


def tick(ms):
    """按回放的虚拟时钟推进一次更新。"""
    return dict(type='tick', milliseconds=ms)


def advance(ms):
    """分帧完成角色的物理和动作更新。"""
    return [tick(min(ms - at, 32)) for at in range(0, ms, 32)]


def save(name, folder=None):
    """按需保存实际渲染帧和本次回放状态。"""
    event = dict(type='checkpoint', name=name)
    if folder:
        event['screenshot'] = str(folder / (name + '.png'))
    return event


def checked_screenshots(events):
    """逐一检查触控回放要求的截图，缺帧或尺寸错误时在导出报告前失败。"""
    paths = [chars.ROOT / event['screenshot'] for event in events if 'screenshot' in event]
    for path in paths:
        check_frame(path)
    return paths


def check_jump_icon(folder):
    """独立读取 status_icon.img 帧 38h，核对施放前后和查看详情时的实际宽屏 RGB。"""
    root = chars.ROOT / 'dnf-client'
    manifest = json.loads((root / 'active-status-hud-resources.json').read_bytes())
    package, = [p for p in manifest['packages'] if any(
        e['path'] == 'sprite/interface/status_icon.img' for e in p['entries'])]
    path = root / package['output']
    with path.open('rb') as stream:
        entries = read_index(stream, path.stat().st_size, filename_key(chars.ROOT / 'raw-exe/DNF.exe'))
        entry, = [e for e in entries if e['path'] == 'sprite/interface/status_icon.img']
        stream.seek(entry['offset'])
        data = stream.read(entry['bytes'])
    image = parse_img(data)
    frame = image['frames'][0x38]
    assert frame['color'] == 14
    source = decode_pixels(data, image, 0x38)[1]
    words = [value for value, in struct.iter_unpack('<H', source)]
    assert all(value & 0x8000 for value in words)
    rgb = bytes(((value >> shift & 31) << 3) | ((value >> shift & 31) >> 2)
                for value in words for shift in (10, 5, 0))
    # 逻辑视口首列 20、79 开始的 30 像素方格。这里直接使用截图坐标。
    x = 20 + (30 - frame['canvas_width']) // 2 + frame['trim_x']
    y = 79 + (30 - frame['canvas_height']) // 2 + frame['trim_y']
    for name in ('cast', 'active', 'buff-detail'):
        width, height, rows = png(folder / (name + '.png'))
        assert (width, height) == SIZE
        actual = b''.join(row[x*3:(x+frame['width'])*3] for row in rows[y:y+frame['height']])
        assert (actual == rgb) == (name != 'cast'), name


def play(folder, events, address=None):
    """仅显式启用触屏的离屏客户端接收触点，使用独立配置和临时测试频道。"""
    script = folder / 'touch.json'
    script.write_text(json.dumps(events), encoding='utf-8')
    args = [chars.CLIENT, '--characters', '--touch-pad', '--events', script, '--inspect']
    env = dict(os.environ, DNF_CONFIG_DIR=str(folder))
    if address:
        args.extend(['--account', 'test', '--server', '%s:%d' % address])
        env['DNF_PASSWORD'] = chars.FIXTURE_PASSWORD
    else:
        args.extend(['--offline', '--character-page', 'create'])
    result = subprocess.run(args, cwd=chars.ROOT, env=env, capture_output=True, timeout=120)
    if result.returncode:
        raise AssertionError(result.stderr.decode('utf-8', 'replace'))
    screenshots = checked_screenshots(events)
    if os.environ.get('DNF_TOUCH_REPORT') == '1':
        output = chars.ROOT / 'artifacts' / 'mobile-touch'
        output.mkdir(parents=True, exist_ok=True)
        for source in screenshots:
            (output / source.name).write_bytes(source.read_bytes())
    return json.loads(result.stdout)['checkpoints']


class MobileMenu(unittest.TestCase):
    """不启动服务端，验证普通界面的首指捕获和模态范围。"""

    def test_direct_taps(self):
        """跨控件轻点不依赖上次悬停，边缘抖动保留落点，实际拖出与失焦不产生点击。"""
        fighter, gunner = (222, 413), (265, 413)
        with tempfile.TemporaryDirectory() as folder:
            states = play(Path(folder), [
                touch(1, 'start', fighter), touch(1, 'move', (225, 413)), save('held'),
                touch(1, 'end', (226, 413)), save('first'),
                touch(2, 'start', gunner), touch(2, 'end', gunner), save('second'),
                touch(3, 'start', fighter), touch(3, 'move', gunner), save('drag'),
                touch(3, 'end', gunner), save('outside'),
                touch(4, 'start', fighter), dict(type='window_focus', value=False),
                dict(type='window_focus', value=True), touch(4, 'end', fighter), save('focus'),
            ])
        for name, state in states.items():
            cursor = state['ui']['cursor']
            self.assertFalse(cursor['visible'], name)
            self.assertFalse(cursor['owns_pointer'], name)
            expected = {'held': list(fighter), 'drag': list(gunner)}.get(name)
            self.assertEqual(cursor['position'], expected, name)
        self.assertEqual(states['first']['flow']['creation_job'], 1)
        for name in ('second', 'outside', 'focus'):
            self.assertEqual(states[name]['flow']['creation_job'], 2, name)

    def test_menu(self):
        """取消不触发选择，其他手指不接管已有捕获，取名弹窗不穿透。"""
        fighter, gunner = (170, 413), (265, 413)
        with tempfile.TemporaryDirectory() as folder:
            states = play(Path(folder), [
                touch(1, 'start', fighter), touch(1, 'cancel', fighter), save('cancel'),
                touch(1, 'start', fighter), touch(2, 'start', gunner), touch(2, 'end', gunner),
                touch(1, 'end', fighter), save('selected'),
                touch(3, 'start', (380, 340)), touch(3, 'end', (380, 340)),
                touch(4, 'start', gunner), touch(4, 'end', gunner), save('modal'),
            ])
        for state in states.values():
            self.assertIsNone(state['touch_pad'])
        self.assertEqual(states['cancel']['flow']['creation_job'], 0)
        self.assertEqual(states['selected']['flow']['creation_job'], 1)
        self.assertEqual(states['modal']['flow']['modal']['type'], 'name')
        self.assertEqual(states['modal']['flow']['creation_job'], 1)


class MobileWorld(unittest.TestCase):
    """测试服务只使用临时端口、证书、角色和 MySQL 库。"""
    setUp = chars.CharacterTests.setUp
    start = chars.CharacterTests.start
    stop = chars.CharacterTests.stop
    tearDown = chars.CharacterTests.tearDown
    peer = chars.CharacterTests.peer
    create = session.DungeonSession.create

    def test_town(self):
        """连续转一圈，检查内外边界、城镇实际位移、系统菜单和失焦释放。"""
        self.create()
        events = ENTER + [save('entry'), stick('start'), stick('move', 0, 11), save('dead')]
        # 原图死区、走跑分界分别是 32 和 148，缩放到 176 后为 11 和 50.875。
        for i in range(32):
            events += [stick('move', i, 40), tick(16), save(str(i))]
        events += [
            stick('move', 0, 50), tick(100), save('walk', self.root),
            stick('move', 0, 51), tick(100), save('run'),
            stick('move', 0, 144), save('outside'),
            stick('move', 0, 40), save('back'), MENU, save('menu', self.root),
            stick('end'), MENU, save('resume'),
            stick('start'), stick('move', 16, 74), save('left'),
            dict(type='window_focus', value=False), dict(type='window_focus', value=True),
            stick('move', 16, 74), tick(100), save('focus'), tick(100), save('stopped'),
        ]
        states = play(self.root, events, self.address)
        self.assertEqual(states['entry']['touch_pad']['center'], list(STICK))
        for i in range(32):
            pad = states[str(i)]['touch_pad']
            self.assertEqual((pad['mode'], pad['index']), ('walk', i))
            vx, vy = (axis['velocity'] for axis in states[str(i)]['town']['player']['axes'])
            self.assertGreater(math.hypot(vx, vy), 0)
            delta = math.remainder(math.atan2(vy, vx) - i * math.tau / 32, math.tau)
            self.assertAlmostEqual(delta, 0, places=5, msg=f'第 {i} 档的角色实际方向')
        for name in ['entry', 'dead', 'resume', 'focus', 'stopped']:
            self.assertEqual(states[name]['touch_pad']['mode'], 'idle', name)
        for name, mode in [('walk', 'walk'), ('run', 'run'), ('outside', 'run'),
                           ('back', 'walk'), ('left', 'run')]:
            self.assertEqual(states[name]['touch_pad']['mode'], mode, name)
        self.assertEqual(states['menu']['touch_pad']['mode'], 'idle')
        self.assertTrue(states['menu']['touch_pad']['blocked'])
        self.assertIn('system:character', states['menu']['control_names'])
        x = {name: state['town']['player']['axes'][0]['position'] for name, state in states.items()}
        self.assertGreater(x['walk'], x['entry'])
        self.assertGreater(x['run'], x['walk'])
        self.assertGreater(x['run'] - x['walk'], x['walk'] - x['31'])
        self.assertEqual(x['focus'], x['stopped'])

    def test_town_npc(self):
        """赛丽亚房间的代币商店位于摇杆内圈，短点开菜单，拖动后原处抬手不点击。"""
        self.create()
        npc = (30, 350)
        states = play(self.root, ENTER + [
            save('entry'), touch(1, 'start', npc), touch(1, 'cancel', npc), save('cancel'),
            touch(1, 'start', npc), tick(16), touch(1, 'move', (31, 351)), touch(1, 'end', npc),
            save('shop', self.root), MENU, save('closed'),
            touch(1, 'start', npc), stick('move', 0, 72), tick(100), save('drag'),
            touch(1, 'move', npc), touch(1, 'end', npc), save('released'),
        ], self.address)
        shop = states['shop']
        self.assertIn('npc:shop', shop['control_names'])
        self.assertIn('npc:menu', shop['control_names'])
        self.assertEqual(shop['touch_pad']['mode'], 'idle')
        self.assertTrue(shop['touch_pad']['blocked'])
        self.assertEqual(shop['town']['player']['axes'], states['entry']['town']['player']['axes'])
        for name in ['cancel', 'closed', 'drag', 'released']:
            self.assertNotIn('npc:menu', states[name]['control_names'], name)
        self.assertEqual(states['drag']['touch_pad']['mode'], 'run')
        self.assertGreater(states['drag']['town']['player']['axes'][0]['position'],
                           states['closed']['town']['player']['axes'][0]['position'])
        self.assertEqual(states['released']['touch_pad']['mode'], 'idle')

    def attack_pixels(self, name):
        """提取普攻图案中心的红通道，避开透明边缘、摆放位置和其余战场的影响。"""
        w, h, rows = png(self.root / (name + '.png'))
        self.assertEqual((w, h), SIZE)
        x, y = ATTACK[0] + INSET, ATTACK[1]
        return b''.join(row[(x-14)*3:(x+14)*3:3] for row in rows[y-14:y+14])

    def test_dungeon_map_and_menu(self):
        """展开地图不打断移动或攻击。弹出菜单保留按钮，点击菜单外只关闭菜单。"""
        self.create()
        events = session.gate_events() + LORIEN + [
            save('before-map', self.root), stick('start'), stick('move', 16, 72), *advance(96),
            dict(type='click', control='dungeon-map-toggle'), save('expanded', self.root),
            *advance(96), save('map-walk'), stick('end'),
            touch(2, 'start', ATTACK), *advance(HELD_ATTACK_MS), save('map-hit', self.root),
            touch(2, 'end', ATTACK), *advance(900),
            dict(type='click', control='game-window:dungeon-map:close'), save('closed'),
            MENU, save('battle-menu', self.root),
            touch(4, 'start', ATTACK), touch(4, 'end', ATTACK), *advance(96), save('outside-tap'),
            touch(5, 'start', ATTACK), *advance(HELD_ATTACK_MS), save('new-attack'), touch(5, 'end', ATTACK),
        ]
        states = play(self.root, events, self.address)
        # 触屏只去掉圆框内的全幅底色。展开、收起均保留外框、房间和玩家。
        for name in ['before-map', 'expanded', 'closed']:
            controls = states[name]['control_names']
            self.assertNotIn('minimap-background', controls)
            self.assertNotIn('minimap-background-overlay', controls)
            self.assertTrue({'dungeon-title', 'minimap-room-578-60', 'minimap-player',
                             'dungeon-map-toggle'}.issubset(controls), name)
        for name in ['expanded', 'map-walk', 'map-hit']:
            self.assertIn('dungeon-map-player', states[name]['control_names'])
        self.assertNotIn('dungeon-map-player', states['closed']['control_names'])
        self.assertEqual(states['expanded']['touch_pad']['mode'], 'run')
        self.assertFalse(states['expanded']['touch_pad']['blocked'])
        self.assertTrue(states['battle-menu']['touch_pad']['blocked'])
        self.assertLess(states['map-walk']['dungeon']['position'][0],
                        states['expanded']['dungeon']['position'][0])
        self.assertEqual(states['map-hit']['dungeon']['state'], 'NormalAttack')
        self.assertIn('system:town', states['battle-menu']['control_names'])
        self.assertNotIn('system:town', states['outside-tap']['control_names'])
        self.assertEqual(states['outside-tap']['dungeon']['state'], 'Standing')
        self.assertEqual(states['new-attack']['dungeon']['state'], 'NormalAttack')
        for name in ['expanded', 'battle-menu']:
            self.assertEqual(states[name]['touch_pad']['pressed'], [False]*3)
        self.assertEqual(self.attack_pixels('expanded'), self.attack_pixels('before-map'))
        # 菜单使用透明度 96 的黑色蒙层，底部普攻图案保留且与原图同位置。
        base = self.attack_pixels('before-map')
        dim = self.attack_pixels('battle-menu')
        self.assertLessEqual(max(abs(a * (255-96) / 255 - b) for a,b in zip(base,dim)), 2)
        self.assertGreater(sum(self.attack_pixels('map-hit')), sum(self.attack_pixels('expanded')))

    def test_job_controls(self):
        """同一账号按槽位轮换六个职业，检查头像、普攻图标、实际攻击和跳跃。"""
        peer = self.peer()
        peer.roster()
        for job in range(6):
            self.assertEqual(peer.create(f'Touch{job}', job)[0], b'\x01')
        peer.close()
        events = [WAIT]
        for job in range(6):
            if job:
                events += session.return_to_selection()
            events += [
                dict(type='click', control=f'character-{job}'), *session.gate_events()[1:],
                *LORIEN, save(f'job-{job}', self.root),
                touch(1, 'start', ATTACK), *advance(HELD_ATTACK_MS), save(f'attack-{job}'),
                touch(1, 'end', ATTACK), *advance(1250),
                touch(2, 'start', JUMP), *advance(224), save(f'jump-{job}'), touch(2, 'end', JUMP),
            ]
        states = play(self.root, events, self.address)
        icons = []
        portraits = set()
        for job in range(6):
            with self.subTest(job=job):
                self.assertEqual(states[f'job-{job}']['touch_pad']['job'], job)
                self.assertEqual(states[f'attack-{job}']['dungeon']['state'], 'NormalAttack')
                jump = states[f'jump-{job}']['dungeon']
                self.assertEqual(jump['state'], 'Jump')
                self.assertGreater(jump['position'][2], 0)
                icon = self.attack_pixels(f'job-{job}')
                # 只取圆框内不透明的脸部区域，检查切换职业后没有沿用上一角色的合成缓存。
                rows = png(self.root / f'job-{job}.png')[2]
                face = b''.join(row[30*3:58*3] for row in rows[27:55])
                self.assertNotIn(face, portraits)
                portraits.add(face)
                # 至少一处由深色底板变成金色图案，排除背景动画引起的微小色差。
                for previous in icons:
                    self.assertGreater(max(abs(a-b) for a, b in zip(icon, previous)), 127)
                icons.append(icon)

    def test_dungeon(self):
        """指向和攻击独立捕获，走转跑、起跳空斩和 Z 都通过正式角色动作验证。"""
        self.create()
        events = session.gate_events() + LORIEN + [
            save('ready', self.root),
            stick('start'), stick('move', 16, 38), *advance(160), save('walk'),
            touch(2, 'start', ATTACK), *advance(HELD_ATTACK_MS), save('hit', self.root),
            touch(6, 'start', ATTACK), touch(6, 'end', ATTACK),
            touch(2, 'move', JUMP), save('drag'), touch(2, 'end', JUMP),
            save('one'), stick('end'), tick(1100),
            stick('start'), stick('move', 16, 72), *advance(128), save('run', self.root),
            stick('cancel'), *advance(144), save('released'),
            touch(3, 'start', JUMP), *advance(224), save('jump'),
            touch(4, 'start', ATTACK), *advance(48), save('air', self.root),
            touch(3, 'cancel', JUMP), save('attack_only'), touch(4, 'end', ATTACK),
            *advance(1152), touch(5, 'start', SKILL), *advance(70), save('skill'),
            touch(5, 'end', SKILL), save('end'),
        ]
        states = play(self.root, events, self.address)
        self.assertIsNone(states['gate']['touch_pad'])
        ready = states['ready']['touch_pad']
        self.assertEqual(ready['job'], 0)
        for name, pos in [('center', STICK), ('attack', ATTACK), ('jump', JUMP), ('skill', SKILL)]:
            self.assertEqual(ready[name], list(pos), name)
        for name, buttons in [('hit', [True, False, False]), ('drag', [True, False, False]),
                              ('one', [False]*3),
                              ('jump', [False, True, False]), ('air', [True, True, False]),
                              ('attack_only', [True, False, False]), ('skill', [False, False, True]),
                              ('end', [False]*3)]:
            self.assertEqual(states[name]['touch_pad']['pressed'], buttons, name)
        for name, mode in [('hit', 'walk'), ('one', 'walk'), ('run', 'run'), ('released', 'idle')]:
            self.assertEqual(states[name]['touch_pad']['mode'], mode, name)
        dungeon = {k: v['dungeon'] for k, v in states.items()}
        self.assertLess(dungeon['walk']['position'][0], dungeon['ready']['position'][0])
        self.assertEqual(dungeon['hit']['state'], 'NormalAttack')
        self.assertEqual(dungeon['run']['state'], 'Running')
        self.assertEqual(dungeon['jump']['state'], 'Jump')
        self.assertGreater(dungeon['jump']['position'][2], 0)
        self.assertEqual(dungeon['air']['state'], 'JumpAttack')
        self.assertTrue(dungeon['skill']['z_cooling'])
        self.assertLess(dungeon['skill']['mp'], dungeon['jump']['mp'])
        # 只看不透明度接近满值的按钮内部，按下图案的高光应比抬起时亮。
        self.assertGreater(sum(self.attack_pixels('hit')), sum(self.attack_pixels('ready')))

    def test_buff_command(self):
        """跃翔只放技能页。用摇杆上、技能指令 2 发动，检查两键各自捕获和原 Z 技能。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=10')
            db.execute('INSERT INTO character_skills SELECT character_id,175,1 FROM characters')
            db.execute('INSERT INTO character_skill_slots SELECT character_id,175,194 FROM characters')
        events = session.gate_events() + LORIEN + [
            save('ready'),
            # JumpPowerUp.skl 的指令为 (UP), (BUFF)，单独按第二键不应发动跃翔或上挑。
            touch(2, 'start', BUFF), tick(32), save('alone'), touch(2, 'end', BUFF), tick(32),
            stick('start'), stick('move', 24, 40), tick(32), save('up'), stick('end'), tick(32),
            touch(2, 'start', BUFF), tick(32), save('cast', self.root),
            touch(3, 'start', SKILL), save('both'), touch(2, 'end', BUFF), save('z-only'),
            touch(3, 'cancel', SKILL), *advance(800), save('active', self.root),
            # 松手后以第二个触点查看图标；原摇杆仍捕获第一指。
            stick('start'), stick('move', 0, 40),
            touch(2, 'start', (35 - INSET, 94)), touch(2, 'end', (35 - INSET, 94)),
            tick(32), save('buff-detail', self.root),
            touch(2, 'start', (35 - INSET, 94)), touch(2, 'end', (35 - INSET, 94)),
            stick('end'), tick(32), save('buff-closed'),
            touch(4, 'start', SKILL), *advance(70), save('z'), touch(4, 'end', SKILL),
        ]
        states = play(self.root, events, self.address)
        pad = states['ready']['touch_pad']
        self.assertEqual(pad['skill'], list(SKILL))
        self.assertEqual(pad['buff'], list(BUFF))
        self.assertNotIn(175, [slot['id'] for group in pad['rings'] + pad['singles']
                               for slot in group['slots'] if slot is not None])
        for name in ('ready', 'alone', 'cast', 'both', 'z-only', 'active', 'z'):
            pad = states[name]['touch_pad']
            self.assertEqual(pad['pressed'], [False, False, name in ('both', 'z-only', 'z')], name)
            self.assertEqual(pad['buff_pressed'], name in ('alone', 'cast', 'both'), name)
        self.assertEqual(states['up']['touch_pad']['index'], 24)
        self.assertEqual(states['alone']['dungeon']['state'], 'Standing')
        self.assertEqual(states['alone']['dungeon']['mp'], states['ready']['dungeon']['mp'])
        cast = states['cast']['dungeon']
        self.assertEqual(cast['state'], 'Buff')
        self.assertLess(cast['mp'], states['up']['dungeon']['mp'])
        # 跳跃力增加在施放完成后才进入状态栏，对应 status_icon.img 的 0x38 帧。
        self.assertNotIn('hud:status-select:56', states['ready']['control_names'])
        self.assertNotIn('hud:status-select:56', states['cast']['control_names'])
        self.assertIn('hud:status-select:56', states['active']['control_names'])
        self.assertIn('hud:status-detail:1', states['buff-detail']['control_names'])
        self.assertEqual(states['buff-detail']['touch_pad']['mode'], 'walk')
        self.assertNotIn('hud:status-detail', states['buff-closed']['control_names'])
        self.assertIn('hud:status-select:56', states['buff-closed']['control_names'])
        check_jump_icon(self.root)
        self.assertFalse(states['active']['dungeon']['z_cooling'])
        self.assertTrue(states['z']['dungeon']['z_cooling'])


if __name__ == '__main__':
    unittest.main()
