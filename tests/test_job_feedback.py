"""按键驱动六职业命中回放，核对伤害通知、特效、倒地帧与最终像素。"""
import itertools
import struct
import tempfile
import unittest
from pathlib import Path
from test_job_actions import ROOT, Replay, play, tap
from reference_pvf import Archive
from test_ui_runtime import png


def silhouette(path):
    """只量取有亮色的角色像素。地面的黑色投影只能压暗背景，不能计入浮空姿势高度。"""
    width, _, rows = png(path)
    bg = rows[0][:3]
    points = [(x, y) for y, row in enumerate(rows) if row != bg * width
              for x in range(width) if any(row[x*3+c] > bg[c] for c in range(3))]
    xs, ys = zip(*points)
    return max(xs)-min(xs)+1, max(ys)-min(ys)+1


class JobFeedback(unittest.TestCase):
    """覆盖初装技能、动作和接收端共用的角色执行器。"""

    def test_launch(self):
        """检查六职业各自的受击姿势、暂停和两次落地，跟踪到恢复站立。"""
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        dust = {}
        for phase, size in [(1,'large'),(2,'small')]:
            ptl = pvf.read(f'common/commoneffect/particle/dustdown{size}.ptl')
            dust[phase] = (int(ptl.split(b'[maximum create number]')[1].split()[0]),
                           int(ptl.split(b'[life time]')[1].split()[0]))
        for job in range(6):
            with self.subTest(job=job), tempfile.TemporaryDirectory() as folder:
                r = Replay()
                r.events.append(dict(type='place', target=True, position=[534,234,0]))
                tap(r, 'KeyZ')
                for ms in range(0, 2416, 16):
                    r.checkpoint(f'{ms:04d}')
                    if ms == 800:
                        path = Path(folder)/'air.png'
                        r.events[-1].update(screenshot=str(path), target_only=True)
                    r.tick(16)
                data = play(job, r, True)
                frames = [data[k] for k in sorted(data)]
                targets = [s['target'] for s in frames]
                h = next(i for i,v in enumerate(targets) if v['hits'])
                first = targets[h]
                self.assertTrue(first['paused'] and frames[h]['paused'])
                self.assertEqual(first['position'], targets[h+1]['position'])
                self.assertEqual(first['frame'], 0)
                self.assertEqual(len(targets[-1]['hits']), 1)
                self.assertLess(first['hp']['value'], first['maximum_hp'])
                packet = first['hits'][0]
                x, = struct.unpack('<f', struct.pack('<I', packet['contact_x_bits']))
                _, z, w, _, height = packet['contact_remaining']
                contact = [int(x+w/2),234,int(z+height/2)]
                names = [v['path'].split('/')[-1] for v in first['impacts']]
                # 4DABF0 的 27900、33300 分别使用 CHR 子类 2、1，均为 blow / no blood。
                self.assertEqual(names, ['knocksmall.ani'])
                for t in targets:
                    for impact in t['impacts']:
                        self.assertEqual(impact['position'],contact)
                self.assertFalse(targets[-1]['impacts'])
                self.assertEqual([k for k,_ in itertools.groupby(t['state'] for t in targets)],
                                 [0,4,1,0])
                down = [t for t in targets if t['state']==4]
                self.assertTrue(all(t['motion'].lower().endswith('/down.ani') for t in down))
                poses = [(phase, [key for key,_ in itertools.groupby(t['frame'] for t in rows)])
                         for phase,rows in itertools.groupby(down,lambda t:t['damage_phase'])]
                recovery = {0:[4,5],1:[4,5,6]}.get(job,[4])
                self.assertEqual(poses, [(0,[0,1,2]),(1,[2,3]),(2,recovery)])
                self.assertEqual(sorted({t['frame'] for t in targets if t['state']==1}),
                                 [0,1] if job==3 else [0])
                self.assertGreater(targets[50]['position'][2],0)
                self.assertEqual(targets[50]['frame'],2)
                width,height = silhouette(path)
                self.assertGreater(width,height)
                # PTL 的创建区域有高度，落在地面以下的 [vanish] 粒子首帧就回收。
                # 分别检查两批实际存活数量、首次出现时刻、重叠和到期，不能把上限当成存活数。
                expected = [0] * len(targets)
                for phase,(limit,life) in dust.items():
                    start = next(i for i,t in enumerate(targets)
                                 if t['state']==4 and t['damage_phase']==phase)
                    count = targets[start]['particles'] - expected[start]
                    self.assertTrue(0 < count <= limit, (phase,count,limit))
                    for i in range(start, min(len(targets), start+(life+15)//16)):
                        expected[i] += count
                self.assertEqual([t['particles'] for t in targets],expected)

    def test_skill_timing(self):
        """隔开目标消除打击暂停，检查移动触发、反向移动、附加动画时间和大小。"""
        for job in range(1,6):
            with self.subTest(job=job):
                r = Replay()
                r.key('ArrowUp' if job == 3 else 'ArrowRight')
                # 两名神枪手向前加 Z 是浮空弹，保留向前输入并通过初始槽发动膝撞或后撩踢。
                tap(r, 'KeyA' if job in (2, 5) else 'KeyZ')
                for i in range(28):
                    r.checkpoint(str(i*16))
                    r.tick(16)
                s = play(job,r)
                self.assertEqual(set(s['0']['cooldowns']), {str(s['0']['z_skill'])})
                # 29000 和 33300 的攻速分别为 +100、+50 千分点，动作读取取整后的速度。
                self.assertAlmostEqual(s['0']['speed'], {1:104.5,3:104.9}.get(job,95), places=3)
                # 职业会预载其他技能的 ANI。只检查实际挂接的层，逐职业断言层数。
                layers = [e for e in s['336']['effects'] if e['attached']]
                self.assertEqual(len(layers), 2 if job == 4 else 1)
                if job == 1:
                    self.assertEqual(s['192']['velocity'][0],0)
                    self.assertAlmostEqual(s['208']['velocity'][0],836,places=3)
                elif job == 3:
                    for time, speeds in [('0',(360,-300)), ('288',(500,300))]:
                        for actual, speed in zip(s[time]['velocity'][:2], speeds):
                            self.assertAlmostEqual(actual, speed * 1.049, places=3)
                elif job == 4:
                    self.assertFalse(any(e['attached'] for e in s['304']['effects']))
                    for e in layers:
                        self.assertEqual(e['frame'],0)
                        self.assertAlmostEqual(e['scale'],0.84)
                else:
                    first = next(s[str(i*16)] for i in range(28) if s[str(i*16)]['frame']==1)
                    self.assertAlmostEqual(first['velocity'][0],570,places=3)
                for e in layers:
                    self.assertEqual(e['speed'],s['336']['speed'])

    def test_mage_close(self):
        """天击前移后与身后目标没有交集时，不能扩大判定框来补命中。"""
        r = Replay()
        r.events.append(dict(type='place',target=True,position=[520,234,0]))
        tap(r,'KeyZ')
        r.tick(960)
        r.checkpoint('end')
        target = play(3,r,True)['end']['target']
        self.assertFalse(target['hits'])
        self.assertEqual(target['hp']['value'],target['maximum_hp'])
