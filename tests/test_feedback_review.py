"""六职业双向命中与交叉职业接收回放，使用真实客户端、地图和本机同版本 EXE。"""
import json
import unittest
from itertools import groupby
from test_hit_feedback import HitReplay, OUTPUT
from test_job_actions import play, tap
from test_hit_reaction import OriginalHitReaction


def original_wall(original, start, current, speed):
    """执行 4CC756 到 4CC7D5，保留保护整数读写和原 522130 物理写入。"""
    from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBP, UC_X86_REG_ESP
    original.prepare()
    original.case['physics']['axes'][0]['position'] = current
    original.write_i(original.physics+0xdc,4)
    original.write_i(original.actor+0x1fd0,start)
    original.protect(original.actor+0x1fc0,speed)
    cpu=original.cpu
    frame=0x20b9e00
    cpu.reg_write(UC_X86_REG_ESI,original.actor)
    cpu.reg_write(UC_X86_REG_EBP,frame)
    cpu.reg_write(UC_X86_REG_ESP,frame-0x200)
    cpu.emu_start(0x4cc756,0x4cc7d5,count=10000)
    saved=original.call(0x402180,[],receiver=original.actor+0x1fc0)
    actual=original.snapshot_control(original.case['physics'])['state']['axes'][0]['velocity']
    return saved,actual,original.read_i(original.actor+0x1fd0)


def setup(action, job, sign=1):
    """选择房间内固定位置，远程射击避开拔枪动作自身的近身框。"""
    r = HitReplay()
    x = 474 if sign == 1 else 690
    distance = {'dash':135, 'jump':160 if job in (2,5) else 65,
                'down':142, 'shot':135}.get(action,60)
    r.place([x,234,0],False,sign==1)
    r.place([x+sign*distance,234,0],True,sign<0)
    if action=='dash':
        key = 'ArrowRight' if sign==1 else 'ArrowLeft'
        tap(r,key)
        r.tick(48)
        r.key(key)
        r.tick(80)
    if action=='jump':
        tap(r,'KeyC')
        r.tick(480 if job==3 else 160)
    if action=='down':
        r.key('ArrowDown')
    tap(r,'KeyZ' if action=='z' else 'KeyX')
    if action=='dash':
        r.key(key,False)
    return r


def samples(r, count, combo_frames=0):
    """只在指定帧数内重复按键，避免收招后又开始下一轮普攻。"""
    for i in range(count):
        if i:
            r.tick(16)
            if i<combo_frames and i%3==0:
                tap(r,'KeyX')
        r.checkpoint(f'{i:03d}')
    r.tick(2200)
    r.checkpoint('end')


def report(name, data):
    """保留各次命中源、双方停顿与目标状态，方便与录像对时。"""
    OUTPUT.mkdir(exist_ok=True,parents=True)
    (OUTPUT/(name+'.json')).write_text(json.dumps(data,indent=2,ensure_ascii=False),encoding='utf8')


