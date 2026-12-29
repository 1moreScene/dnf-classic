"""使用本地 Citris-60 机器码和打击反馈场景对照受击状态、元素、抓取及本机 HUD。"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_active_status import KINDS, Replay, apply, capture, click, pixels, play, png, select, tap

ROOT = Path(__file__).resolve().parents[1]


class StatusHit(unittest.TestCase):
    """原函数对照与真实客户端回放分开执行。"""

    def test_original_hit_matrix(self):
        """无属性至四属性共存逐项对照。另测睡眠三段、反应开关与普通站姿。"""
        from reference_status_hit_exe import OriginalStatusHit
        exe = OriginalStatusHit()
        cases = []
        for mask in range(16):
            exe.elements(mask)
            for kind in range(len(KINDS)):
                removed, grab = exe.check(kind)
                self.assertEqual(grab, kind not in (1, 7))
                self.assertEqual(removed, [1] if kind == 1 and mask & 1 else [])
                cases.append([mask, kind, 0, 0, 1, removed, grab])
            for phase in range(3):
                for reaction in (0, 1, 2):
                    removed, grab = exe.check(8, 4, phase, reaction)
                    self.assertEqual(removed, [8] if phase == 2 and reaction else [])
                    cases.append([mask, 8, 4, phase, reaction, removed, grab])
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'original.json'
            path.write_text(json.dumps(cases), encoding='utf8')
            subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game',
                            '--lib', 'character::active_status::tests::original_hit_matrix', '--', '--exact'],
                           cwd=ROOT, check=True, env=dict(os.environ, DNF_STATUS_HIT_MATRIX=str(path)))

    def test_self_hud(self):
        """切换受体、叠加、单项解除和全部解除都通过鼠标，检查血球、图标与摇杆帧。"""
        with tempfile.TemporaryDirectory() as folder:
            r = Replay()
            r.tick(32)
            paths = {}

            def shot(name):
                """同时采集控制端状态和最终画面。"""
                paths[name] = capture(r, folder, name)

            shot('idle')
            apply(r, 2)
            shot('enemy')
            select(r, 1, 345)
            click(r, 190, 17)
            r.tick(128)
            shot('entering')
            r.tick(160)
            shot('self')
            click(r, 190, 17)
            shot('stack')
            apply(r, 3)
            r.tick(304)
            shot('stun')
            r.tick(110)
            shot('next')
            for key in ['KeyA', 'KeyX', 'ArrowLeft', 'ArrowRight']:
                tap(r, key)
                r.tick(16)
                r.checkpoint(key)
            click(r, 252, 17)
            shot('awake')
            select(r, 18)
            click(r, 252, 17)
            r.tick(280)
            shot('clear')
            select(r, 0, 345)
            click(r, 252, 17)
            shot('both')
            states = play(0, r, True, 1)
            self.assertFalse(states['enemy']['statuses'])
            self.assertEqual(len(states['stack']['statuses']['[poison]']), 2)
            self.assertEqual(states['stun']['state'], 9)
            self.assertTrue(states['ArrowLeft']['motion'].endswith('/damage1.ani'))
            self.assertTrue(states['ArrowRight']['motion'].endswith('/damage2.ani'))
            for key in ['KeyA', 'KeyX', 'ArrowLeft', 'ArrowRight']:
                self.assertEqual(states[key]['statuses']['[stun]'][0]['shake'], 500 if key == 'ArrowRight' else 0)
            self.assertEqual(states['awake']['state'], 0)
            self.assertEqual(list(states['awake']['statuses']), ['[poison]'])
            self.assertFalse(states['clear']['statuses'])
            self.assertIn('[poison]', states['clear']['target']['statuses'])
            self.assertFalse(states['both']['target']['statuses'])
            images = {k: png(p)[2] for k, p in paths.items()}

            def region(k, x=26, y=426, w=26, h=24):
                """比较血球内部或指定控件的实际绘制区域。"""
                return pixels(images[k], x, y, w, h)

            self.assertNotEqual(region('entering', 62, 386, 22, 22), region('self', 62, 386, 22, 22))
            self.assertEqual(region('idle'), region('enemy'))
            self.assertNotEqual(region('idle'), region('self'))
            self.assertEqual(region('idle'), region('clear'))
            for name in ['enemy', 'clear']:
                self.assertEqual(region('idle', 85, 410, 44, 22), region(name, 85, 410, 44, 22))
            self.assertNotEqual(region('idle', 85, 410, 22, 22), region('self', 85, 410, 22, 22))
            self.assertEqual(region('self', 85, 410, 44, 22), region('stack', 85, 410, 44, 22))
            self.assertNotEqual(region('self', 107, 410, 22, 22), region('stun', 107, 410, 22, 22))
            # 默认出生点走 A423E8 的不上移分支，摇杆停在脚边。
            self.assertTrue(region('stun', 301, 357, 131, 49) != region('next', 301, 357, 131, 49))
            self.assertTrue(region('idle', 301, 370, 131, 32) == region('awake', 301, 370, 131, 32))
            self.assertTrue(region('idle', 299, 156, 140, 65) == region('stun', 299, 156, 140, 65))

    def test_reactions(self):
        """用上挑产生浮空和倒地，覆盖状态九、延迟眩晕、维持睡眠及非控制状态。"""
        r = Replay()
        for when in (390, 1640):
            for kind in (0, 1, 3, 7, 8, 16):
                tap(r, 'F2')
                r.events.append(dict(type='place', target=True, position=[520, 234, 0]))
                select(r, kind)
                tap(r, 'KeyZ')
                r.tick(when)
                name = f'{when}-{kind}'
                r.checkpoint(name+'before')
                click(r, 190, 17)
                r.checkpoint(name)
                r.tick(2100-when)
                r.checkpoint(name+'after')
                if kind in (1, 3, 7, 8):
                    for frame in range(20):
                        r.tick(16)
                        r.checkpoint(f'{name}-rest-{frame}')
        states = play(0, r, True, 1)
        for when in (390, 1640):
            for kind in (0, 1, 3, 7, 8, 16):
                name = f'{when}-{kind}'
                before, now, after = [states[name+suffix]['target'] for suffix in ('before', '', 'after')]
                with self.subTest(when=when, kind=kind):
                    self.assertEqual(before['state'], 4)
                    self.assertEqual(before['damage_phase'], 0 if when == 390 else 2)
                    self.assertEqual(now['state'], 9 if kind in (1, 7) else 4)
                    self.assertIn('['+KINDS[kind]+']', now['statuses'])
                    if kind == 3:
                        self.assertEqual(now['statuses']['[stun]'][0]['elapsed'], 0)
                        self.assertGreater(after['statuses']['[stun]'][0]['elapsed'], 0)
                    if kind in (1, 7):
                        self.assertEqual(now['position'][:2], after['position'][:2])
                    if kind in (1, 3, 7, 8):
                        # 冰冻、石化直接停止水平运动。眩晕、睡眠走完受击，落地后同样不能滑移。
                        for frame in range(20):
                            held = states[f'{name}-rest-{frame}']['target']
                            self.assertEqual(held['state'], 4 if kind == 8 else 9)
                            self.assertEqual(held['position'][:2], after['position'][:2])
                            self.assertLess(abs(held['position'][2]), 0.5)
                    if kind in (1, 3, 7):
                        self.assertEqual(after['state'], 9)
                        self.assertLess(abs(after['position'][2]), 1.)
                    if kind == 8:
                        self.assertEqual((after['state'], after['damage_phase']), (4, 2))

    def test_grab(self):
        """用圣职者虎袭验证真实命中后的抓取决定，不能单靠状态九识别抓取。"""
        r = Replay()
        for kind in (1, 3, 7, 16):
            tap(r, 'F2')
            r.events.append(dict(type='place', target=True, position=[530, 234, 0]))
            apply(r, kind)
            r.tick(32)
            tap(r, 'KeyS')
            r.tick(160)
            r.checkpoint(str(kind))
        states = play(4, r, True)
        for kind in (1, 3, 7, 16):
            s = states[str(kind)]
            with self.subTest(kind=kind):
                self.assertTrue(s['target']['hits'])
                self.assertEqual(s['target']['position'][0] < s['position'][0], kind in (3, 16))

    def test_self_icons(self):
        """逐行施加给自身，核对原 A42AF0 的无图标哨兵、挣脱范围及 128 号悬停提示。"""
        evidence = json.loads((ROOT/'docs/resources/evidence/active-status-exe.json').read_text('utf8'))
        with tempfile.TemporaryDirectory() as folder:
            r = Replay()
            r.tick(32)
            idle = capture(r, folder, 'idle')
            frames = []
            for kind in range(len(KINDS)):
                tap(r, 'F2')
                select(r, 1, 345)
                apply(r, kind)
                r.tick(320)
                frames.append(capture(r, folder, str(kind)))
                if kind == 2:
                    r.events.append(dict(type='pointer', x=95, y=420))
                    hover = capture(r, folder, 'poison-help')
                    r.events.append(dict(type='pointer_leave'))
            states = play(0, r, True, 1)
            empty = png(idle)[2]
            for kind, path in enumerate(frames):
                with self.subTest(kind=kind):
                    s = states[str(kind)]
                    self.assertIn('['+KINDS[kind]+']', s['statuses'])
                    self.assertFalse(s['target']['statuses'])
                    rows = png(path)[2]
                    icon = pixels(rows, 85, 410, 22, 22)
                    self.assertEqual(icon != pixels(empty, 85, 410, 22, 22), evidence['icon'][kind] != 0x74)
                    sticks = [item for item in s['status_draw'] if '/shake' in item['path']]
                    self.assertEqual(len(sticks), 2 if evidence['shake'][kind] else 0)
            # 失明的头顶动画保留，程序绘制的暗区覆盖远端。
            blind = png(frames[5])[2]
            self.assertTrue(pixels(blind, 0, 60, 80, 80) != pixels(empty, 0, 60, 80, 80))
            self.assertTrue(pixels(blind, 330, 225, 72, 26) != pixels(empty, 330, 225, 72, 26))
            self.assertTrue(pixels(png(hover)[2], 110, 400, 117, 25) !=
                            pixels(png(frames[2])[2], 110, 400, 117, 25))

    def test_frozen_hit(self):
        """命中仍扣血，冰冻和石化期间上挑不应再次触发浮空。"""
        r = Replay()
        for kind in (1, 7):
            tap(r, 'F2')
            apply(r, kind)
            r.tick(96)
            r.checkpoint(str(kind)+'before')
            tap(r, 'KeyZ')
            r.tick(384)
            r.checkpoint(str(kind))
        states = play(0, r, True, 1)
        for kind in (1, 7):
            before = states[str(kind)+'before']['target']
            after = states[str(kind)]['target']
            self.assertTrue(after['hits'])
            self.assertLess(after['hp']['value'], before['hp']['value'])
            self.assertEqual(after['state'], 9)
            self.assertLess(abs(after['position'][2]), 1.)
