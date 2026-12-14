"""在隔离 x86 中执行城镇右键落点链，并用真实客户端、服务端及独立数据库核对移动。"""
from contextlib import closing
import json
import sqlite3
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW

import test_characters as characters
from reference_virtual_character_exe import OriginalVirtualCharacter
from reference_ani import parse
from reference_npk import filename_key, read_index, parse_img, resolve
from version_manifest import load_sources

ROOT = characters.ROOT
MARK = 'town-move-destination'
ENTER = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')]


class OriginalClick(OriginalVirtualCharacter):
    """复用原虚拟角色、保护值和真实 MAP 区域，不运行窗口、声卡或网络入口。"""

    def __init__(self):
        """补上场景和坐标修正的原虚表槽，成功路径停在调用声音函数前。"""
        super().__init__()
        for slot in (0x60, 0xbc, 0x1bc, 0x1f0):
            self.write_i(self.actor_table + slot, self.read_i(0xd0a8c4 + slot))
        self.cpu.hook_add(UC_HOOK_CODE, self.before_sound, begin=0x953f11, end=0x953f11)

    def before_sound(self, cpu, address, size, data):
        """在场景对象和声音系统边界停止执行，保留目标、方向和速度。"""
        cpu.emu_stop()

    def release(self, town, point):
        """从地图命中且模式为一的分支执行坐标变换、搜索、本人判断及首次追赶。"""
        self.setup(town['player'])
        self.map(town['map'])
        self.write_i(0x10dc138, self.actor)
        self.write_i(0x108c6bc, self.owner)
        self.write_i(self.owner + 0x2c, self.owner + 0x100)
        self.write_i(0x1091f94, 0)
        for axis in range(2):
            self.write_i(0x12907c4 + 4 * axis, point[axis])
            self.write_i(0x20b227c + 4 * axis, town['camera'][axis])
        self.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200dc00)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x953e41, 0x953ffb, count=2000000)
        end = self.cpu.reg_read(UC_X86_REG_EIP)
        assert end in (0x953f11, 0x953ffb)
        assert (self.read_i(0x1091f94) & 0xff) == int(end == 0x953f11)
        return self.state() if end == 0x953f11 else None


def click(x, y):
    """通过通用指针及右键按下、释放入口分派。"""
    return [dict(type='pointer', x=x, y=y), dict(type='right_mouse', down=True),
            dict(type='right_mouse', down=False)]


def tick(ms):
    """推进用户会话、物理和动画共用的时钟。"""
    return dict(type='tick', milliseconds=ms)


def shot(name):
    """记录当前真实角色、场景与音频队列。"""
    return dict(type='checkpoint', name=name)


def mark(state):
    """按控件名称取得落点实例，重建后不依赖旧序号。"""
    return dict(zip(state['control_names'], state['ui']['states'])).get(MARK)


def sounds(state):
    """只计入界面组实际交付的移动音效。"""
    return state['audio']['commands'].count(dict(Play=dict(tag='CLICK_MOVE', group='Interface', x=None)))


