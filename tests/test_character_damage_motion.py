"""独立核对原受击动作累计、两个 PvP 消费者及实际 ETC 安装顺序。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_damage_motion_exe import OriginalDamageMotion,OriginalDamageMotionRules
from reference_pvf import Archive
from test_character_attack_info import source_tokens,f32_tree
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_DAMAGE_MOTION_PROBE',ROOT/'target/town-review/debug/examples/damage_motion_probe.exe'))
TAGS=dict(stuck='[pvp stuck bonus by damage motion time]',hit_recovery='[pvp hit recovery bonus by damage motion time]')


def source():
    """从独立状态出发，两组权重、单位和复位时间故意不同。"""
    return dict(state=dict(previous_category=-1,previous_time_ms=0,weighted_time_ms=[0,0],idle_time_ms=[0,0]),rules=dict(stuck=dict(weights=[1,1.2,.8],magnitude=2,time_unit_ms=1000,reset_after_ms=2000),hit_recovery=dict(weights=[1,1.3,.7],magnitude=3,time_unit_ms=500,reset_after_ms=1000)),operations=[])


class DamageMotionTests(unittest.TestCase):
    """期待状态来自完整原机器码，不在 Python 重写累计和公式。"""
    def probe(self,cases):
        """批量运行生产消费者，保留完整输入以便追查位级差异。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(result.returncode,0,result.stderr.decode());return json.loads(result.stdout)

    def compare(self,cases):
        """比较每次更新的原保护值、双精度返回、整数结果和时钟读取次数。"""
        original=OriginalDamageMotion()
        for index,(case,actual) in enumerate(zip(cases,self.probe(cases))):
            expected=original.run_motion(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/damage-motion-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {index}; see damage-motion-mismatch.json')

    def test_original_previous_motion_two_tracks_reset_boundary_and_mode(self):
        """达到门限即清零；空动作、禁用模式和重复时钟不可产生额外累计。"""
        cases=[]
        for mode in (None,0,3,4,5):
            for override in (0,1,2,-1):
                case=source();case['state'].update(weighted_time_ms=[333,777])
                for motion,time in [('Damage',100),('Damage',200),('Down',300),('Overturn',400),('Other',500),('Other',1500),('Other',2500),('Other',2501),(None,2600),('Damage',2700)]:
                    case['operations'].append(dict(context=dict(mode=mode,mode_override=override),current_motion=motion,clocks=[time]*3))
                cases.append(case)
        self.compare(cases)

    def test_original_ordered_clock_reads_precision_and_long_sequences(self):
        """53 位运算及每个 f32 写回点；覆盖负时钟、极大值、两组不同单位和暂停/恢复。"""
        rng=random.Random(0x4e1a00);cases=[]
        for _ in range(256):
            case=source();case['state'].update(previous_category=rng.randrange(-1,3),previous_time_ms=rng.choice([-2147483648,-1.125,0,1000.25,16777217,2147483647]),weighted_time_ms=[rng.uniform(-1e7,1e7),rng.uniform(-1e7,1e7)],idle_time_ms=[rng.uniform(-2000,4000),rng.uniform(-2000,4000)])
            for rule in case['rules'].values():rule.update(weights=[rng.uniform(-2,3) for _ in range(3)],magnitude=rng.uniform(-10,10),time_unit_ms=rng.choice([-1000,.01,3.7,1000,16777217]),reset_after_ms=rng.choice([-1.7,0,1000.75,2147483648]))
            for _ in range(16):case['operations'].append(dict(context=dict(mode=rng.choice([None,0,3,4,5]),mode_override=rng.choice([0,2,-1])),current_motion=rng.choice([None,'Other','Damage','Down','Overturn']),clocks=[rng.choice([-2147483648,-1,0,99,1000,16777217,2147483647]) for _ in range(3)]))
            cases.append(case)
        self.compare(cases)

    def test_original_rule_defaults_short_and_repeated_declarations(self):
        """原静态初值与两个六次读取块直接执行，短表覆盖为零且重复项顺序保留。"""
        declarations=[[],[('stuck',[])],[('hit_recovery',[1.7])]]
        for length in range(7):declarations.append([('stuck',[1,2,3,4,5,6]),('hit_recovery',[7,8,9,10,11,12]),('stuck',[.25,.5,.75,2,1000,2000][:length])])
        cases=[dict(parameters=list(('\n'.join(TAGS[key]+' '+' '.join(map(str,values)) for key,values in group)+'\n').encode())) for group in declarations]
        original=OriginalDamageMotionRules()
        for group,actual in zip(declarations,self.probe(cases)):self.assertEqual(f32_tree(actual),f32_tree(original.motion_parameters(group)))

    def test_original_zero_time_unit_and_truncated_reset_limit(self):
        """短声明可把单位写成零，不能以默认单位掩盖无穷/NaN；复位门先经过原 CRT 截断。"""
        cases=[]
        for weighted in (0,1,-1):
            for magnitude in (0,2,-2):
                case=source();case['state']['weighted_time_ms']=[weighted]*2
                for rule in case['rules'].values():rule.update(time_unit_ms=0,magnitude=magnitude,reset_after_ms=-.75)
                for motion in (None,'Other'):case['operations'].append(dict(context=dict(mode=4,mode_override=0),current_motion=motion,clocks=[0]*3))
                cases.append(case)
        self.compare(cases)

    def test_source_rules_use_runtime_pvf_and_last_declaration(self):
        """实际脚本有重复同名声明，不能只取首项或用测试里的示例数值代替。"""
        tokens=source_tokens(Archive.open(ROOT/'dnf-client/Script.pvf').read('etc/etcparameter.etc'));declarations=[]
        for index,token in enumerate(tokens):
            for key,tag in TAGS.items():
                if token==tag:declarations.append((key,[float(value) for value in tokens[index+1:index+7]]))
        actual=self.probe([dict(archive=str(ROOT/'dnf-client/Script.pvf'))])[0]
        self.assertEqual(f32_tree(actual),f32_tree(OriginalDamageMotionRules().motion_parameters(declarations)))