class FeedbackReview(unittest.TestCase):
    """使用实际空栏武器与初始职业属性，固定测试时钟。"""

    def contacts(self, frames, sign):
        """每个新通知必须与伤害、特效、暂停和回调相符，物体独立于父角色。"""
        events=[]
        previous=0
        last_hp=frames[0]['target']['maximum_hp']
        for i,frame in enumerate(frames):
            t=frame['target']
            if len(t['hits'])==previous:
                continue
            previous+=1
            self.assertEqual(len(t['hits']),previous)
            self.assertFalse(t['hits'][-1]['stuck'])
            self.assertEqual(t['callbacks'],['AttackerBefore','TargetBefore','Attacker','Target',
                                             'AttackerAfter','TargetAfter'])
            self.assertEqual(last_hp-t['hp']['value'],t['damage']['damage'])
            last_hp=t['hp']['value']
            self.assertGreater(t['damage']['damage'],0)
            projectile=t['hits'][-1]['attacker'][0]==1
            # 4F8B90 的本体自动方向看接触时的位置。初装天击前移后会越过目标。
            direction=sign
            if not projectile and (t['position'][0]-frame['position'][0])*sign < 0:
                direction=-sign
            if projectile and t['state']==4:
                # BulletAutomatic.atk 有 [lift up] 150，没有 [push aside]。追击空中目标时走状态四。
                self.assertEqual(t['velocity'][0],0)
                self.assertGreater(t['velocity'][2],0)
            else:
                self.assertGreater(t['velocity'][0]*direction,0)
            self.assertTrue(t['impacts'])
            self.assertEqual(t['impacts'][-1]['mirrored'],direction<0)
            self.assertEqual(t['last_hit_ms'],frame['now_ms'])
            self.assertTrue(t['paused'])
            if projectile:
                self.assertFalse(frame['paused'])
                self.assertEqual(t['hits'][-1]['attacker'][1],t['object_hit']['id'])
                self.assertEqual(t['object_hit']['hits'],[2])
                if len(frames[-1]['target']['hits'])==1:
                    self.assertTrue(t['object_hit']['destroyed'])
                # 31300 子类 1 的 BulletAutomatic 和 JumpBulletAutomatic 的 [hit info] 均为 10。
                self.assertEqual(t['pause_until']-frame['now_ms'],10)
            else:
                self.assertEqual(frame['pause_until'],t['pause_until'])
            for later in frames[i+1:]:
                if later['now_ms']>=t['pause_until']:
                    break
                self.assertEqual(later['target']['position'],t['position'])
                self.assertEqual(later['target']['frame'],t['frame'])
                if not projectile:
                    self.assertEqual(later['position'],frame['position'])
                    self.assertEqual(later['frame'],frame['frame'])
            # 普通弹先安装本次射击光效，随后还有溅血。多段追击时过滤上一击残留的本体光效。
            impact=next((v for v in reversed(t['impacts']) if v['path'].endswith('default.ani')),
                        t['impacts'][0]) if projectile else t['impacts'][0]
            events.append(dict(at=frame['now_ms'],state=t['state'],phase=t['damage_phase'],
                               motion=t['motion'],attack_index=frame['attack_index'],
                               damage=t['damage']['damage'],source=t['hits'][-1]['attacker'],
                               pause=t['pause_until']-frame['now_ms'],impact=impact['path']))
        self.assertEqual(frames[-1]['target']['state'],0)
        self.assertFalse(frames[-1]['target']['impacts'])
        self.assertFalse(frames[-1]['target']['paused'])
        return events

    def test_cross_job_launch(self):
        """36 组 Z 交叉配对，目标必须使用自己的动作，覆盖浮空、反弹、倒地、起身。"""
        result={}
        for job in range(6):
            for target in range(6):
                with self.subTest(job=job,target=target):
                    r=setup('z',job)
                    samples(r,160)
                    frames=list(play(job,r,True,target).values())
                    events=self.contacts(frames,1)
                    self.assertEqual(len(events),1)
                    # 4DABF0 的 27900 和 33300 分别取 CHR [weapon hit info] 子类 2 和 1。
                    self.assertEqual(events[0]['pause'],[100,110,150,100,90,150][job])
                    self.assertGreater(max(v['target']['position'][2] for v in frames),0)
                    self.assertEqual(frames[0]['target']['job'],target)
                    changes=[k for k,_ in groupby((v['target']['state'],v['target']['damage_phase'])
                                                  for v in frames)]
                    self.assertEqual(changes,[(0,0),(4,0),(4,1),(4,2),(1,2),(0,2)])
                    result[f'{job}-{target}']=events[0]
        for pair,event in result.items():
            self.assertEqual(event['motion'],result[pair[-1]+'-'+pair[-1]]['motion'])
        report('cross-job-z',result)

    def test_mirrored_actions(self):
        """逐段比较两侧普攻连段、跑攻、跳攻及射击。额外检查所有职业的左向 Z。"""
        result={}
        for job in range(6):
            actions=['combo','dash','jump','z']
            if job in (2,5):
                actions+=['shot','down']
            for action in actions:
                with self.subTest(job=job,action=action):
                    sides=[]
                    for sign in (1,-1):
                        r=setup(action,job,sign)
                        combo_frames=60 if job in (0,1) else 100
                        samples(r,105 if action=='combo' else 65,combo_frames if action=='combo' else 0)
                        events=self.contacts(list(play(job,r,True).values()),sign)
                        if action=='combo':
                            self.assertEqual([v['attack_index'] for v in events if v['source'][0]==0],
                                             list(range([3,4,2,3,4,2][job])))
                            # 女枪在此距离拔枪和六枚普通弹均命中，分别核对实例和连段。
                            self.assertEqual([v['source'][1] for v in events if v['source'][0]==1],
                                             list(range(1,7)) if job==5 else [])
                        else:
                            self.assertEqual(len(events),1)
                        if job in (2,5) and action in ('shot','jump','down'):
                            self.assertTrue(events[0]['impact'].endswith(
                                '/updefault.ani' if action=='shot' else '/downdefault.ani'))
                        sides.append(events)
                    self.assertEqual(*sides)
                    result[f'{job}-{action}']=sides[0]
        report('mirrored-actions',result)

    def test_wall(self):
        """先移动再撞墙和起点已贴墙的两条原指令路径，比较实际速度和落地后位置。"""
        for x in (780,839):
            r=HitReplay()
            r.place([x-60,234,0],False,True)
            r.place([x,234,0])
            tap(r,'KeyZ')
            samples(r,135)
            frames=[c['target'] for c in play(2,r,True).values()]
            first=next(t for t in frames if t['hits'])
            wall=next(t for t in frames if t['hits'] and t['position'][0]==839)
            speed=int(first['velocity'][0])
            saved,velocity,origin=original_wall(OriginalHitReaction(),x,839,speed)
            self.assertEqual(wall['velocity'][0],velocity if origin==-1 else saved)
            if x<839:
                self.assertLess(velocity,0)
                self.assertLess(frames[-1]['position'][0],839)
            else:
                self.assertEqual(frames[-1]['position'][0],839)
            self.assertEqual(frames[-1]['state'],0)

    def test_reset_and_miss(self):
        """跨职业命中后重建并纵向错开，旧的特效、通知与命中框不能出现在下一次攻击。"""
        r=setup('z',1)
        r.tick(288)
        r.checkpoint('before')
        tap(r,'F2')
        r.checkpoint('reset')
        r.place([534,300,0])
        tap(r,'KeyZ')
        r.tick(560)
        r.checkpoint('miss')
        frames=play(1,r,True,5)
        self.assertTrue(frames['before']['target']['impacts'])
        for key in ('reset','miss'):
            t=frames[key]['target']
            self.assertEqual((frames[key]['job'],t['job']),(1,5))
            self.assertEqual(t['hits'],[])
            self.assertEqual(t['impacts'],[])
            self.assertFalse(t['paused'])
            self.assertEqual(t['hp']['value'],t['maximum_hp'])
        self.assertTrue(frames['miss']['z_cooling'])
