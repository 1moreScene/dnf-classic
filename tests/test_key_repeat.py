"""通过正式键盘设置、角色配置、房间输入快照与双客户端回放核对按键连发。"""
import unittest
import test_characters as chars
import test_pvp
from reference_skill_quickslot import QuickSlotMachine
from test_dungeon_session import gate_events
from test_options import ENTER, KEYS, RETURN, click, key, options, point, save, tap

OPEN = KEYS + [click('option:repeat')]
ENABLE = click('repeat:enabled')
SAVE = [click('repeat:save'), click('option:cancel')]
WAIT = dict(type='wait_server')


def choose(*keys):
    """按原内部键号选择当前页的复选框。"""
    return [click(f'repeat:check:{n}') for n in keys]


def tick(ms):
    """仅推进离屏场景时钟。"""
    return dict(type='tick', milliseconds=ms)


class KeyRepeat(unittest.TestCase):
    """每项使用独立账号库，客户端经 DNF_CONFIG_DIR 使用临时配置。"""
    setUp = chars.CharacterTests.setUp
    start = chars.CharacterTests.start
    stop = chars.CharacterTests.stop
    tearDown = chars.CharacterTests.tearDown
    peer = chars.CharacterTests.peer
    ui = chars.CharacterTests.ui
    play_clients = test_pvp.Pvp.play_clients
    close_clients = test_pvp.Pvp.close_clients

    def create(self, *names):
        """用真实建角命令准备同账号角色。"""
        peer = self.peer()
        peer.roster()
        for name in names:
            self.assertEqual(peer.create(name)[0], bytes([1]))
        peer.close()

    def test_character_settings(self):
        """三页共用草稿，提交不影响改键，关闭和取消不提交，换人重登各自保留。"""
        self.create('连发甲', '连发乙')
        events = ENTER + KEYS + [click('option:key:4'), tap('KeyB'), save('draft'),
            click('option:repeat'), ENABLE, *choose(78, 80), *point(320, 456), save('main'),
            click('repeat:tab:1'), *choose(81, 2), save('special'),
            click('repeat:tab:2'), *choose(42), save('number'),
            click('repeat:save'), save('saved'), click('option:repeat'), click('repeat:reset'),
            click('repeat:cancel'), click('option:repeat'), ENABLE, tap('Escape'),
            click('option:repeat'), click('repeat:reset'), click('repeat:close'),
            save('cancelled'), click('option:cancel')]
        events += RETURN + [tap('ArrowRight'), tap('Enter'), WAIT, save('other')]
        events += OPEN + [ENABLE, *choose(71)] + SAVE + [save('second')]
        events += RETURN + [tap('ArrowLeft'), tap('Enter'), WAIT, save('back')]
        events += OPEN + [ENABLE] + SAVE
        result, _ = self.ui(events)
        cp = result['checkpoints']
        all_keys = []
        for page, size in [('main', 52), ('special', 30), ('number', 14)]:
            names = cp[page]['control_names']
            codes = [int(name.split(':')[-1]) for name in names
                     if name.startswith('repeat:check:') and not name.endswith(':label')]
            self.assertEqual(len(codes), size)
            self.assertNotIn('option:save', names)
            self.assertFalse(any(state.get('text') == '连发键' for state in cp[page]['ui']['states']))
            all_keys.extend(codes)
        self.assertEqual(len(set(all_keys)), 96)
        self.assertEqual(options(cp['draft'])['draft'], options(cp['saved'])['draft'])
        self.assertIsNone(options(cp['saved'])['capture'])
        first = dict(enabled=True, keys=[2, 42, 78, 80, 81])
        for name in ('saved', 'cancelled', 'back'):
            self.assertEqual(options(cp[name])['repeat'], first, name)
        self.assertEqual(options(cp['other'])['repeat'], dict(enabled=False, keys=[]))
        self.assertEqual(options(cp['second'])['repeat'], dict(enabled=True, keys=[71]))
        self.assertEqual(options(result)['current'], options(cp['draft'])['current'])
        cfg = (self.root/'DNF.cfg').read_text('utf-16')
        self.assertEqual(cfg.count('LOCAL KEY REPEAT='), 2)
        self.assertFalse(list(self.root.glob('*.keyset')))
        loaded, _ = self.ui(ENTER + [save('loaded')] + OPEN + [click('repeat:reset')] + SAVE, 'reloaded')
        self.assertEqual(options(loaded['checkpoints']['loaded'])['repeat'], dict(first, enabled=False))
        self.assertEqual(options(loaded)['repeat'], dict(enabled=False, keys=[]))

    def test_dungeon(self):
        """检查 X、Q 同时连发，未选 C 保持按住，真实松键、聊天和失焦均停止。"""
        self.create('连发验证')
        events = gate_events()
        events[3:3] = OPEN + [ENABLE, *choose(78, 71)] + SAVE
        events += [click('worldmap-dungeon-0'), WAIT, tick(1000), WAIT, tick(2400), tick(16), WAIT,
                   key('KeyC', True), key('KeyX', True), key('KeyQ', True), save('start')]
        samples = ['24', '25', '49', '50', '75', '100']
        for name, ms in zip(samples, (24, 1, 24, 1, 25, 25), strict=True):
            events += [tick(ms), save(name)]
        events += [key('KeyX', False), tick(25), tick(25), save('one'),
                   dict(type='window_focus', value=False), dict(type='window_focus', value=True),
                   tick(25), tick(25), save('focus'), key('KeyQ', False), key('KeyC', False),
                   key('KeyX', True), tap('Enter'), tick(25), tick(25), save('typing'),
                   tap('Escape'), tick(25), tick(25), save('after'), key('KeyX', False)]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        keys = {name: frame['dungeon']['keyboard'] for name, frame in cp.items() if frame['dungeon']}
        for name, down in zip(['start', *samples], [True, True, False, False, True, False, True], strict=True):
            self.assertEqual(keys[name]['scan_codes'], [16, 45, 46] if down else [46], name)
        self.assertTrue(keys['50']['extended_pressed'][0])
        self.assertEqual(keys['one']['scan_codes'], [16, 46])
        for name in ('focus', 'typing', 'after'):
            self.assertEqual(keys[name]['scan_codes'], [], name)

    def test_attack_combo(self):
        """一次物理按下跨过鬼剑士三段普通攻击并重新起手，松开后自然收招。"""
        self.create('连发连击')
        events = gate_events()
        events[3:3] = OPEN + [ENABLE, *choose(78)] + SAVE
        events += [click('worldmap-dungeon-0'), WAIT, tick(1000), WAIT, tick(2400),
                   tick(16), WAIT, key('KeyX', True)]
        for i in range(14):
            events += [tick(25)] * 4 + [save(str(i))]
        events += [key('KeyX', False), tick(1100), save('released')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        motions = []
        for i in range(14):
            frame = cp[str(i)]['dungeon']
            if frame['state'] == 'NormalAttack' and (not motions or frame['motion'] != motions[-1]):
                motions.append(frame['motion'])
        self.assertEqual([m.rsplit('/', 1)[1] for m in motions[:4]],
                         ['attack1.ani', 'attack2.ani', 'attack3.ani', 'attack1.ani'])
        self.assertEqual(cp['released']['dungeon']['state'], 'Standing')

    def test_town_input(self):
        """物品栏快捷键沿用普通窗口流程，改键、模态窗口和放开时不重复操作。"""
        self.create('连发城镇')
        events = ENTER + OPEN + [ENABLE, *choose(63), key('KeyI', True), tick(60),
            key('KeyI', False), save('modal')] + SAVE
        events += [key('KeyI', True), save('down'), tick(25), tick(25), save('again'),
                   tick(25), tick(25), save('third'), key('KeyI', False), tick(100), save('released'),
                   tap('Escape')] + KEYS + [click('option:key:4'), key('KeyI', True), tick(25),
                   tick(25), save('capture'), key('KeyI', False)]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for name in ('modal', 'down', 'again', 'third', 'released', 'capture'):
            self.assertEqual('game-window:inventory:close' in cp[name]['control_names'],
                             name in ('down', 'third', 'released'), name)
        self.assertEqual(options(cp['capture'])['capture'], 5)

    def test_pvp_channel(self):
        """同一份角色配置在大厅和酒馆只消费一次物品栏按键，退回城镇才恢复连发。"""
        self.create('连发切换')
        events = ENTER + OPEN + [ENABLE, *choose(63)] + SAVE

        def wait(name):
            """等待频道切换完成并显示对应窗口。"""
            return dict(type='wait_status', control=name)

        def hold(name):
            """按一次 I 并保持到第二个按下沿，截取松键前的实际窗口。"""
            return [key('KeyI', True), save(name+'-down'), tick(25), tick(25),
                    save(name), key('KeyI', False)]

        events += [click('hud:navigation:2'), click('contents:pvp'), wait('game-window:pvp:channel:51'),
                   click('game-window:pvp:channel:51'), wait('pvp:create'), *hold('lobby'),
                   tap('Escape'), click('pvp:create'), click('pvp:confirm'), wait('pvp:map'),
                   *hold('room'), tap('Escape'), click('pvp:close'), wait('pvp:create'),
                   click('pvp:close'), WAIT, wait('hud:navigation:2'), *hold('town')]
        result, _ = self.ui(events)
        cp = result['checkpoints']
        for name in ('lobby', 'room', 'town'):
            self.assertEqual(cp[name]['flow']['channel']['number'], 1 if name == 'town' else 51)
            self.assertEqual(options(cp[name])['repeat'], dict(enabled=True, keys=[63]))
            self.assertIn('game-window:inventory:close', cp[name+'-down']['control_names'])
            self.assertEqual('game-window:inventory:close' in cp[name]['control_names'], name != 'town', name)

    def test_duel(self):
        """双方进入实际决斗战场，房主已勾选的 X 和 Q 保持物理长按，快捷键只产生首次按下沿。"""
        name = QuickSlotMachine().character_section('test', '比武甲', 0)
        flags = bytearray(110)
        flags[0] = flags[1+78] = flags[1+71] = 1
        flags.append(sum(flags) & 255)
        (self.root/'DNF.cfg').write_text(f'[{name}]\nLOCAL KEY REPEAT={flags.hex()}\n', encoding='utf-16')

        def exercise(tick_client, first, second):
            """以 25 毫秒为步长跟踪按下、保持和松开，另一端同步推进。"""
            for i in range(12):
                view = tick_client(0, ms=25, keys={'KeyX': True, 'KeyQ': True} if not i else {})
                tick_client(1, ms=25)
                self.assertTrue(view['pvp']['playing'])
                self.assertEqual(view['keyboard']['scan_codes'], [16, 45])
                self.assertEqual(view['keyboard']['extended_pressed'][0], i == 0)
            view = tick_client(0, ms=25, keys={'KeyX': False, 'KeyQ': False})
            self.assertEqual(view['keyboard']['scan_codes'], [])
        self.play_clients(False, exercise=exercise)