class TownMove(unittest.TestCase):
    """独立测试账号和临时 SQLite，使用正式的城镇输入、移动及位置提交链。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def play(self, events):
        """创建角色并在进入房间完成后开始回放。"""
        peer = self.peer()
        peer.roster()
        peer.create('右键行走')
        peer.close()
        report, _ = self.ui(ENTER + [shot('entry')] + events, 'town-move')
        return report['checkpoints']

    def test_release_camera_stop_and_sync(self):
        """对照原斜向速度，检验镜头移动后仍走到同一世界坐标，音画单次播放和停步落库。"""
        states = self.play(click(330, 354)[:2] + [tick(100), dict(shot('held'), screenshot=str(self.root/'held.png')),
            dict(type='pointer', x=490, y=324), dict(type='right_mouse', down=False), shot('release'),
            dict(type='pointer_leave'), dict(shot('mark'), screenshot=str(self.root/'mark.png')),
            tick(100), shot('walking'), tick(200), shot('straight'), tick(180), shot('hidden'),
            tick(300), tick(1), shot('arrived'), tick(300), shot('rest'),
            dict(type='key', key='Escape'), dict(type='wait_server')])
        initial = states['entry']['town']
        self.assertEqual(states['held']['town']['player'], initial['player'])
        self.assertIsNone(mark(states['held']))
        expected = OriginalClick().release(initial, [490, 324])
        actual = states['release']['town']['player']
        self.assertEqual(actual['target'], expected['target'])
        self.assertEqual(actual['directions'], expected['directions'])
        self.assertEqual(list(struct.unpack('<2I', struct.pack('<2f', *(a['velocity'] for a in actual['axes'])))),
                         expected['velocity_bits'])
        self.assertEqual(mark(states['release'])['position'], [490, 324])
        self.check_pixels([490, 324])
        self.assertEqual(mark(states['walking'])['animation']['frame'], 1)
        camera = states['walking']['town']['camera']
        self.assertGreater(camera[0], initial['camera'][0])
        self.assertEqual(mark(states['walking'])['position'], [actual['target'][0] - camera[0], 324])
        self.assertEqual(states['straight']['town']['player']['directions'], ['Right', 'Stopped'])
        self.assertIsNone(mark(states['hidden']))
        self.assertEqual(sounds(states['rest']), 1)
        for name in ('arrived', 'rest'):
            town = states[name]['town']
            self.assertEqual(town['player']['previous_position'], expected['target'])
            self.assertEqual([a['velocity'] for a in town['player']['axes']], [0, 0])
            self.assertFalse(town['motion']['moving'])
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT x,y,direction FROM character_area').fetchone(),
                             (*expected['target'], 5))

    def check_pixels(self, point):
        """用独立解码器把第一帧叠在同一时刻的背景上，核对落点范围的实际像素。"""
        reference = characters.Reference()
        clip = parse(reference.pvf.read('common/etc/animation/movedestinationmark.ani'))
        frame = clip['frames'][0]
        image = clip['image_paths'][frame['image_path_index']]['text']
        package, = json.loads((ROOT/'dnf-client/town-move-resources.json').read_bytes())['packages']
        path = ROOT/'dnf-client'/package['output']
        with path.open('rb') as stream:
            entry, = read_index(stream, path.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
            stream.seek(entry['offset'])
            raw = stream.read(entry['bytes'])
        img = parse_img(raw)
        reference.images[entry['path'].lower()] = raw, img
        reference.canvas = bytearray(b''.join(characters.png(self.root/'held.png')[2]))
        origin = [a+b for a, b in zip(point, frame['image_position'])]
        _, pixels = resolve(img, frame['image_frame'])
        rect = [*origin, pixels['canvas_width'], pixels['canvas_height']]
        before = characters.region(reference.canvas, rect)
        effect = next(p['value']['value']['mode'] for p in frame['parameters'] if p['code'] == 11)
        reference.sprite(image, frame['image_frame'], origin, effect)
        expected = characters.region(reference.canvas, rect)
        self.assertNotEqual(expected, before)
        self.assertEqual(characters.region(b''.join(characters.png(self.root/'mark.png')[2]), rect), expected)

    def test_public_area_gate(self):
        """在艾尔文防线先离开门，再右键走回房间，验证换图没有继承追赶或旧动画。"""
        states = self.play([dict(type='key_state', key='ArrowDown', down=True), tick(630),
                            dict(type='key_state', key='ArrowDown', down=False), dict(type='wait_server'),
                            shot('street')] + click(370, 350) + [tick(550), tick(1), shot('away')]
                           + click(370, 278) + [tick(440), dict(type='wait_server'), shot('room'),
                                                tick(1000), shot('later')])
        self.assertEqual(states['street']['town']['entry']['area'], 0)
        self.assertEqual(states['away']['town']['player']['previous_position'], [785, 230])
        self.assertEqual(states['room']['town']['entry']['area'], 1)
        self.assertIsNone(mark(states['room']))
        self.assertEqual(states['later']['town']['player'], states['room']['town']['player'])

    def test_correction_retarget_and_keyboard(self):
        """无落点时不覆盖旧目标，再次有效点击重启标记，反向按键接管后松开不再追赶。"""
        states = self.play(click(590, 354) + [tick(100), shot('before')] + click(20, 20)
                           + [shot('miss')] + click(300, 255) + [shot('corrected'), tick(60),
            dict(type='key_state', key='ArrowRight', down=True), tick(50), shot('key'),
            dict(type='key_state', key='ArrowRight', down=False), tick(1), shot('stop'),
            tick(600), shot('later')])
        native = OriginalClick()
        before = states['before']['town']
        self.assertIsNone(native.release(before, [20, 20]))
        self.assertEqual(states['miss']['town']['player'], before['player'])
        self.assertEqual(mark(states['miss']), mark(states['before']))
        self.assertEqual(sounds(states['miss']), 1)
        target = native.release(before, [300, 255])['target']
        self.assertEqual(states['corrected']['town']['player']['target'], target)
        self.assertEqual(mark(states['corrected'])['position'], [300, 285])
        self.assertEqual(mark(states['corrected'])['animation']['frame'], 0)
        self.assertEqual(sounds(states['later']), 2)
        self.assertEqual(states['key']['town']['player']['directions'], ['Right', 'Stopped'])
        self.assertEqual(states['later']['town']['player']['axes'], states['stop']['town']['player']['axes'])
        self.assertFalse(states['later']['town']['motion']['moving'])

    def test_input_ownership_and_focus(self):
        """窗口、快捷栏、HUD 和编辑框不向地图穿透，失焦后旧目标不重新生效。"""
        states = self.play(click(356, 425) + click(510, 411)
                           + [dict(type='key', key='I')] + click(500, 330)
                           + [dict(type='key', key='I'), dict(type='key', key='Enter')]
                           + click(500, 330) + [dict(type='key', key='Escape'), tick(200), shot('blocked')]
                           + click(500, 330) + [tick(100), shot('started'), dict(type='window_focus', value=False),
                              tick(1), shot('lost'), dict(type='window_focus', value=True), tick(500), shot('back')])
        self.assertEqual(sounds(states['blocked']), 0)
        self.assertEqual(states['entry']['town']['player'], states['blocked']['town']['player'])
        self.assertTrue(states['started']['town']['motion']['moving'])
        self.assertEqual(states['lost']['town']['player']['axes'], states['back']['town']['player']['axes'])
        self.assertEqual(sounds(states['back']), 1)


class MoveResources(unittest.TestCase):
    """独立 Python 读取正文并与 Rust 只读工具核对所选目录。"""

    def test_selected_image(self):
        """新包只有引用的落点图，IMG 正文与本地来源逐字节相同。"""
        output = ROOT / 'dnf-client'
        package, = json.loads((output / 'town-move-resources.json').read_bytes())['packages']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')

        def bodies(path):
            """从目录的绝对偏移读取每个 IMG。"""
            with path.open('rb') as stream:
                for entry in read_index(stream, path.stat().st_size, key):
                    stream.seek(entry['offset'])
                    yield entry['path'].lower(), stream.read(entry['bytes'])

        packed = output / package['output']
        before = dict(bodies(load_sources()['client'] / package['source']))
        after = dict(bodies(packed))
        self.assertEqual(list(after), ['sprite/common/etc/movedestinationmark.img'])
        self.assertGreater(len(before), len(after))
        self.assertEqual(after, {name: before[name] for name in after})
        tool = characters.CLIENT.with_name('npk-tool' + characters.CLIENT.suffix)
        self.assertEqual([e['path'].lower() for e in json.loads(subprocess.check_output([tool, 'list', packed]))],
                         list(after))
