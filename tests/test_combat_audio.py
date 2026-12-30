"""真实角色输入、动作通知、声音归属和音频资源清单的联合回放。"""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from test_job_actions import CLIENT, ROOT, Replay, tap


def commands(job, replay, hit=False):
    """实际角色动作走生产场景的声音分派。只移除属于组 1、16 的脚步循环。"""
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder)/'events.json'
        path.write_text(json.dumps(replay.events), encoding='utf8')
        output = subprocess.check_output([CLIENT, '--hit-test' if hit else '--action-test',
                                          '--deterministic', '--job', str(job), '--events', path, '--inspect'],
                                         cwd=ROOT, timeout=90)
    return [c['Play'] for c in json.loads(output)['audio']['commands']
            if 'Play' in c and not c['Play']['tag'].endswith('_LOOP')]


def tags(job, replay):
    """只抽取标签，保留原顺序和重复请求。"""
    return [item['tag'] for item in commands(job,replay)]


NORMAL = ['R_SM_ATK R_STICKA', 'R_FT_ATK R_KNUCKLEA', 'GUN_DRAW1 GUN_GRAB G_SMALLGUNA',
          'R_WZ_ATK R_POLE', 'R_PR_ATK_01 R_PUNCH12', 'GUN_DRAW1 GUN_GRAB G_SMALLGUNA']
UPPER = ['SM_UPPER_SLASH UPPER_SLASH_01 R_STICKA', 'FT_UPPER_READY R_KNUCKLEB FT_UPPER_SWING SWING_UPPER',
         'R_GN_JACKSPIKE JACKSPIKE_SWING', 'WZ_PRE_HEAVENHIT HEAVEN_HIT_MOVE HEAVEN_HIT WZ_HEAVEN_HIT',
         'PR_ANTIAIR AUPPER_CRASH', 'R_FG_MROSE JACKSPIKE_SWING']
DASH = ['SM_THRUST STICKB_01', 'R_FT_PAM_BREAST', 'R_GN_SLIDING SLIDING', 'WZ_DASH_ATK R_POLE WZ_DASH_FALL',
        'PR_DATK SUPPER_01', 'R_FG_SLIDING SLIDING']
JUMP = ['SM_JUMP R_SM_JUMP_ATK R_STICKA', 'FT_JUMP R_FT_KICK_JUMP JUMP_KICK R_FT_KICK_JUMP',
        'GN_JUMP GUN_DRAW3 G_SMALLGUNA', 'WZ_JUMP WZ_JUMP_ATK R_POLE', 'PR_JUMP PR_JATK_01 R_CROSS',
        'FG_JUMP GUN_DRAW3 G_SMALLGUNA']
BACK = ['SM_BACKSTEP','FT_BACKSTEP','GN_BACK_STEP','WZ_BACKSTEP','PR_BSTEP','FG_BSTEP']


