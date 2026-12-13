"""用真实 ANI 和原动画机器码检查绑定游戏时钟后的公共场景接口。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from reference_ani import parse
from reference_pvf import Archive, fixture
from reference_animation_operations_exe import OriginalAnimationOperations
from test_character_motion_player import source_clip
from test_pvf import ROOT
from test_ani import pack, parameter, parameters, string

PROBE = Path(os.environ.get('SCENE_GAME_ANIMATION_PROBE', ROOT/'target/debug/examples'/('scene_game_animation_probe.exe' if os.name == 'nt' else 'scene_game_animation_probe')))


class SceneGameAnimationTests(unittest.TestCase):
    """期望值来自来源时间轴，资源释放用共享声明的实际持有数验证。"""
    @classmethod
    def setUpClass(cls):
        """从 CHR 独立读取实际移动 ANI，不把帧延迟或循环时长写入测试期待值。"""
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        text = archive.read('character/swordman/swordman.chr').decode('cp949')
        cls.path = 'character/swordman/' + re.search(r'\[move motion\]\s*`([^`]+)`', text, re.I)[1].lower()
        cls.raw = archive.read(cls.path)
        cls.clip = source_clip(cls.raw)
        cls.jump_path = 'character/swordman/' + re.search(r'\[jump motion\]\s*`([^`]+)`', text, re.I)[1].lower()
        cls.jump_frame_count = len(parse(archive.read(cls.jump_path))['frames'])

    def run_cases(self, cases):
        """调用真实场景的无窗口探针，崩溃和任意资源诊断均视为失败。"""
        result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), cwd=ROOT, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        return json.loads(result.stdout)

    def compare_original(self, operations, case=None, raw=None, check_events=False):
        """将实际场景操作映射为原公共动画操作，逐步渲染检查后比较帧和结束位。"""
        case = dict(path=self.path, game_clock=True, operations=operations) if case is None else case
        actual = self.run_cases([case])[0]['trace']
        raw = self.raw if raw is None else raw
        original_operations = [dict(kind='advance', now_ms=0)]
        positions = []
        now = 0
        for operation in operations:
            kind = operation['kind']
            if kind == 'advance':
                now += operation['milliseconds']
            elif kind == 'play':
                if operation['restart']:
                    original_operations.append(dict(kind='restart', now_ms=now))
                original_operations.append(dict(kind='pause', now_ms=now, paused=not operation['playing']))
            elif kind == 'seek':
                original_operations.append(dict(kind='seek_frame', now_ms=now, frame=operation['frame']))
            original_operations.append(dict(kind='advance', now_ms=now))
            positions.append(len(original_operations)-1)
        expected = OriginalAnimationOperations().replay_operations(dict(clip=source_clip(raw), speed=100, frame_times=[], operations=original_operations))['states']
        start = 1
        for operation, state, position in zip(operations, actual, positions):
            with self.subTest(operation=operation, position=position):
                self.assertEqual(state['animation']['frame'], expected[position]['frame'])
                self.assertEqual(state['animation']['finished'], expected[position]['finished'])
                if check_events:
                    frames = parse(raw)['frames']
                    events = []
                    for index in range(start, position+1):
                        for entered in expected[index]['entered']:
                            values = {item['code']:item['value'] for item in frames[entered]['parameters']}
                            if 23 in values:
                                events.append(dict(type='animation_flag', value=(values[23]['value']+32768)%65536-32768))
                            if 16 in values:
                                events.append(dict(type='sound', value=values[16]['value']['text']))
                        if expected[index]['finished'] and not expected[index-1]['finished']:
                            events.append(dict(type='animation_finished'))
                    self.assertEqual([event['kind'] for event in state['events']], events)
            start = position+1

    def test_pause_resume_and_restart_use_bound_game_timeline(self):
        """暂停跨越多个帧周期仍停留，恢复及暂停中重启均操作同一实例。"""
        self.compare_original([
            dict(kind='advance', milliseconds=110),
            dict(kind='play', playing=False, restart=False),
            dict(kind='advance', milliseconds=410),
            dict(kind='advance', milliseconds=250),
            dict(kind='play', playing=True, restart=False),
            dict(kind='advance', milliseconds=110),
            dict(kind='play', playing=False, restart=True),
            dict(kind='advance', milliseconds=130),
            dict(kind='play', playing=True, restart=False),
            dict(kind='advance', milliseconds=90),
        ])

    def test_seek_while_playing_and_paused_uses_bound_game_timeline(self):
        """定位不能在绘制时被旧游戏时钟覆盖，暂停时定位和恢复遵循原消费者。"""
        self.compare_original([
            dict(kind='advance', milliseconds=40),
            dict(kind='seek', frame=4),
            dict(kind='advance', milliseconds=25),
            dict(kind='play', playing=False, restart=False),
            dict(kind='seek', frame=2),
            dict(kind='advance', milliseconds=120),
            dict(kind='play', playing=True, restart=False),
            dict(kind='advance', milliseconds=90),
        ])

    def test_destroy_releases_bound_clip_and_playback(self):
        """销毁控件后共享游戏声明的引用必须回到绑定前，不能只停止绘制而仍占有实例。"""
        cases = [dict(path=self.path, game_clock=game, operations=[dict(kind='advance', milliseconds=120), dict(kind='destroy'), dict(kind='advance', milliseconds=250)]) for game in [False, True]]
        for case, result in zip(cases, self.run_cases(cases)):
            with self.subTest(game_clock=case['game_clock']):
                for state in result['trace'][1:]:
                    self.assertFalse(state['alive'])
                    self.assertIsNone(state['animation'])
                    self.assertEqual(state['clip_references'], result['baseline'])

    def test_frame_events_are_preserved_once_across_pause_seek_and_finish(self):
        """独立 ANI 夹具及原帧复制事件核对暂停/定位返回的进入帧，防止漏通知或下帧重复通知。"""
        frames = [parameters() + pack('h2i', -1, 0, 0) + parameters(parameter(12, pack('i', 100)), parameter(23, pack('i', flag)), parameter(16, string(f'sound/{flag}.wav'.encode()))) for flag in [101, 202, 303]]
        raw = pack('hh', 3, 0) + parameters() + b''.join(frames)
        operations = [dict(kind='advance', milliseconds=150), dict(kind='play', playing=False, restart=False), dict(kind='seek', frame=1), dict(kind='advance', milliseconds=120), dict(kind='play', playing=True, restart=False), dict(kind='seek', frame=2), dict(kind='advance', milliseconds=200), dict(kind='advance', milliseconds=200)]
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)/'events.pvf'
            path.write_bytes(fixture([('animation/events.ani', raw)], citris=True))
            case = dict(path='animation/events.ani', game_clock=True, pvf_path=str(path), operations=operations)
            self.compare_original(operations, case, raw, check_events=True)

    def test_text_loop_end_reaches_both_clocks_without_narrowing(self):
        """65536 截到短整数会变成零，两个时钟都应在 61 毫秒时回到第一帧。"""
        text = (b'[FRAME MAX] 3 [FRAME012] [LOOP START] [DELAY] 20 '
                b'[FRAME003] [DELAY] 40 [SET FLAG] 65539 [PLAY SOUND] `two` [LOOP END] 65536 '
                b'[FRAME004] [DELAY] 50')
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'text.pvf'
            path.write_bytes(fixture([('a.ani', text)], citris=True))
            operations = [dict(kind='advance', milliseconds=ms) for ms in (21, 40)]
            cases = [dict(path='a.ani', game_clock=game, visible=True, pvf_path=str(path), operations=operations)
                     for game in (False, True)]
            for game, result in zip((False, True), self.run_cases(cases)):
                with self.subTest(game_clock=game):
                    first, second = result['trace']
                    self.assertEqual([first['animation']['frame'], second['animation']['frame']], [1, 0])
                    self.assertEqual([e['kind'] for e in first['events']], [
                        dict(type='animation_flag', value=3), dict(type='sound', value='two')])

    def test_binary_zero_length_sound_does_not_erase_previous_sound(self):
        """ADC027 跳过零长度声明，保留已有声音，并按 C 字符串终止位置产生事件。"""
        frame = parameters() + pack('h2i', -1, 0, 0)
        delay = parameter(12, pack('i', 100))
        raw = (pack('hhh', 2, 0, 0) + frame + parameters(delay) + frame +
               parameters(parameter(16, string(b'first\0tail')), parameter(16, string(b'')), delay))
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'sounds.pvf'
            path.write_bytes(fixture([('a.ani', raw)], citris=True))
            case = dict(path='a.ani', game_clock=True, pvf_path=str(path),
                        operations=[dict(kind='advance', milliseconds=101)])
            events = self.run_cases([case])[0]['trace'][0]['events']
            self.assertEqual([e['kind'] for e in events], [dict(type='sound', value='first')])

    def test_binary_empty_image_path_has_no_sprite(self):
        """有编号但路径为空时，实际可见绘制仍应跳过 IMG 查找。"""
        frame = parameters() + pack('hh2i', 0, 12, 1, 2)
        raw = pack('hh', 1, 1) + string(b'') + parameters() + frame + parameters(parameter(12, pack('i', 20)))
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'empty-image.pvf'
            path.write_bytes(fixture([('a.ani', raw)], citris=True))
            case = dict(path='a.ani', game_clock=False, visible=True, pvf_path=str(path),
                        operations=[dict(kind='advance', milliseconds=10)])
            state = self.run_cases([case])[0]['trace'][0]
            self.assertEqual(state['animation']['frame'], 0)
            self.assertIsNone(state['error'])

    def test_external_frame_mismatch_is_diagnostic_and_preserves_owner(self):
        """用帧数更多的真实 Jump 同步 Move，失败必须保留原播放状态、资源引用及后续推进能力。"""
        self.assertGreater(self.jump_frame_count, len(self.clip['frames']))
        operations = [dict(kind='advance', milliseconds=110), dict(kind='sync', path=self.jump_path, frame=self.jump_frame_count-1, mirrored=False, scale=0.8), dict(kind='advance', milliseconds=110)]
        result = self.run_cases([dict(path=self.path, game_clock=True, operations=operations)])[0]
        before, rejected, after = result['trace']
        self.assertIsNotNone(rejected['error'])
        self.assertEqual(rejected['animation'], before['animation'])
        self.assertEqual(rejected['clip_references'], before['clip_references'])
        self.assertEqual(rejected['events'], [])
        self.assertNotEqual(after['animation']['frame'], before['animation']['frame'])

    def test_valid_external_sync_keeps_one_animation_owner(self):
        """有效外部帧交接仍按外部对象绘制，Scene.advance 不再自行推进该帧。"""
        operations = [dict(kind='advance', milliseconds=110), dict(kind='sync', path=self.path, frame=4, mirrored=True, scale=1.0), dict(kind='advance', milliseconds=250)]
        result = self.run_cases([dict(path=self.path, game_clock=True, operations=operations)])[0]
        before, synced, after = result['trace']
        self.assertIsNone(synced['error'])
        self.assertEqual(synced['animation']['frame'], 4)
        self.assertEqual(after['animation']['frame'], 4)
        self.assertEqual(synced['clip_references'], before['clip_references']-1)
