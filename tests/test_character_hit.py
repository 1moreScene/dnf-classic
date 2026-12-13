"""实际角色组合的命中/HP/死亡验收；原数值和回调全链分别由对应机器码测试覆盖。"""
import json
import subprocess
import unittest
from reference_death_entry_exe import OriginalDeathEntry
from test_character_action_entry import source,request
from test_pvf import ROOT


class CharacterHitTests(unittest.TestCase):
    """加载真实 CHR、ANI、ATK 和伤害规则，不打开窗口。"""
    @classmethod
    def setUpClass(cls):
        """显式边界刺激只属于测试，不给游戏默认数据添加装备或伤害。"""
        base=dict(stuck=False,controlling=True,protected=False,armor=False,guard=None,hp=None,absolute_damage=None,ignore_armor=None,advance_ms=3000)
        cls.cases=[base|value for value in ({},{'stuck':True},{'protected':True},{'armor':True},{'guard':0},{'guard':50},
            {'controlling':False},{'hp':1,'absolute_damage':100},{'hp':1,'absolute_damage':100,'armor':True},
            {'armor':True,'ignore_armor':1},{'hp':0})]
        result=subprocess.run([str(ROOT/'target/debug/examples/character_hit_probe.exe')],input=json.dumps(cls.cases).encode(),capture_output=True,cwd=ROOT,timeout=60)
        if result.returncode:raise RuntimeError(result.stderr.decode())
        cls.values=json.loads(result.stdout)
        (ROOT/'artifacts/hit-receive/character-hit-integration.json').write_text(json.dumps(dict(cases=cls.cases,results=cls.values),indent=2),encoding='utf-8')

    def test_callbacks_control_stuck_and_defense(self):
        """六回调完整执行；STUCK、非控制目标不自行扣血，防御/霸体抑制对应反应。"""
        for index,value in enumerate(self.values):
            self.assertEqual(value['callbacks'],['AttackerBefore','TargetBefore','Attacker','Target','AttackerAfter','TargetAfter'])
            self.assertEqual(value['received']['hp']['synchronization_started_ms'],-1)
            if index in (1,6):
                self.assertIsNone(value['damage']);self.assertEqual(value['received']['hp']['value'],180);self.assertIsNone(value['received']['pending'])
            if index in (3,4,5):self.assertIsNone(value['received']['pending'])
            if index in (2,4):self.assertEqual(value['damage']['damage'],0)
        self.assertEqual(len(self.values[0]['defense_queries']),3)
        self.assertEqual(len(self.values[1]['defense_queries']),1)
        self.assertEqual(len(self.values[6]['defense_queries']),2)
        self.assertEqual(self.values[0]['received']['pending']['state'],3)
        self.assertEqual(self.values[9]['received']['pending']['state'],3)
        self.assertGreater(self.values[0]['damage']['damage'],0)

    def test_fatal_hit_and_death_preserve_body_and_stop_actions(self):
        """致死通知先于实际写入，落地后死亡保留已停住的 ANI，不起身或重新开始。"""
        for index in (7,8,10):
            value=self.values[index];final=value['final'];states=[step['state'] for step in value['transitions']]
            self.assertIn(4,states);self.assertEqual(states[-1],5)
            self.assertEqual(final['hp']['value'],0);self.assertTrue(final['hp']['dead']);self.assertTrue(final['paused'])
            self.assertFalse(final['hit_enabled']);self.assertFalse(final['attack_enabled']);self.assertEqual(final['velocity'][:2],[0,0])
            self.assertEqual(final['frame'],value['transitions'][-1]['frame']);self.assertEqual(final['motion'],value['transitions'][-2]['motion'])
            self.assertEqual(final['death_outputs'],[{'Sound':'SM_DIE'},{'HitEnabled':False},{'AttackEnabled':False}])
        outputs=self.values[7]['received']['hp_outputs'];names=[next(iter(value)) if isinstance(value,dict) else value for value in outputs]
        self.assertLess(names.index('Synchronize'),names.index('Dead'))

    def test_hp_body_and_remote_assignment(self):
        """原十二字节正文写实际 HP；接收不回显同步通知。"""
        for value in self.values:
            self.assertEqual(value['packet'],[2,0,1,0,17,0,0,0,0,0,0,0]);self.assertEqual(value['remote']['hp']['value'],17)
            self.assertFalse(any(isinstance(event,dict) and 'Synchronize' in event for event in value['remote']['hp_outputs']))

    def test_native_death_entry_current_body_and_vertical_physics(self):
        """原完整入口的无附加消费者路径：动作输出相同，主体不替换、不重启，竖直运动保留。"""
        original=OriginalDeathEntry()
        for height,velocity in [(0,0),(50,-150),(100,200)]:
            case=source();case['requests']=[request(5,[1])];case['environment']['event_slots']=[]
            case['physics']['axes'][2].update(position=height,velocity=velocity)
            value=original.run_entry(case)[0]
            self.assertEqual(value['actor']['state'],self.values[7]['final']['state']);self.assertEqual(value['body'],case['environment']['body'])
            self.assertNotIn(['restart_body'],value['calls']);self.assertIn(['pause_body',True],value['calls'])
            self.assertEqual(value['physics']['state']['axes'][2]['velocity'],velocity)
            calls=value['calls'];sound=calls.index(['attack_sound','SM_DIE']);hit=calls.index(['hit_enabled',False]);attack=calls.index(['attack_enabled',False])
            self.assertLess(sound,hit);self.assertLess(hit,attack)


if __name__=='__main__':unittest.main()
