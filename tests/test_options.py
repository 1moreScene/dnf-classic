"""系统菜单和 60 号设置窗口。只用正式离屏输入、临时配置和本地测试服务。"""
from contextlib import closing
import os
import sqlite3
import struct
import unittest
from unittest.mock import patch

import test_characters as characters
from test_skill_quickslot import ENTER, key, drag, pointer, right, sealed


def tap(name):
    """使用命名键入口。"""
    return dict(type='key', key=name)


def click(name):
    """公共场景查找控件实际命中区并分发按下、松开。"""
    return dict(type='click', control=name)


def point(x, y):
    """对子控件、单选项和列表按实际逻辑坐标点击。"""
    return [pointer(x, y), dict(type='mouse', down=True), dict(type='mouse', down=False)]


def project(x, y, percent):
    """按屏幕下沿中点缩放，返回回放使用的逻辑坐标。"""
    return 320 + ((x - 320)*percent + 50)//100, 480 + ((y - 480)*percent + 50)//100


def save(name):
    """保存界面、玩家和声音快照。"""
    return dict(type='checkpoint', name=name)


def wheel(lines):
    """滚动窗口内的键位列表。"""
    return [pointer(304, 198), dict(type='wheel', lines=lines)]


def options(report):
    """读取当前实际编辑器而非自行拼装输入模型。"""
    return report['game_ui']['options']


MENU = tap('Escape')
KEYS = [MENU, click('system:keyboard')]
RETURN = [MENU, click('system:character'), dict(type='wait_server')]


