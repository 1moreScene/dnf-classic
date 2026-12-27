"""从平台按键回放五个新增职业，使用真实 ANI、ATK、PTL 和目标实例。"""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from test_character_runtime import Replay, ROOT, CLIENT


def play(job, replay, hit=False, target_job=None):
    """不注入动作状态，调用与窗口共用的输入分派与物理。"""
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder)/'events.json'
        path.write_text(json.dumps(replay.events), encoding='utf-8')
        options = [] if target_job is None else ['--target-job',str(target_job)]
        result = subprocess.run([str(CLIENT), '--hit-test' if hit else '--action-test',
                                 '--deterministic', '--job', str(job), '--events', str(path), '--inspect', *options],
                                cwd=ROOT, capture_output=True, timeout=90)
        if result.returncode:
            raise RuntimeError(result.stderr.decode())
        replay.check_screenshots()
        return json.loads(result.stdout)['checkpoints']


def tap(replay, key):
    """分别提交同一键的按下和释放。"""
    replay.key(key)
    replay.key(key, False)


class JobActions(unittest.TestCase):
    """角色动作、远程实例生命周期以及命中回调。"""

    def test_base(self):
        """行走、双击跑动、冲刺攻击、跳跃攻击、普通攻击及后跳。"""
        for job in range(1, 6):
            with self.subTest(job=job):
                r = Replay()
                r.checkpoint('start')
                r.key('ArrowRight')
                r.tick(96)
                r.checkpoint('move')
                r.key('ArrowRight', False)
                r.tick(48)
                r.key('ArrowRight')
                r.tick(80)
                r.checkpoint('run')
                tap(r, 'KeyX')
                r.key('ArrowRight', False)
                r.checkpoint('dash')
                r.tick(1600)
                r.checkpoint('idle')
                if job in (2,5):
                    # 完整滑铲已靠近右墙，回到起点为后续跳射和平射留出飞行空间。
                    r.events.append(dict(type='place',position=[474,234,0]))
                tap(r, 'KeyC')
                r.tick(160)
                r.checkpoint('air')
                tap(r, 'KeyX')
                r.tick(240 if job in (2,5) else 112)
                r.checkpoint('jump')
                r.tick(1600)
                r.checkpoint('land')
                tap(r, 'KeyX')
                r.tick(320 if job in (2,5) else 112)
                r.checkpoint('attack')
                r.tick(1100)
                r.key('ArrowDown')
                tap(r, 'KeyC')
                r.checkpoint('back')
                s = play(job, r)
                self.assertGreater(s['move']['position'][0], s['start']['position'][0])
                self.assertEqual([s[k]['state'] for k in ['run','dash','idle','air','jump','land','attack','back']],
                                 [11,12,0,6,7,0,8,6])
                self.assertEqual(s['back']['jump_mode'], 1)
                self.assertGreater(s['jump']['position'][2], 0)
                if job in (2,5):
                    self.assertEqual(s['jump']['objects'][0]['index'], 22006)
                    self.assertLess(s['jump']['objects'][0]['velocity'][2], 0)
                    self.assertEqual(s['attack']['objects'][0]['index'], 22004)

    def test_z(self):
        """逐职业检查请求、技能扣费、同层实际命中、HP、浮空、冷却及收招。"""
        for job, state, skill in [(1,30,5),(2,20,4),(3,23,12),(4,20,1),(5,20,4)]:
            with self.subTest(job=job):
                r = Replay()
                r.events.append(dict(type='place', target=True, position=[554 if job==3 else 520,234,0]))
                r.checkpoint('start')
                tap(r, 'KeyZ')
                r.checkpoint('pressed')
                r.tick(624)
                r.checkpoint('hit')
                r.tick(1000)
                r.checkpoint('end')
                s = play(job, r, True)
                self.assertEqual((s['pressed']['state'],s['pressed']['z_skill']), (state,skill))
                self.assertTrue(s['pressed']['z_cooling'])
                self.assertLess(s['pressed']['mp'],s['start']['mp'])
                target = s['hit']['target']
                self.assertEqual(len(target['hits']),1)
                self.assertGreater(target['position'][2],0)
                self.assertEqual(target['maximum_hp']-target['hp']['value'], target['damage']['damage'])
                self.assertEqual(s['end']['state'],0)
                self.assertFalse(any(e['attached'] for e in s['end']['effects']))

    def test_projectiles(self):
        """远程目标接到一颗子弹的一份通知，验证方向、独立历史、收招、回收、下射。"""
        for job in (2,5):
            with self.subTest(job=job):
                r = Replay()
                r.events.append(dict(type='place',target=True,position=[720,234,0]))
                tap(r,'KeyX')
                r.tick(112)
                r.checkpoint('drawing')
                r.tick(112)
                r.checkpoint('before')
                fire = 256 if job==2 else 240
                r.tick(fire-224)
                r.checkpoint('spawn')
                r.tick(320-fire)
                r.checkpoint('shot')
                r.tick(256)
                r.checkpoint('contact')
                r.tick(400)
                r.checkpoint('expired')
                r.key('ArrowLeft')
                r.tick(64)
                r.key('ArrowLeft', False)
                r.key('ArrowDown')
                tap(r,'KeyX')
                r.tick(320)
                r.checkpoint('down')
                with tempfile.TemporaryDirectory() as folder:
                    for event in r.events:
                        if event.get('name') in ('spawn','down','contact'):
                            event.update(screenshot=str(Path(folder)/(event['name']+'.png')),actor_only=True)
                    s=play(job,r,True)
                self.assertTrue(s['drawing']['motion'].endswith('/attack1.ani'))
                self.assertAlmostEqual(s['drawing']['speed'],106.4 if job == 2 else 117.0,places=3)
                self.assertEqual(s['drawing']['objects'],[])
                self.assertTrue(s['before']['motion'].endswith('/attack1shootup.ani'))
                self.assertEqual(s['before']['objects'],[])
                spawn=s['spawn']
                self.assertEqual(spawn['objects'][0]['position'],[521,234,119] if job==2 else [519,234,104])
                flash=spawn['following'][0]
                self.assertEqual(flash['offset'],[86,0,117] if job==2 else [84,0,102])
                self.assertTrue(flash['path'].endswith('/uppistol.ani'))
                self.assertFalse(flash['mirrored'])
                self.assertFalse(s['contact']['following'])
                shot=s['shot']['objects'][0]
                self.assertEqual(shot['index'],22004)
                self.assertEqual(shot['hits'],[])
                self.assertGreater(shot['velocity'][0],0)
                hit=s['contact']['target']['object_hit']
                self.assertEqual((hit['id'],hit['hits'],hit['power']),(shot['id'],[2],25))
                self.assertTrue(hit['destroyed'])
                self.assertEqual(s['contact']['objects'],[])
                target=s['expired']['target']
                self.assertEqual(len(target['hits']),1)
                self.assertEqual(target['hits'][0]['attacker'],[1,shot['id']])
                self.assertLess(target['hp']['value'],target['maximum_hp'])
                self.assertEqual(s['expired']['objects'],[])
                flash=s['down']['following'][0]
                self.assertTrue(flash['mirrored'])
                self.assertTrue(flash['path'].endswith('/downpistol.ani'))
                self.assertEqual(flash['offset'],[-80,0,76] if job==2 else [-75,0,72])
                down=s['down']['objects'][0]
                self.assertNotEqual(down['id'],shot['id'])
                self.assertEqual(down['index'],22005)
                self.assertLess(down['velocity'][0],0)
                self.assertLess(down['velocity'][2],0)


    def test_combos(self):
        """连续输入直到最后一段，枪手各次射击有独立身份，跳射上限取默认武器表。"""
        for job, last in [(1,3),(2,1),(3,2),(4,3),(5,1)]:
            with self.subTest(job=job):
                r=Replay()
                for i in range(24):
                    tap(r,'KeyX')
                    r.tick(80)
                    r.checkpoint(f'x{i}')
                r.tick(1500)
                tap(r,'KeyC')
                r.tick(96)
                for i in range(15):
                    tap(r,'KeyX')
                    # 子类 1 的准备动作短于 80 毫秒，按同一步长保留中间姿态。
                    for step in range(5):
                        r.tick(16)
                        r.checkpoint(f'air{i}-{step}')
                states=play(job,r)
                indices={s['attack_index'] for s in states.values() if s['state']==8}
                self.assertEqual(indices,set(range(last+1)))
                # 31300 的子类 1 在 gunnerdefaultguninfo.etc 中为 6 次平射、5 次跳射。
                gunner=job in (2,5)
                self.assertEqual(max(s['jump_attack_count'] for s in states.values()),5 if gunner else 1)
                if gunner:
                    ids={o['id'] for k,s in states.items() if k.startswith('x') for o in s['objects']}
                    self.assertEqual(len(ids),6)
                    motions={s['motion'].split('/')[-1] for s in states.values()}
                    self.assertTrue({'attack2.ani','attack2shootup.ani','reload.ani',
                                     'jumpattack.ani','jumpattackready.ani','jumpattackend.ani'} <= motions)
                    shoot = {'jumpattackleft.ani','jumpattackright.ani'} if job==2 else {'jumpattackshoot.ani'}
                    self.assertTrue(shoot <= motions)
                    air={o['id'] for k,s in states.items() if k.startswith('air') for o in s['objects']}
                    self.assertEqual(len(air),5)
                    self.assertFalse(ids & air)

    def test_turn_after_shooting(self):
        """收招转身后仍由飞行中的对象命中，射手身份和方向不替换碰撞源。"""
        for job in (2,5):
            with self.subTest(job=job):
                r=Replay()
                # 31300 的普通弹飞行期较短，目标放在收招后仍能碰到的位置。
                r.events.append(dict(type='place',position=[334,234,0]))
                r.events.append(dict(type='place',target=True,position=[657,234,0]))
                tap(r,'KeyX')
                r.tick(592 if job == 2 else 576)
                r.checkpoint('flying')
                r.key('ArrowLeft')
                r.tick(96)
                r.checkpoint('contact')
                r.tick(120)
                r.checkpoint('expired')
                s=play(job,r,True)
                self.assertEqual(s['flying']['state'], 0)
                self.assertEqual(s['flying']['target']['hits'],[])
                hit=s['contact']
                self.assertEqual((hit['state'],hit['facing'],hit['paused']),(0,'Left',False))
                self.assertTrue(hit['target']['impacts'][0]['path'].endswith('/updefault.ani'))
                self.assertGreater(hit['target']['object_hit']['velocity'][0],0)
                self.assertEqual(hit['target']['object_hit']['id'],s['flying']['objects'][0]['id'])
                self.assertEqual(len(hit['target']['hits']),1)
                self.assertEqual(s['expired']['objects'],[])
