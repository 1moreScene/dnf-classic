"""实际客户端输入到角色对象、地图物理和装备绘制的整段回放；不操作桌面。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from test_ui_runtime import png
from viewport import check_frame

ROOT = Path(__file__).resolve().parents[1]
CLIENT = Path(os.environ.get('DNF_TEST_CLIENT', ROOT/'target/debug/dnf-client.exe'))


class Replay:
    """测试刺激只使用平台物理键和经过的时间，不直接设置游戏状态。"""
    def __init__(self):
        """建立与真实窗口相同的完整按下/松开事件序列。"""
        self.events = []

    def key(self, name, down=True):
        """提交实际键位，由公共设备绑定转换成游戏指令。"""
        self.events.append(dict(type='key_state', key=name, down=down))

    def tick(self, milliseconds):
        """以明确测试步长推进，不能用一次超长物理步冒充连续窗口帧。"""
        while milliseconds:
            step = min(16, milliseconds)
            self.events.append(dict(type='tick', milliseconds=step))
            milliseconds -= step

    def checkpoint(self, name, image=None):
        """采样实际状态；图像验证可只绘制角色，独立检查可见像素。"""
        event = dict(type='checkpoint', name=name)
        if image:
            event.update(screenshot=str(image), actor_only=True)
        self.events.append(event)

    def check_screenshots(self):
        """回放必须写出每一张完整的桌面宽屏截图。"""
        for event in self.events:
            if image := event.get('screenshot'):
                check_frame(image)

    def run(self, folder):
        """执行生产客户端的同一控制器，非零退出及缺失资源均视为失败。"""
        path = folder/'events.json'
        path.write_text(json.dumps(self.events), encoding='utf-8')
        result = subprocess.run([str(CLIENT), '--action-test', '--events', str(path), '--inspect'], cwd=ROOT, capture_output=True, timeout=90)
        if result.returncode:
            raise RuntimeError(result.stderr.decode('utf-8'))
        self.check_screenshots()
        return json.loads(result.stdout)


class CharacterRuntimeTests(unittest.TestCase):
    """覆盖六项操作的对象集成、重复操作和可见性，而非只验证动画名。"""
    def test_running_jump_both_directions_and_vertical_chords(self):
        """六种奔跑方向实测起跳、真实高度、方向和落地；下+C 按原已学习后跳执行。"""
        with tempfile.TemporaryDirectory() as temporary:
            folder=Path(temporary);replay=Replay()
            for key in ['ArrowLeft','ArrowRight']:
                for vertical in ['ArrowDown',None,'ArrowUp']:
                    name=f'{key}-{vertical}'
                    replay.key('F2');replay.key('F2',False)
                    if vertical:replay.key(vertical)
                    replay.key(key);replay.tick(32);replay.key(key,False);replay.tick(48);replay.key(key);replay.tick(96)
                    replay.checkpoint(name+'-run');replay.key('KeyC');replay.checkpoint(name+'-C')
                    replay.tick(160);replay.checkpoint(name+'-air',folder/(name+'.png'))
                    replay.key('KeyC',False);replay.key(key,False)
                    if vertical:replay.key(vertical,False)
                    replay.tick(1400);replay.checkpoint(name+'-landed')
            states=replay.run(folder)['checkpoints']
            for key in ['ArrowLeft','ArrowRight']:
                for vertical in ['ArrowDown',None,'ArrowUp']:
                    name=f'{key}-{vertical}';run=states[name+'-run'];pressed=states[name+'-C'];air=states[name+'-air'];landed=states[name+'-landed']
                    self.assertEqual(run['state'],11,name)
                    self.assertEqual(pressed['state'],6,name+'：奔跑中的 C 被吞掉')
                    self.assertEqual((air['state'],air['jump_phase']),(6,1),name)
                    self.assertGreater(air['position'][2],0,name)
                    self.assertEqual(air['facing'],'Left'if key=='ArrowLeft'else'Right')
                    self.assertEqual(air['jump_mode'],1 if vertical=='ArrowDown'else 0)
                    self.assertEqual(air['mp'],139 if vertical=='ArrowDown'else 140)
                    if vertical=='ArrowDown':
                        self.assertLess(air['velocity'][0]*run['velocity'][0],0)
                    else:
                        self.assertGreater(air['velocity'][0]*run['velocity'][0],0)
                    if vertical=='ArrowDown':self.assertEqual(air['velocity'][1],0)
                    self.assertEqual(landed['state'],0,name)
                    self.assertLess(abs(landed['position'][2]),1,name)
                    _,_,rows=png(folder/(name+'.png'));pixels=b''.join(rows);background=pixels[:3]
                    self.assertGreater(sum(pixels[i:i+3]!=background for i in range(0,len(pixels),3)),1000,name)

    def test_move_run_release_reverse_and_focus(self):
        """左右移动、双击奔跑、松键和失焦均通过真实绑定与地图通行。"""
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary); replay = Replay()
            replay.checkpoint('entry')
            replay.key('ArrowLeft'); replay.tick(96); replay.checkpoint('left', folder/'left.png')
            replay.key('ArrowLeft', False); replay.tick(96)
            replay.key('ArrowRight'); replay.tick(96); replay.checkpoint('right', folder/'right.png')
            replay.key('ArrowRight', False); replay.tick(48); replay.key('ArrowRight'); replay.tick(96); replay.checkpoint('running')
            replay.key('ArrowRight', False); replay.tick(96); replay.checkpoint('stopped')
            replay.key('ArrowLeft'); replay.tick(32)
            replay.events.append(dict(type='window_focus', value=False)); replay.tick(96); replay.checkpoint('unfocused')
            replay.events.append(dict(type='window_focus', value=True)); replay.tick(96); replay.checkpoint('focused')
            report = replay.run(folder); states = report['checkpoints']
            self.assertLess(states['left']['position'][0], states['entry']['position'][0])
            self.assertGreater(states['right']['position'][0], states['left']['position'][0])
            self.assertEqual(states['left']['facing'], 'Left'); self.assertEqual(states['right']['facing'], 'Right')
            self.assertEqual(states['running']['state'], 11)
            self.assertGreater(states['running']['velocity'][0], states['right']['velocity'][0])
            for name in ['stopped', 'unfocused', 'focused']:
                self.assertEqual(states[name]['state'], 0)
                self.assertEqual(states[name]['velocity'][:2], [0, 0])
            self.assertEqual(states['focused']['position'][:2], states['unfocused']['position'][:2])
            for name in ['left', 'right']:
                _, _, rows = png(folder/(name+'.png')); pixels = b''.join(rows); background = pixels[:3]
                self.assertGreater(sum(pixels[i:i+3] != background for i in range(0, len(pixels), 3)), 1000)
            self.assertTrue(all(name.startswith(('map-', 'appearance-')) for name in report['control_names']), '测试界面禁止插入自定义说明文字')

    def test_jump_attack_landing_and_repeat_jump(self):
        """准备、真实浮空、空中攻击次数、落地复位及第二次起跳使用同一物理实例。"""
        with tempfile.TemporaryDirectory() as temporary:
            replay = Replay(); replay.key('KeyC'); replay.checkpoint('prepare')
            replay.tick(150); replay.key('KeyC', False); replay.checkpoint('air')
            replay.tick(80); replay.key('KeyX'); replay.checkpoint('jump_attack')
            replay.key('KeyX', False); replay.tick(1400); replay.checkpoint('landed')
            replay.key('KeyC'); replay.tick(160); replay.checkpoint('repeat')
            states = replay.run(Path(temporary))['checkpoints']
            self.assertEqual((states['prepare']['state'], states['prepare']['jump_phase']), (6, 0))
            self.assertEqual((states['air']['state'], states['air']['jump_phase']), (6, 1))
            self.assertGreater(states['air']['position'][2], 0); self.assertGreater(states['air']['velocity'][2], 0)
            self.assertEqual(states['jump_attack']['state'], 7); self.assertEqual(states['jump_attack']['jump_attack_count'], 1)
            self.assertEqual(states['landed']['state'], 0); self.assertLess(abs(states['landed']['position'][2]), 1)
            self.assertEqual(states['repeat']['state'], 6); self.assertEqual(states['repeat']['jump_attack_count'], 0)
            self.assertGreater(states['repeat']['position'][2], 0)

    def test_normal_combo_dash_attack_and_recovery(self):
        """连续 X 接三段；奔跑 X 进入冲刺攻击，均能正常回到站立。"""
        with tempfile.TemporaryDirectory() as temporary:
            replay = Replay(); replay.key('KeyX'); replay.checkpoint('first')
            for index in range(26):
                replay.tick(32); replay.key('KeyX', False); replay.tick(16); replay.key('KeyX'); replay.checkpoint(f'combo-{index}')
            replay.key('KeyX', False); replay.tick(1600); replay.checkpoint('recovered')
            replay.key('ArrowRight'); replay.tick(32); replay.key('ArrowRight', False); replay.tick(48); replay.key('ArrowRight'); replay.tick(32)
            replay.key('KeyX'); replay.checkpoint('dash_attack'); replay.key('KeyX', False); replay.key('ArrowRight', False)
            replay.tick(1200); replay.checkpoint('dash_recovered')
            states = replay.run(Path(temporary))['checkpoints']
            self.assertEqual((states['first']['state'], states['first']['attack_index']), (8, 0))
            self.assertEqual({s['attack_index'] for key, s in states.items() if key.startswith('combo-')}, {0, 1, 2})
            self.assertEqual(states['recovered']['state'], 0)
            self.assertEqual(states['dash_attack']['state'], 12)
            self.assertEqual(states['dash_recovered']['state'], 0)

    def test_upper_slash_mp_cooldown_effects_and_repeat(self):
        """Z 真正扣 MP 并启动冷却；结束清理霸体/子状态，冷却后可再次使用。"""
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            replay = Replay(); replay.key('KeyZ'); replay.checkpoint('entry'); replay.key('KeyZ', False)
            for index in range(32):
                replay.tick(16); replay.checkpoint(f'upper-{index}', folder/'upper-effect.png' if index == 14 else None)
            replay.tick(192); replay.checkpoint('ended')
            replay.key('KeyZ'); replay.checkpoint('cooldown_attempt'); replay.key('KeyZ', False)
            replay.tick(2000); replay.checkpoint('recovered'); replay.key('KeyZ'); replay.checkpoint('repeat')
            states = replay.run(Path(temporary))['checkpoints']
            entry = states['entry']; self.assertEqual((entry['state'], entry['attack_state'], entry['mp']), (8, 46, 134))
            self.assertTrue(entry['z_cooling']); self.assertTrue(entry['super_armor'])
            self.assertTrue(any(any(effect['attached'] for effect in s['effects']) for key, s in states.items() if key.startswith('upper-')))
            self.assertEqual((states['ended']['state'], states['ended']['attack_state']), (0, -1))
            self.assertFalse(states['ended']['super_armor']); self.assertFalse(any(effect['attached'] for effect in states['ended']['effects']))
            self.assertEqual((states['cooldown_attempt']['state'], states['cooldown_attempt']['mp']), (0, 134))
            self.assertEqual((states['repeat']['state'], states['repeat']['attack_state'], states['repeat']['mp']), (8, 46, states['recovered']['mp']-6))
            self.assertTrue(states['repeat']['z_cooling'])

    def test_z_exhaustion_and_test_character_reset(self):
        """不足 MP 时不能进入上挑或产生新冷却；测试角色重建确实恢复独立实例。"""
        with tempfile.TemporaryDirectory() as temporary:
            replay = Replay()
            for index in range(36):
                replay.checkpoint(f'before-{index}')
                replay.key('KeyZ'); replay.checkpoint(f'use-{index}'); replay.key('KeyZ', False); replay.tick(2200)
            replay.key('F2'); replay.key('F2', False); replay.checkpoint('reset')
            replay.key('KeyZ'); replay.checkpoint('after-reset')
            states = replay.run(Path(temporary))['checkpoints']
            # 自动回复在每次输入前已经结算，直接核对本次使用扣除的 MP。
            for index in range(36):
                before = states[f'before-{index}']['mp']
                after = states[f'use-{index}']
                if before < 6:
                    self.assertEqual((after['state'], after['mp']), (0, before))
                    self.assertFalse(after['z_cooling'])
                    break
                self.assertEqual((after['state'], after['mp']), (8, before-6))
                self.assertTrue(after['z_cooling'])
            else:
                self.fail('未覆盖 MP 不足的分支')
            self.assertEqual((states['reset']['state'], states['reset']['attack_state'], states['reset']['mp']), (0, -1, 140))
            self.assertFalse(states['reset']['z_cooling'])
            self.assertEqual(states['after-reset']['mp'], 134)
