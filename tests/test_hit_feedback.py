"""Python 驱动真实双角色控制器，验证普攻、上挑、暂停、命中去重和落地起身，不操作桌面。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from test_character_runtime import Replay
from test_ui_runtime import png
from viewport import SIZE

ROOT=Path(__file__).resolve().parents[1]
CLIENT=Path(os.environ.get('DNF_TEST_CLIENT',ROOT/'target/debug/dnf-client.exe'))
OUTPUT=ROOT/'artifacts/hit-feedback'


class HitReplay(Replay):
    """只提供按键、时间和测试初始位置，不能在回放中设置受击状态或伤害数值。"""
    def place(self,position,target=True,right=False):
        """独立测试布置对象位置与朝向，不改写地图或角色声明。"""
        self.events.append(dict(type='place',target=target,position=position,facing_right=right))

    def sample(self,milliseconds,images=()):
        """每十六毫秒采样一次同一真实运行时，避免长帧跳过碰撞或落地。"""
        for index in range(milliseconds//16):
            self.events.append(dict(type='tick',milliseconds=16))
            self.checkpoint(str((index+1)*16),dict(images).get((index+1)*16))

    def run_hit(self,name):
        """调用和窗口相同的控制器，将完整状态记录及选择的图像保存为可复核产物。"""
        OUTPUT.mkdir(parents=True,exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='dnf-hit-')as temporary:
            folder=Path(temporary)
            for event in self.events:
                if 'screenshot'in event:event['screenshot']=str(folder/Path(event['screenshot']).name)
            events=folder/'events.json';events.write_text(json.dumps(self.events),encoding='utf-8')
            p=subprocess.run([str(CLIENT),'--hit-test','--deterministic','--events',str(events),'--inspect'],cwd=ROOT,capture_output=True,timeout=90)
            if p.returncode:raise AssertionError(p.stderr.decode('utf-8'))
            self.check_screenshots()
            result=json.loads(p.stdout)
            (OUTPUT/(name+'.json')).write_bytes(p.stdout)
            for image in folder.glob('*.png'):
                shutil.copyfile(image,OUTPUT/(name+'-'+image.name))
            return result


class HitFeedbackTests(unittest.TestCase):
    """对实际对象、消息正文和可见图像作集成检查。"""
    def test_cancel_during_hit_pause_clears_finite_partial_pause(self):
        """命中暂停中 X 取消到 Z，原收状态边界结束有限部分暂停，动画与物理状态一致。"""
        replay=HitReplay();replay.place([520,234,0]);replay.key('KeyX');replay.key('KeyX',False)
        replay.tick(192);replay.checkpoint('before-cancel');replay.key('KeyZ');replay.key('KeyZ',False)
        for index in range(5):
            replay.tick(16);replay.checkpoint(str(index))
        replay.tick(1600);replay.checkpoint('finished')
        result=replay.run_hit('pause-cancel');states=result['checkpoints']
        self.assertTrue(states['before-cancel']['paused'])
        active=[states[str(index)] for index in range(5)]
        self.assertTrue(all(not v['paused'] and v['attack_state']==46 for v in active))
        self.assertGreater(len({v['frame'] for v in active}),1)
        self.assertEqual(result['actor']['state'],0)

    def test_forward_combo_cancel_backstep_during_hit_pause(self):
        """持续按住前方，在第二段前冲普攻命中暂停中取消后跳，左右两侧均必须向后移动。"""
        for left in (False,True):
            replay=HitReplay()
            if left:
                replay.place([530,234,0],target=False,right=False);replay.place([484,234,0],right=True)
            else:replay.place([520,234,0])
            replay.key('ArrowLeft' if left else 'ArrowRight');replay.key('KeyX');replay.key('KeyX',False)
            for _ in range(33):
                replay.tick(16);replay.key('KeyX');replay.key('KeyX',False)
            replay.checkpoint('before');replay.key('ArrowDown');replay.key('KeyC');replay.checkpoint('backstep')
            replay.tick(160);replay.checkpoint('air');replay.key('KeyC',False);replay.key('ArrowDown',False)
            replay.tick(1000);replay.checkpoint('landed')
            result=replay.run_hit('backstep-'+('left' if left else 'right'));states=result['checkpoints']
            before,backstep,air=(states[name] for name in ('before','backstep','air'))
            self.assertTrue(before['paused']);self.assertEqual(before['attack_index'],1)
            sign=1 if left else -1
            self.assertLess(sign*before['velocity'][0],0)
            self.assertEqual((backstep['state'],backstep['jump_mode']),(6,1))
            self.assertEqual(backstep['facing'],before['facing']);self.assertFalse(backstep['paused'])
            self.assertGreater(sign*backstep['velocity'][0],0)
            self.assertGreater(sign*(air['position'][0]-backstep['position'][0]),0)
            self.assertGreater(air['position'][2],0);self.assertEqual(states['landed']['state'],0)

    def test_normal_hit_pause_recovery_and_no_duplicate(self):
        """同段普攻只命中一次，停顿期间主体帧与目标位置不变化，硬直后实际恢复。"""
        replay=HitReplay();replay.place([520,234,0]);replay.key('KeyX');replay.key('KeyX',False);replay.sample(1600,[(192,'impact.png')])
        result=replay.run_hit('normal');states=list(result['checkpoints'].values())
        hits=[v for v in states if v['target']['hits']]
        self.assertTrue(hits)
        self.assertEqual(len(result['actor']['target']['hits']),1)
        frozen=sorted((v for v in hits if v['target']['paused']),key=lambda v:v['now_ms'])
        self.assertGreaterEqual(len(frozen),5)
        self.assertEqual(len({(v['frame'],v['target']['frame'],tuple(v['target']['position']))for v in frozen}),1)
        self.assertTrue(all(v['paused']for v in frozen))
        self.assertEqual(frozen[0]['target']['state'],3)
        # 默认装备 27900 的子类 2 取 CHR 第三行 [blow]、1.2。4C9960 读回已量化的倍率。
        import ctypes
        from test_hit_reaction import OriginalHitReaction
        f32 = ctypes.c_float
        scale = f32(int(100 * f32(1.2).value) * f32(0.01).value).value
        original = OriginalHitReaction().knockback(
            dict(kind=0, no_push=False, push_enabled=True, hit_scale=scale, recovery=600,
                 recovery_multiplier=1, damage_motion_bonus=0, attacker_recovery_reduction=0),
            dict(recovery_max=2000, delay_max_ms=500, delay_min_ms=0))
        self.assertEqual(frozen[0]['target']['recovery_duration_ms'], original['duration_ms'])
        self.assertGreater(result['actor']['target']['position'][0],520)
        self.assertEqual(result['actor']['target']['state'],0)

    def test_upper_launch_bounce_down_and_stand(self):
        """上挑使用真实技能和武器攻击框，完整经历浮空、落地反弹、倒地和起身。"""
        replay=HitReplay();replay.place([520,234,0]);replay.key('KeyZ');replay.key('KeyZ',False)
        replay.sample(2400,[(400,'air.png'),(1280,'down.png'),(2240,'standing.png')])
        result=replay.run_hit('upper');states=sorted(result['checkpoints'].values(),key=lambda s:s['now_ms']);targets=[v['target']for v in states]
        self.assertEqual(len(result['actor']['target']['hits']),1)
        self.assertEqual(states[0]['mp'],134)
        self.assertEqual(result['actor']['mp'],135)
        self.assertGreater(max(v['position'][2]for v in targets),50)
        phases=[]
        for v in targets:
            if v['state']==4 and (not phases or phases[-1]!=v['damage_phase']):phases.append(v['damage_phase'])
        self.assertEqual(phases,[0,1,2])
        self.assertTrue(any(v['state']==1 for v in targets))
        self.assertEqual(result['actor']['target']['state'],0)
        self.assertLess(abs(result['actor']['target']['position'][2]),1)
        image=OUTPUT/'upper-air.png';width,height,rows=png(image)
        self.assertEqual((width,height),SIZE)
        self.assertNotEqual(image.read_bytes(),(OUTPUT/'upper-down.png').read_bytes())

    def test_miss_behind_and_separate_y(self):
        """攻击前、目标在背后和纵向错开均不能靠距离或展示帧制造命中。"""
        for name,position in [('behind',[400,234,0]),('far',[750,234,0]),('different-y',[520,280,0])]:
            replay=HitReplay();replay.place(position);replay.key('KeyZ');replay.key('KeyZ',False);replay.sample(1000)
            result=replay.run_hit(name)
            self.assertEqual(result['actor']['target']['hits'],[],name)
            self.assertTrue(all(v['target']['state']==0 for v in result['checkpoints'].values()),name)

    def test_left_attack_and_reset_keep_weapon_collision(self):
        """左向通过同一局部框镜像；F2 同时重建两角色并重新装入装备碰撞。"""
        replay=HitReplay();replay.place([530,234,0],target=False,right=False);replay.place([484,234,0],right=True)
        replay.key('KeyX');replay.key('KeyX',False);replay.sample(1100);replay.checkpoint('left-completed')
        replay.key('F2');replay.key('F2',False);replay.checkpoint('reset');replay.place([520,234,0]);replay.key('KeyX');replay.key('KeyX',False);replay.tick(1000);replay.checkpoint('right-completed')
        result=replay.run_hit('mirror-reset');left=result['checkpoints']['left-completed']['target']
        self.assertEqual(len(left['hits']),1);self.assertLess(left['position'][0],484)
        self.assertEqual(result['checkpoints']['reset']['target']['hits'],[])
        self.assertEqual(len(result['checkpoints']['right-completed']['target']['hits']),1)

    def test_default_placement_can_be_hit(self):
        """新入口的默认布置可以直接按 X 命中，无需测试专用位置事件。"""
        replay=HitReplay();replay.key('KeyX');replay.key('KeyX',False);replay.sample(1000)
        result=replay.run_hit('default')
        self.assertEqual(len(result['actor']['target']['hits']),1)

    def test_three_normal_attacks_reset_history_and_launch(self):
        """每次实际安装下一段 ATK 才清历史，第三段按原 ATK 浮空，后续连续帧不能重复命中。"""
        replay=HitReplay();replay.place([520,234,0]);replay.key('KeyX');replay.key('KeyX',False)
        for index in range(70):
            replay.tick(16);replay.key('KeyX');replay.checkpoint(str(index));replay.key('KeyX',False)
        replay.tick(2400);replay.checkpoint('finished')
        result=replay.run_hit('three-attacks');states=result['checkpoints'].values()
        self.assertEqual({v['attack_index']for v in states},{0,1,2})
        self.assertEqual(len(result['actor']['target']['hits']),3)
        self.assertTrue(any(v['target']['state']==4 and v['target']['position'][2]>0 for v in states))
        self.assertEqual(result['actor']['target']['state'],0)


if __name__=='__main__':unittest.main()