class CombatAudio(unittest.TestCase):
    """逐职业覆盖空挥、命中、续段、技能恢复、跳攻、滑铲与后跳。"""

    def test_actions(self):
        """X、Z、X 确认临时替换恢复，随后按顺序检查跑攻、跳攻、后跳的实际标签。"""
        mounted = set()
        for name in ('audio-resources.json', 'combat-audio.json', 'default-weapon-audio.json',
                     'gunner-skill-audio.json'):
            mounted.update(json.loads((ROOT/'dnf-client'/name).read_bytes())['tags'])
        for job in range(6):
            with self.subTest(job=job):
                r = Replay()
                for key in ('KeyX','KeyZ','KeyX'):
                    tap(r,key)
                    r.tick(1700)
                r.key('ArrowRight')
                r.tick(96)
                r.key('ArrowRight',False)
                r.tick(48)
                r.key('ArrowRight')
                r.tick(80)
                tap(r,'KeyX')
                r.key('ArrowRight',False)
                r.tick(1600)
                tap(r,'KeyC')
                r.tick(160)
                tap(r,'KeyX')
                r.tick(1600)
                r.key('ArrowDown')
                tap(r,'KeyC')
                r.tick(1000)
                actual = tags(job,r)
                self.assertEqual(set(actual)-mounted, set())
                holster = ' GUN_IN' if job in (2, 5) else ''
                normal = NORMAL[job] + holster
                expected = [normal, UPPER[job], normal, DASH[job],
                            'JUMP_START', JUMP[job], 'JUMP_END' + holster, 'JUMP_START', BACK[job], 'JUMP_END']
                self.assertEqual(actual, ' '.join(expected).split())

    def test_combos(self):
        """连续按 X 到末段。圣职者首帧不因调速再入，枪手只在末发切换开火声并进入装填。"""
        shots = 'G_SMALLGUNA G_SMALLGUNA G_SMALLGUNA G_SMALLGUNA GUN_DRAW1 GUN_GRAB G_SMALLGUNB'
        ends = [NORMAL[0]+' '+NORMAL[0], 'R_FT_ATK R_KNUCKLEB R_FT_ATK R_KNUCKLEB R_FT_KICK_AX KICK_AX',
                shots+' R_GN_FINAL_SHOT GUN_IN', 'R_WZ_ATK R_POLE R_WZ_LAST_ATK R_POLE',
                'R_PR_ATK_02 PUNCH3 PR_3ATK DUPPER PR_4ATK0 R_CROSS AUPPER_CRASH', shots+' R_FG_FINALSHOT GUN_IN']
        for job in range(6):
            with self.subTest(job=job):
                r = Replay()
                for _ in range(20):
                    tap(r,'KeyX')
                    r.tick(80)
                r.tick(1500)
                actual = tags(job,r)
                first = (NORMAL[job]+' '+ends[job]).split()
                self.assertEqual(actual[:len(first)], first)
                if job in (2,3,4,5):
                    self.assertEqual(actual, first)

    def test_hits(self):
        """成功一次才有一份命中声，子弹经 4498C0，目标受击声来自另一个对象。"""
        hits = ['R_STICKA_HIT','R_KNUCKLEA_HIT','R_GUN_HIT','R_POLE_HIT','R_PUNCH12_HIT','R_GUN_HIT']
        skills = ['R_STICKA_HIT','R_KNUCKLEB_HIT','JACKSPIKE_HIT','R_POLE_HIT','R_CROSS_HIT','JACKSPIKE_HIT']
        for job, prefix in enumerate(('SM','FT','GN','WZ','PR','FG')):
            for key, sound in [('KeyX',hits[job]),('KeyZ',skills[job])]:
                with self.subTest(job=job, key=key):
                    r = Replay()
                    x = 630 if job in (2,5) and key == 'KeyX' else 554 if job==3 and key=='KeyZ' else 520
                    r.events.append(dict(type='place',target=True,position=[x,234,0]))
                    tap(r,key)
                    r.tick(1700)
                    output = commands(job,r,True)
                    group = 'Interface' if sound=='R_GUN_HIT' else {'Object':[1,-1]}
                    self.assertEqual([item['group'] for item in output if item['tag']==sound], [group])
                    self.assertEqual([item['group'] for item in output if item['tag']==f'R_{prefix}_DMG'],
                                     [{'Object':[1,-1]}])

    def test_dash_jump_hits(self):
        """跑攻和跳攻的接触音分别取各自资料，魔法师跑攻命中和失衡互斥。"""
        dash = ['STICKB_HIT_01','SHOULDER_HIT','R_SLIDING_HIT','R_POLE_HIT','SUPPER_HIT_01','R_SLIDING_HIT']
        jump = ['R_STICKA_HIT','JUMP_KICK_HIT','R_GUN_HIT','R_POLE_HIT','R_CROSS_HIT','R_GUN_HIT']
        for job in range(6):
            for running, sound in [(True,dash[job]),(False,jump[job])]:
                with self.subTest(job=job,running=running):
                    r = Replay()
                    if running:
                        tap(r,'ArrowRight')
                        r.tick(80)
                        r.key('ArrowRight')
                        r.tick(64)
                        x = 602 if job in (2,5) else 558
                    else:
                        tap(r,'KeyC')
                        # 魔法师在下降阶段起手，跳攻击中地面目标。
                        r.tick(515 if job==3 else 110)
                        x = 660 if job in (2,5) else 550 if job==3 else 515
                    r.events.append(dict(type='place',target=True,position=[x,234,0]))
                    tap(r,'KeyX')
                    r.key('ArrowRight',False)
                    r.tick(1750)
                    output = [item['tag'] for item in commands(job,r,True)]
                    self.assertEqual(output.count(sound),1,output)
                    if running and job==3:
                        self.assertEqual(output.count('WZ_DASH_HIT'),1)
                        self.assertNotIn('WZ_DASH_FALL',output)

    def test_slide_timer(self):
        """滑铲准备时只有语音。越过 150 毫秒并在相同时刻再次更新，滑行声仍只有一次。"""
        for job in (2,5):
            r = Replay()
            tap(r,'ArrowRight')
            r.tick(80)
            r.key('ArrowRight')
            r.tick(64)
            tap(r,'KeyX')
            r.tick(149)
            self.assertEqual(tags(job,r), DASH[job].split()[:1])
            r.tick(1)
            r.key('ArrowRight',False)
            self.assertEqual(tags(job,r), DASH[job].split())
