"""离屏核对异常状态的原始投影、程序遮暗、第一受击帧及独立碎片缩放。"""
import json
import struct
import tempfile
import unittest
from pathlib import Path

from reference_ani import parse
from reference_npk import parse_img, resolve
from reference_pvf import Archive
from reference_status_visual_exe import OriginalStatusVisual
from test_town import ENTRY_X
from viewport import INSET, WIDTH, UI_WIDTH, camera_x
from test_active_status import Replay, apply, capture, click, pixels, play, png, select, tap

CLIENT = Path(__file__).resolve().parents[1] / 'dnf-client'


def read_image(report, path):
    """仅用落盘清单定位已交付图集，帧结构由独立 IMG 读取器验证。"""
    for name in report:
        data = json.loads((CLIENT / (name+'-resources.json')).read_bytes())
        for pack in data['packages']:
            for entry in pack['entries']:
                if entry['path'] == path:
                    with (CLIENT / pack['output']).open('rb') as stream:
                        stream.seek(entry['offset'])
                        return parse_img(stream.read(entry['bytes']))
    raise AssertionError(path)


class StatusVisual(unittest.TestCase):
    """测试使用默认外观，角色动作与覆盖层都通过实际 UI 触发。"""

    def test_bless_dash(self):
        """持续跑动跨过多个发射周期，所有存活粒子的横向偏移都应在原创建区域内。"""
        archive = Archive.open(CLIENT/'Script.pvf')
        limits = {}
        for name in ('pmattack', 'pmdefense', 'pattack', 'pdefense'):
            raw = archive.read(f'common/commoneffect/particle/status_effect/{name}.ptl')
            limits[name] = int(raw.split(b'[create area size]')[1].split()[0]) // 2
        r = Replay()
        select(r, 1, 345)
        apply(r, 13)
        r.key('ArrowLeft')
        r.tick(32)
        r.key('ArrowLeft', False)
        r.tick(48)
        r.key('ArrowLeft')
        for i in range(48):
            r.tick(16)
            r.checkpoint(str(i))
        states = play(0, r, True, 1)
        self.assertTrue(any(s['state'] == 11 for s in states.values()))
        self.assertGreater(max(len(s['status_draw']) for s in states.values()), len(limits))
        for s in states.values():
            for draw in s['status_draw']:
                dx = draw['position'][0] - s['actor_screen'][0]
                self.assertLessEqual(abs(dx), limits[Path(draw['path']).stem])

    def test_bless_follow(self):
        """在下一批发射前移动、起跳并解除祝福，逐帧比对首批四颗粒子的实际投影。"""
        r = Replay()
        select(r, 1, 345)
        select(r, 13)
        r.events.extend([dict(type='pointer', x=190, y=17), dict(type='mouse', down=True)])
        r.tick(16)
        r.events.extend([dict(type='mouse', down=False), dict(type='pointer_leave')])
        r.checkpoint('birth')
        r.key('ArrowLeft')
        r.key('ArrowUp')
        for i in range(14):
            if i == 5:
                tap(r, 'KeyC')
            r.tick(16)
            r.checkpoint(str(i))
        click(r, 252, 17)
        r.tick(128)
        r.checkpoint('removed')
        r.tick(820)
        r.checkpoint('expired')
        states = play(0, r, True, 1)
        birth = states['birth']
        self.assertFalse(states['removed']['statuses'])
        self.assertGreater(states['removed']['position'][2], 0)
        self.assertLess(states['removed']['position'][0], birth['position'][0])
        self.assertLess(states['removed']['position'][1], birth['position'][1])
        self.assertFalse(states['expired']['status_draw'])
        archive = Archive.open(CLIENT/'Script.pvf')
        exe = OriginalStatusVisual()
        start = list(map(round, birth['position']))
        initial = {}
        for draw in birth['status_draw']:
            name = Path(draw['path']).stem
            raw = archive.read(f'common/commoneffect/particle/status_effect/{name}.ptl')
            gravity = int(raw.split(b'[gravity]')[1].split()[0])
            # 四份 PTL 均无轴向运动。初始屏幕纵差只反映 Y-Z，等价地将差值放到高度上。
            x, y = draw['position']
            ax, ay = birth['actor_screen']
            initial[name] = ([start[0]+x-ax, start[1], start[2]+ay-y], gravity)
        self.assertEqual(set(initial), {'pmattack', 'pmdefense', 'pattack', 'pdefense'})
        for key, state in states.items():
            if key == 'expired':
                continue
            current = list(map(round, state['position']))
            ax, ay = state['actor_screen']
            age = state['now_ms'] - birth['now_ms']
            self.assertCountEqual([Path(d['path']).stem for d in state['status_draw']], initial.keys())
            for draw in state['status_draw']:
                name = Path(draw['path']).stem
                point, gravity = initial[name]
                x, y, z = exe.particle_position(start, point, current, gravity, age)
                self.assertEqual(draw['position'], [ax+x-current[0], ay+y-current[1]-z+current[2]],
                                 (key, name, age))

    def test_freeze_size(self):
        """从六个职业的受击首帧取裁剪尺寸，原 523D10、AD7B20 与三个实际播放器逐位对照。"""
        archive = Archive.open(CLIENT/'Script.pvf')
        exe = OriginalStatusVisual()
        for job in range(6):
            with self.subTest(job=job):
                r = Replay()
                apply(r, 1)
                r.tick(80)
                r.checkpoint('ice')
                click(r, 252, 17)
                r.tick(30)
                r.checkpoint('break')
                s = play((job+1) % 6, r, True, job)
                motion = s['ice']['target']['motion']
                self.assertTrue(motion.endswith('/damage1.ani'))
                ani = parse(archive.read(motion))
                first = ani['frames'][0]
                image = ani['image_paths'][first['image_path_index']]['text'].lower() % 0
                atlas = read_image(('appearance', 'job'), 'sprite/'+image)
                _, frame = resolve(atlas, first['image_frame'])
                self.assertEqual([p['tag'] for p in first['parameters']], ['[DELAY]'])
                rate = exe.freeze(frame['width'], frame['height'], 1., 1.)
                ice = s['ice']['status_draw']
                self.assertEqual([Path(a['path']).stem for a in ice], ['freeze1', 'freeze2', 'freeze3'])
                self.assertEqual([a['scale'] for a in ice], [rate]*3)
                broken = s['break']['status_draw']
                # 普通层按地面 Y 排序，碎片可以落在解除动画的前后两侧。
                die = [a for a in broken if a['path'].endswith('/freezedie.ani')]
                self.assertEqual([a['scale'] for a in die], [rate])
                pieces = [a for a in broken if '/freezeparticle' in a['path']]
                self.assertEqual(len(pieces), len(broken)-1)
                bits = [struct.unpack('<I', struct.pack('<f', f*1.5))[0]
                        for f in struct.unpack('<ff', struct.pack('<II', *rate))]
                self.assertTrue(pieces)
                self.assertTrue(all(a['scale'] == bits for a in pieces))

    def test_shared_ice(self):
        """圣职者和魔法师共用同一冰层资源，先后冰冻及解除都要保留各自尺寸。"""
        r = Replay()
        apply(r, 1)
        r.checkpoint('enemy')
        select(r, 1, 345)
        click(r, 190, 17)
        r.tick(240)
        r.checkpoint('both')
        click(r, 252, 17)
        r.tick(240)
        r.checkpoint('one')
        states = play(4, r, True, 3)
        rates = {name: [v['scale'] for v in s['status_draw'] if v['path'].endswith('/freeze1.ani')]
                 for name, s in states.items()}
        self.assertEqual(len(rates['enemy']), 1)
        self.assertEqual(len(rates['both']), 2)
        self.assertNotEqual(*rates['both'])
        self.assertIn(rates['enemy'][0], rates['both'])
        self.assertEqual(rates['one'], rates['enemy'])

    def test_shake(self):
        """锚点跨过阈值的两侧、横向两端及持续期间的位置锁定均采用原 A422E0 输出。"""
        exe = OriginalStatusVisual()
        r = Replay()
        # 原执行入口将摇杆限制在界面两端。右端样本先换算到原右缘，执行后再移回宽屏。
        right = 830 - camera_x(830 - 370, 4 * 224)
        cases = [(474, y, ENTRY_X + INSET, 0) for y in (234, 271, 272)]
        cases += [(40, 234, 40, 0), (830, 234, right, WIDTH - UI_WIDTH)]
        for i, (x, y, _, _) in enumerate(cases):
            tap(r, 'F2')
            r.events.append(dict(type='place', position=[x, y, 0]))
            select(r, 1, 345)
            apply(r, 3)
            r.checkpoint(str(i))
            r.events.append(dict(type='place', position=[474, 234, 0]))
            r.checkpoint('moved'+str(i))
        tap(r, 'F2')
        select(r, 1, 345)
        apply(r, 1)
        for k in range(9):
            tap(r, 'ArrowLeft' if k % 2 == 0 else 'ArrowRight')
            r.tick(16)
        click(r, 252, 17)
        r.tick(30)
        r.checkpoint('broken')
        s = play(0, r, True, 1)
        for i, (_, y, projected, shift) in enumerate(cases):
            with self.subTest(i=i):
                for name, expected in [(str(i), exe.shake([projected - shift, y, 0])),
                                       ('moved'+str(i), exe.shake([ENTRY_X + INSET - shift, 234, 0], reset=False))]:
                    actual = [a['position'] for a in s[name]['status_draw'] if '/shake' in a['path']]
                    point = [expected[0] + shift - INSET, expected[1]]
                    self.assertEqual(actual, [point, point])
        fragments = s['broken']['status_draw']
        self.assertTrue(fragments and all('/freezeparticle' in a['path'] for a in fragments))

    def test_blind(self):
        """原空帧不绘制。另核对前后层离地投影、程序渐变、远处遮暗、本机隔离和 HUD。"""
        exe = OriginalStatusVisual()
        image = read_image(('active-status',), 'sprite/common/activestatus/blind1.img')
        self.assertEqual(len(image['frames']), 3)
        for f in image['frames']:
            self.assertTrue(f['empty'])
            self.assertFalse(exe.drawable(f['width'], f['height'], f['trim_x'], f['trim_y'],
                                          f['canvas_width'], f['canvas_height']))
        self.assertTrue(exe.drawable(2, 2, 0, 0, 2, 2))
        with tempfile.TemporaryDirectory() as folder:
            r = Replay()
            paths = {}

            def shot(name):
                """同时保留角色坐标、参数和最终显示像素。"""
                paths[name] = capture(r, folder, name)

            r.tick(32)
            shot('idle')
            apply(r, 5)
            r.tick(320)
            shot('enemy')
            for row in (0, 1, 2):
                tap(r, 'F2')
                select(r, 1, 345)
                select(r, row, 146)
                apply(r, 5)
                r.tick(320)
                shot(str(row))
            tap(r, 'KeyC')
            r.tick(225)
            shot('air')
            r.tick(650)
            r.key('ArrowLeft')
            r.tick(850)
            r.key('ArrowLeft', False)
            r.tick(16)
            shot('move')
            click(r, 252, 17)
            r.tick(360)
            shot('clear')
            states = play(0, r, True, 1)
            img = {k: png(p)[2] for k, p in paths.items()}
            for k in ('idle', 'enemy', 'clear'):
                self.assertIsNone(states[k]['blind_projection'])
                self.assertTrue(pixels(img[k], 0, 56, 110, 148) == pixels(img['idle'], 0, 56, 110, 148))
            for k in ('0', '1', '2', 'air'):
                s = states[k]
                power = s['statuses']['[blind]'][0]['parameters'][0]
                position = [ENTRY_X + INSET, 234, round(s['position'][2])]
                for front in (0, 1):
                    frame, x, y, scale = exe.blind(position, power, front)[0]
                    self.assertEqual(frame, front)
                    self.assertEqual(s['blind_projection'][front], [[x - INSET, y], scale])
                # 血球内部与道具格图案应保持清晰，透明区域仍可露出变暗的场景。
                self.assertTrue(pixels(img[k], 21, 420, 26, 22) == pixels(img['idle'], 21, 420, 26, 22))
                self.assertTrue(pixels(img[k], 285, 451, 64, 12) == pixels(img['idle'], 285, 451, 64, 12))
            self.assertNotEqual(*states['air']['blind_projection'])
            self.assertLess(states['move']['blind_projection'][0][0][0], states['2']['blind_projection'][0][0][0])
            # 角色向左移动后，旧视野右端变黑，左端重新显出地图。
            for old, new, x in [('2', 'move', 88), ('move', '2', 552)]:
                self.assertTrue(all(not any(row) for row in pixels(img[old], x, 210, 20, 20)))
                self.assertTrue(any(any(row) for row in pixels(img[new], x, 210, 20, 20)))
            self.assertTrue(pixels(img['2'], 330, 182, 80, 38) == pixels(img['idle'], 330, 182, 80, 38))
            self.assertTrue(all(not any(row) for row in pixels(img['2'], 0, 55, 100, 250)))
            brightness = [sum(map(sum, pixels(img[k], 175, 165, 24, 20))) for k in ('idle', '1', '2')]
            self.assertGreater(brightness[0], brightness[1])
            self.assertGreater(brightness[1], brightness[2])
            self.assertGreater(brightness[2], 0)