class Options(unittest.TestCase):
    """一条用例使用一个独立账号库和配置目录。"""
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def setUp(self):
        """生成角色并保存独立协议端收到的默认值。"""
        characters.CharacterTests.setUp(self)
        self.addCleanup(characters.CharacterTests.tearDown, self)
        env = patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root))
        env.start()
        self.addCleanup(env.stop)
        user = self.peer()
        user.roster()
        self.defaults = user.options
        self.assertEqual(user.create('设置测试')[0], b'\1')
        user.close()

    def test_settings(self):
        """点击菜单、开关、三级单选框、滑杆、格式列表和昵称类型，核对保存前后的区别。"""
        self.assertEqual(struct.unpack_from('<I', self.defaults, 4 + 19 * 4)[0], 1)
        events = ENTER + [click('hud:navigation:4'), save('menu'), click('system:game')]
        events += [click('option:check:'+str(i)) for i in (0, 1, 19, 6, 7, 8, 9, 12, 13, 14, 10)]
        events += [save('name')] + point(488, 390) + [click('party-yes'), save('choice')]
        events += point(391, 92) + point(349, 126) + point(305, 145)
        events += drag((340, 193), (267, 193)) + point(267, 211) + point(398, 397) + point(268, 381)
        events += [save('preview'), tap('Escape'), save('prompt'), click('party-yes'), save('saved')]
        events += RETURN
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertTrue(options(cp['menu'])['menu'])
        self.assertEqual(options(cp['name'])['prompt'], 21226)
        self.assertEqual(options(cp['choice'])['draft']['game'][10:12], [1, 0])
        self.assertIn('town-player-rank', cp['choice']['control_names'])
        expected = [0, 1, 1, 2, 0, 30, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 0, 7]
        self.assertEqual(options(cp['preview'])['draft']['game'], expected)
        self.assertEqual(len(cp['preview']['game_ui']['hud']['skill_slots']), 6)
        self.assertIn({'Volume': dict(effects=0, music=30)}, cp['preview']['audio']['commands'])
        self.assertEqual(options(cp['prompt'])['prompt'], 21265)
        self.assertEqual(options(cp['saved'])['current']['game'], expected)
        self.assertEqual(result['flow']['page'], 'select')
        config = (self.root/'DNF.cfg').read_text('utf-16')
        self.assertIn('MUSIC VOLUME=30', config)
        self.assertIn('VERTICAL SYNCHRONIZATION OFF=0', config)
        self.stop()
        self.start()
        user = self.peer()
        user.roster()
        self.assertEqual(user.options, struct.pack('<22I', 84, *expected) + self.defaults[88:])

    def test_hud_scale(self):
        """桌面快捷栏拖动预览、关闭确认和直接保存只更新本机段。"""
        config = self.root / 'DNF.cfg'
        config.write_text('[LOCAL WINDOW]\nX=-120\nY=40\nHUD PERCENT=256\n'
                          '[ID other]\nHUD PERCENT=74\n', encoding='utf-16')
        events = ENTER + [tap('KeyO'), save('opened')]
        events += drag((322, 428), (249, 428))
        events += [save('preview'), MENU, save('prompt'), click('party-no'), save('back')]
        events += point(347, 428) + [click('option:save'), save('applied')] + RETURN
        report, _ = self.ui(events)
        cp = report['checkpoints']
        self.assertIn('option:hud-scale', cp['opened']['control_names'])
        labels = dict(zip(cp['opened']['control_names'], cp['opened']['ui']['states']))
        self.assertEqual(labels['option:hud-scale-label']['text'], 'hud UI')
        self.assertEqual(labels['option:hud-scale-value']['text'], '100%')
        self.assertEqual(options(cp['opened'])['hud_scale'], dict(current=100, draft=100))
        self.assertEqual(options(cp['preview'])['hud_scale'], dict(current=100, draft=50))
        self.assertEqual(options(cp['prompt'])['prompt'], 21265)
        self.assertEqual(options(cp['back'])['hud_scale'], dict(current=100, draft=50))
        self.assertEqual(options(cp['applied'])['hud_scale'], dict(current=125, draft=125))
        self.assertEqual(options(cp['opened'])['current'], options(cp['applied'])['current'])
        text = config.read_text('utf-16')
        self.assertIn('[LOCAL WINDOW]\nX=-120\nY=40\nHUD PERCENT=125', text)
        self.assertIn('[ID other]\nHUD PERCENT=74', text)
        events = ENTER + [save('restored'), tap('KeyO')] + point(272, 428)
        events += [click('game-window:option:close'), click('party-yes'), save('confirmed')]
        report, _ = self.ui(events, 'restored')
        cp = report['checkpoints']
        self.assertEqual(options(cp['restored'])['hud_scale'], dict(current=125, draft=125))
        self.assertEqual(options(cp['confirmed'])['hud_scale'], dict(current=50, draft=50))
        self.assertIn('HUD PERCENT=50', config.read_text('utf-16'))

    def test_hud_input_scaled(self):
        """宽屏下调节比例后，按实际槽中心操作上下两排并检查导航按钮。"""
        from test_skill_quickslot import bar

        events = ENTER.copy()
        for scale in (50, 125, 100):
            events += [tap('KeyO')] + point(272 + scale - 50, 428) + [click('option:save')]
            events += right(*project(420, 451, scale)) + [save('sealed'+str(scale))]
            events += right(*project(420, 451, scale))
            events += drag(project(420, 451, scale), project(390, 415, scale))
            events += [save('upper'+str(scale))]
            events += drag(project(390, 415, scale), project(420, 451, scale))
            events += point(*project(323, 457, scale)) + [save('contents'+str(scale))]
            events += point(*project(356, 457, scale)) + [save('menu'+str(scale))]
            events += point(*project(319, 281, scale)) + [save('game'+str(scale)), MENU]
        with patch.dict(os.environ, DNF_WIDE_DESKTOP='1'):
            report, _ = self.ui(events)
        for scale in (50, 125, 100):
            cp = report['checkpoints']
            self.assertEqual(sealed(cp['sealed'+str(scale)]), {46}, scale)
            self.assertEqual(bar(cp['upper'+str(scale)])[216], 46, scale)
            self.assertEqual(options(cp['contents'+str(scale)])['menu'], 'Contents', scale)
            self.assertEqual(options(cp['menu'+str(scale)])['menu'], 'System', scale)
            self.assertEqual(options(cp['game'+str(scale)])['page'], 'Game', scale)
            self.assertEqual(options(cp['menu'+str(scale)])['hud_scale']['current'], scale)

    def test_hud_status_scaled(self):
        """让经验药和虚弱同时生效，核对增益、疲劳和虚弱按钮的实际悬停与点击。"""
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('UPDATE character_progress SET stamina=19')
            db.execute('INSERT INTO character_timed_items(character_id,item_id,kind,group_id,expires_at) '
                       'SELECT character_id,7559,1,?,unixepoch()+600 FROM characters', ((1 << 32) | 99,))
        events = ENTER.copy()
        for scale in (50, 100, 125):
            events += [tap('KeyO')] + point(272 + scale - 50, 428) + [click('option:save')]
            for name, x, y in [('buff', 96, 421), ('fatigue', 320, 441), ('weak', 281, 421)]:
                events += [pointer(*project(x, y, scale)), save(name+str(scale))]
            events += [dict(type='mouse', down=True), dict(type='mouse', down=False),
                       save('clicked'+str(scale)), click('stamina:no')]
        with patch.dict(os.environ, DNF_WIDE_DESKTOP='1'):
            cp = self.ui(events)[0]['checkpoints']
        for scale in (50, 100, 125):
            for name, owner in [('buff', 'status:0:1'), ('fatigue', 'fatigue'), ('weak', 'stamina')]:
                frame = cp[name+str(scale)]
                help_text = frame['ui']['help']
                self.assertEqual(frame['control_names'][help_text['control']], 'hud:'+owner)
                if name == 'buff':
                    x, y = project(85, 410, scale)
                    self.assertEqual(help_text['rect'][:2], [x+10, y-10])
            self.assertIn('stamina:yes', cp['clicked'+str(scale)]['control_names'])

    def test_hud_drag_pixels(self):
        """在同一指针位置比较拖动前后的图像，验证技能本体的宽高而非仅检查槽位。"""
        from test_ui_runtime import png

        def snapshot(name):
            """按相同逻辑时刻导出鼠标与拖动图标。"""
            return dict(save(name), screenshot=str(self.root/(name+'.png')))

        x, y = 175, 354
        events = ENTER.copy()
        for scale in (50, 100, 125):
            events += [tap('KeyO')] + point(272 + scale - 50, 428) + [click('option:save')]
            events += [pointer(x, y), snapshot('idle'+str(scale))]
            slot = project(422, 455, scale)
            events += drag(slot, slot, [pointer(x, y), snapshot('drag'+str(scale))])
        with patch.dict(os.environ, DNF_WIDE_DESKTOP='1'):
            self.ui(events)
        for scale in (50, 100, 125):
            w, _, idle = png(self.root/f'idle{scale}.png')
            moving = png(self.root/f'drag{scale}.png')[2]
            cx = x + (w-640)//2
            # 指针自身在按下时也会换帧，去掉右下象限，只比较图标无指针遮挡的三边。
            different = [(dx, dy) for dy in range(-22, 22) for dx in range(-22, 22)
                         if (dx < 0 or dy < 0)
                         and idle[y+dy][(cx+dx)*3:(cx+dx+1)*3] != moving[y+dy][(cx+dx)*3:(cx+dx+1)*3]]
            bounds = [(min(axis), max(axis)+1) for axis in zip(*different)]
            size = 28*scale//100
            self.assertEqual(bounds, [(-size//2, size//2)]*2, scale)

    def test_name_shortcut_override(self):
        """3601 由覆盖表提供模板，设置窗口显示重绑后的按键。"""
        user = self.peer()
        user.roster()
        keys = bytearray(user.options[88:])
        struct.pack_into('<H', keys, 4 + 2*40, 88)
        user.send(211, bytes(keys))
        user.roster()
        self.assertEqual(user.options[88:], keys)
        user.close()
        report, _ = self.ui(ENTER + [click('hud:navigation:4'), click('system:game'),
                                     click('option:check:10'), save('nickname')])
        point = report['checkpoints']['nickname']
        lines = [s['text'] for k, s in zip(point['control_names'], point['ui']['states'])
                 if k.startswith('option:name:3601:')]
        self.assertIn('〈F8〉', ''.join(lines))

    def test_game_window_input(self):
        """设置页内不穿透，页外可以移动、封印技能和操作物品栏，确认框独占输入。"""
        from test_town_move import mark
        inventory = 'game-window:inventory:close'
        events = ENTER + [tap('KeyI'), tap('KeyO'), save('opened')]
        events += right(310, 300) + [save('inside'), click(inventory), save('outside')]
        events += right(490, 324) + [save('map'), dict(type='tick', milliseconds=100), save('walk')]
        events += right(420, 451) + [save('skill'), click('option:check:19'), MENU]
        events += right(420, 451) + [save('confirm'), click('party-no'), save('cancel')]
        events += [click('hud:navigation:4'), click('system:game'), save('again'),
                   click('hud:navigation:4'), click('system:keyboard'), save('switch'),
                   click('party-yes'), save('keyboard')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertIn(inventory, cp['opened']['control_names'])
        index = cp['opened']['control_names'].index('option:check:19')
        self.assertTrue(cp['opened']['ui']['parameters'][index]['parameters']['checked'])
        self.assertIsNone(mark(cp['inside']))
        self.assertNotIn(inventory, cp['outside']['control_names'])
        self.assertIsNotNone(mark(cp['map']))
        self.assertNotEqual(cp['map']['town']['player']['axes'], cp['walk']['town']['player']['axes'])
        self.assertEqual(options(cp['skill'])['page'], 'Game')
        self.assertEqual(sealed(cp['skill']), {46})
        self.assertEqual(options(cp['confirm'])['prompt'], 21265)
        self.assertEqual(sealed(cp['confirm']), {46})
        self.assertEqual(options(cp['cancel'])['current']['game'][19], 1)
        self.assertEqual(options(cp['again'])['draft']['game'][19], 0)
        self.assertEqual(options(cp['switch'])['prompt'], 21265)
        self.assertEqual(options(cp['keyboard'])['page'], 'Keyboard')
        self.assertEqual(options(cp['keyboard'])['current']['game'][19], 0)

    def test_keyboard_window_input(self):
        """点击设置页以外的窗口取消改键捕获，普通点击和快捷键仍交给各自窗口。"""
        inventory = 'game-window:inventory:close'
        events = ENTER + KEYS + [tap('KeyI'), save('both'), click('option:key:3'), save('capture'),
                                 click(inventory), save('outside'), key('KeyI', True), key('KeyI', False),
                                 save('reopen'), click('option:key:4')]
        events += right(420, 451) + [save('bar'), click('option:cancel'), save('closed')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertIn(inventory, cp['both']['control_names'])
        self.assertEqual(options(cp['capture'])['capture'], 3)
        self.assertNotIn(inventory, cp['outside']['control_names'])
        self.assertIsNone(options(cp['outside'])['capture'])
        self.assertEqual(options(cp['reopen'])['page'], 'Keyboard')
        self.assertEqual(options(cp['reopen'])['draft'], options(cp['both'])['draft'])
        self.assertIn(inventory, cp['reopen']['control_names'])
        self.assertIsNone(options(cp['bar'])['capture'])
        self.assertEqual(sealed(cp['bar']), {46})
        self.assertIsNone(options(cp['closed'])['page'])
        self.assertIn(inventory, cp['closed']['control_names'])

    def test_keyboard(self):
        """键位冲突、跨组、拒绝、保存、重连、方向键、窗口和说明键。"""
        events = ENTER + KEYS + [save('base'), click('option:key:8'), key('Pause', True), save('pause'),
                                  key('KeyB', True), key('KeyB', False), save('next')]
        events += [click('option:save'), click('party-no'), save('no'), click('option:cancel')]
        events += KEYS + [click('option:key:3'), key('KeyB', True), key('KeyB', False)] + wheel(-1)
        events += [click('option:key:11'), tap('KeyJ'), click('option:key:18'), tap('F8'), save('editing')]
        events += [click('option:save'), save('prompt'), tap('Enter'), save('saved'), tap('KeyI'), save('old'),
                   tap('KeyJ'), save('new'), MENU] + RETURN
        r, _ = self.ui(events)
        cp = r['checkpoints']
        before = options(cp['base'])['current']['keys']
        self.assertEqual(before[26:32], [71, 77, 59, 72, 74, 79])
        self.assertEqual((before[18], before[41]), (86, 87))
        self.assertEqual(options(cp['pause'])['capture'], 8)
        self.assertEqual((options(cp['next'])['capture'], options(cp['next'])['group']), (9, 1))
        self.assertEqual(options(cp['no'])['draft']['keys'], before)
        self.assertEqual(options(cp['editing'])['current']['keys'], before)
        self.assertEqual(options(cp['prompt'])['prompt'], 20012)
        saved = options(cp['saved'])['current']['keys']
        self.assertEqual((saved[3], saved[11], saved[18], saved[58], saved[62]), (56, 64, 88, 134, 134))
        self.assertNotIn('game-window:inventory:close', cp['old']['control_names'])
        self.assertIn('game-window:inventory:close', cp['new']['control_names'])
        self.assertEqual(next(self.root.glob('*.keyset')).read_text('ascii'), ''.join(f'{k:03}' for k in saved))
        self.stop()
        self.start()
        r, _ = self.ui(ENTER + [save('start'), key('ArrowRight', True), dict(type='tick', milliseconds=120),
                             key('ArrowRight', False), save('blocked'), key('KeyB', True),
                             dict(type='tick', milliseconds=120), key('KeyB', False), save('moved')]
                       + KEYS + [click('option:reset'), click('option:cancel'), save('reset')] + RETURN, 'restore')
        cp = r['checkpoints']
        self.assertEqual(options(cp['start'])['current']['keys'], saved)
        self.assertEqual(cp['start']['town']['player']['axes'], cp['blocked']['town']['player']['axes'])
        self.assertNotEqual(cp['blocked']['town']['player']['axes'], cp['moved']['town']['player']['axes'])
        self.assertEqual(options(cp['reset'])['current']['keys'], before)
        user = self.peer()
        user.roster()
        self.assertEqual(user.options, self.defaults)

    def test_groups(self):
        """所有九组可滚动，改键时角色静止，取消、失焦和扩展栏保护不泄漏编辑。"""
        groups = [0, 9, 20, 26, 32, 38, 44, 49, 61, 65]
        events = ENTER + KEYS + [save('0')]
        for i in range(1, 9):
            events += wheel(-1) + [save(str(i))]
        events += [click('option:key:64'), key('ArrowRight', True), dict(type='tick', milliseconds=250),
                   key('ArrowRight', False), save('last'), click('option:key:62'),
                   dict(type='window_focus', value=False), save('focus'), dict(type='window_focus', value=True),
                   click('option:cancel'), save('cancel')]
        events += drag((420, 451), (390, 415)) + [tap('KeyO'), click('option:check:14'), save('occupied'),
                 click('dialog-ok'), click('option:save'), tap('Tab'), save('tab'),
                 tap('Period'), save('hidden'), tap('．'), save('wide'), tap('。'), save('cn'),
                 tap('.'), save('ascii')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for i, (a, b) in enumerate(zip(groups, groups[1:])):
            state = cp[str(i)]
            self.assertEqual(options(state)['group'], i)
            self.assertEqual([k for k in state['control_names'] if k.startswith('option:key:')],
                             [f'option:key:{n}' for n in range(a, b)])
        self.assertIsNone(options(cp['last'])['capture'])
        self.assertIsNone(options(cp['focus'])['capture'])
        self.assertEqual(cp['last']['town']['player']['axes'], cp['0']['town']['player']['axes'])
        self.assertEqual(options(cp['cancel'])['current'], options(cp['0'])['current'])
        self.assertEqual(options(cp['occupied'])['prompt'], 21266)
        self.assertEqual(options(cp['0'])['current']['keys'][39], 28)
        labels = dict(zip(cp['5']['control_names'], cp['5']['ui']['states']))
        self.assertEqual(labels['option:label:39']['text'], '.')
        for name in ('hidden', 'cn'):
            self.assertNotIn('hud:background', cp[name]['control_names'])
        for name in ('tab', 'wide', 'ascii'):
            self.assertIn('hud:background', cp[name]['control_names'])
        self.assertEqual(len(result['game_ui']['hud']['skill_slots']), 12)

    def test_wire(self):
        """独立发送两段原始设置，不依赖客户端编码；畸形键号不得覆盖已保存值。"""
        user = self.peer()
        user.roster()
        game = bytearray(user.options[:88])
        keys = bytearray(user.options[88:])
        struct.pack_into('<I', game, 4 + 4*4, 49)
        struct.pack_into('<H', keys, 4 + 2*20, 88)
        user.send(210, bytes(game))
        user.send(211, bytes(keys))
        user.roster()
        self.assertEqual(user.options, game+keys)
        user.send(211, keys[:4] + b'\xff\xff' + keys[6:])
        with self.assertRaises((OSError, EOFError, AssertionError)):
            user.receive()
        user.close()
        other = self.peer()
        other.roster()
        self.assertEqual(other.options, game+keys)


    def test_window_shortcuts(self):
        """通过物理键打开两个设置页，切换已开放的窗口，未确认的换键必须撤销。"""
        events = ENTER + KEYS + wheel(-7) + [
            click('option:key:60'), key('F11', True), key('F11', False),
            click('option:save'), click('party-yes'),
            key('F11', True), key('F11', False), save('keyboard'),
            click('option:key:0'), key('F10', True), key('F10', False),
            click('option:cancel'), save('cancel'),
            key('KeyO', True), key('KeyO', False), save('game'),
            click('game-window:option:close'), key('KeyU', True), key('KeyU', False), save('avatar'),
            MENU, key('KeyM', True), key('KeyM', False), save('personal')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        self.assertEqual(options(cp['keyboard'])['page'], 'Keyboard')
        self.assertEqual(options(cp['keyboard'])['current']['keys'][60], 91)
        self.assertEqual(options(cp['cancel'])['draft']['keys'][0], 2)
        self.assertEqual(options(cp['game'])['page'], 'Game')
        self.assertIn('game-window:inventory:close', cp['avatar']['control_names'])
        self.assertIn('game-window:personal:close', cp['personal']['control_names'])

    def test_dungeon_key(self):
        """从城镇改扩展技能键，地下城确认框内禁止施放，返回普通设置页后仅新按键有效。"""
        from test_dungeon_session import gate_events
        events = gate_events()
        events[3:3] = (drag((420, 452), (389, 416)) + KEYS + wheel(-3) +
                       [click('option:key:26'), key('F9', True), key('F9', False), click('option:save'), tap('Enter')])
        events += [click('worldmap-start'), dict(type='wait_server'), dict(type='pointer_leave'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=32),
                   tap('KeyO'), click('option:check:0'), MENU,
                   key('F9', True), key('F9', False), save('modal'), click('party-no'),
                   key('KeyQ', True), key('KeyQ', False), save('old'),
                   key('F9', True), dict(type='tick', milliseconds=150), save('cast'), key('F9', False)]
        result, _ = self.ui(events)
        self.assertEqual(options(result['checkpoints']['modal'])['prompt'], 21265)
        self.assertEqual(options(result['checkpoints']['cast'])['page'], 'Game')
        for name, state in result['checkpoints'].items():
            row = next(row for row in state['game_ui']['hud']['skill_slots'] if row['slot']==216)
            self.assertEqual(row['key'], 89)
            self.assertEqual(row['icon']['remaining_ms'] > 0, name=='cast', name)



class OptionResources(unittest.TestCase):
    """用独立解码和 Rust 只读工具核对窗口实际引用的 IMG。"""

    def test_packed_images(self):
        """精简包只保留五份 IMG，目录、名称、顺序和正文均与 Citris-60 对照。"""
        import json
        import subprocess
        from reference_npk import filename_key, read_index, sha256
        from version_manifest import load_sources

        output = characters.ROOT / 'dnf-client'
        client = load_sources()['client']
        key_data = filename_key(characters.ROOT/'raw-exe/DNF.exe')
        tool = characters.CLIENT.with_name('npk-tool' + characters.CLIENT.suffix)
        manifest = json.loads((output/'option-resources.json').read_bytes())
        needed = {'sprite/interface/'+name+'.img' for name in (
            'globalnavigation/systemmenu', 'newwindowui/newoptionwindow', 'option/option',
            'pvp_ranksmall', 'pvp_ranksmallglow')}
        actual = []
        for package in manifest['packages']:
            source, packed = client/package['source'], output/package['output']
            self.assertEqual(sha256(source), package['source_sha256'])
            self.assertEqual(sha256(packed), package['sha256'])
            with source.open('rb') as before, packed.open('rb') as after:
                entries = read_index(before, source.stat().st_size, key_data)
                selected = [e for e in entries if e['path'].lower() in needed]
                kept = read_index(after, packed.stat().st_size, key_data)
                rust = json.loads(subprocess.check_output([tool, 'list', packed]))
                for old, new, check in zip(selected, kept, rust, strict=True):
                    self.assertEqual((old['path'], new['path']), (check['path'], check['path']))
                    before.seek(old['offset'])
                    after.seek(new['offset'])
                    self.assertEqual(before.read(old['bytes']), after.read(new['bytes']))
                    actual.append(new['path'].lower())
        self.assertCountEqual(actual, needed)
