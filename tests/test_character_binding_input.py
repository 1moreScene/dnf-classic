"""原设备绑定全函数比较：扫描码、修饰、组门、虚拟来源及跨帧松键抑制。"""
from __future__ import annotations
import copy
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_binding_input_exe import OriginalBindingInput
from reference_character_bindings_exe import OriginalCharacterBindings
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_BINDING_INPUT_PROBE',ROOT/'target/town-review/debug/examples/binding_input_probe.exe'))


def keyboard():
    """设备状态由用例明确输入，当前与上一帧不依赖系统时钟或自动重复。"""
    return dict(enabled=True,window_active=True,current_scan_codes=[],previous_scan_codes=[],extended_keys=[])


def frame():
    """提供原设备 getter 所需上下文，不在 Python 生成匹配结果。"""
    return dict(primary=keyboard(),secondary=None,disabled_groups=[0]*4,virtual_input=False,
                virtual_source_present=False,virtual_keys=[],mouse_buttons=[False,False])


class CharacterBindingInputTests(unittest.TestCase):
    """绑定到历史之前的公共门控独立比较，不以指令匹配测试代替物理键输入测试。"""
    @classmethod
    def setUpClass(cls):
        """准备原映像，每次用例重新构建设备资料和绑定的初始状态。"""
        cls.original=OriginalBindingInput();cls.codes=cls.original.scan_codes()

    def probe(self,cases):
        """运行实际 Rust 设备绑定消费者并保留跨帧抑制位。"""
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());return json.loads(process.stdout)

    def compare(self,cases):
        """原实际 AL 和记录内抑制位共同作为期待值，首个差异记录完整可复现上下文。"""
        output=self.probe(cases)['traces']
        self.assertEqual(len(output),len(cases))
        for index,(case,actual) in enumerate(zip(cases,output)):
            expected=self.original.run(case)
            if actual!=expected:
                (ROOT/'artifacts/character-actions/binding-input-failure.json').write_text(json.dumps(dict(case=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
                self.fail(f'case {index}: {actual} != {expected}; see artifacts/character-actions/binding-input-failure.json')

    def test_original_table_default_bindings_and_platform_names(self):
        """全 109 项与原 BCE900 比较，Z/X/C 原编号通过完整角色初始化函数交叉核对。"""
        output=self.probe([]);self.assertEqual(output['scan_codes'],self.codes)
        bindings=OriginalCharacterBindings().initialize()['physical_keys']
        self.assertEqual([(int(logical),value['group'],value['key']) for logical,value in output['bindings'].items()],bindings)
        names=dict(output['names']);self.assertEqual([names[name] for name in ('KeyZ','KeyX','KeyC')],[bindings[index][2] for index in (4,5,6)])
        self.assertEqual([self.codes[names[name]] for name in ('KeyZ','KeyX','KeyC')],[0x2c,0x2d,0x2e])

    def test_modifiers_groups_secondary_and_virtual_source(self):
        """原 Alt/Ctrl 要求单次按下，Shift 要求按住；第二设备、鼠标和虚拟输入分支互相独立。"""
        cases=[]
        for kind,group,device,virtual,suppressed in itertools.product(range(5),range(5),(0,1,2),(False,True),(False,True)):
            current=frame();current['virtual_input']=virtual;current['virtual_source_present']=True;current['virtual_keys']=[78]
            current['primary'].update(current_scan_codes=[self.codes[index] for index in (78,7,10,4)],previous_scan_codes=[self.codes[10]])
            current['secondary']=copy.deepcopy(current['primary']) if device==1 else None
            if device==2:current['primary']['enabled']=False
            current['mouse_buttons']=[True,False]
            cases.append(dict(binding=dict(kind=kind,group=group,key=78,suppressed_until_release=suppressed),frames=[current]))
        self.compare(cases)

    def test_disabled_group_requires_release_before_reactivation(self):
        """组禁用时即使先前未按住也设置抑制；重新允许仍按住不得立即恢复，松键后再按可用。"""
        cases=[]
        for key in (0,1,2,3,78,80,109,134):
            first=frame();first['disabled_groups'][0]=1
            held=frame();held['secondary']=keyboard()
            if key<109:
                held['primary']['current_scan_codes']=[self.codes[key]]
            else:held['secondary']['extended_keys']=[key]
            released=frame()
            cases.append(dict(binding=dict(kind=0,group=0,key=key,suppressed_until_release=False),frames=[first,held,held,released,held]))
        self.compare(cases)

    def test_random_device_and_gate_sequences(self):
        """固定种子覆盖当前/上一帧、窗口激活、扩展设备和虚拟路径期间保留抑制位。"""
        cases=[];rng=random.Random(0xb46fb0)
        for _ in range(900):
            key=rng.randrange(145);frames=[]
            for _ in range(4):
                current=frame();active=rng.choice([False,True])
                current.update(disabled_groups=[rng.choice([0,0,1,0xffffffff]) for _ in range(4)],virtual_input=rng.choice([False,True]),
                               virtual_source_present=rng.choice([False,True]),virtual_keys=rng.sample(range(145),30),mouse_buttons=[rng.choice([False,True]) for _ in range(2)])
                for side in ('primary','secondary'):
                    state=keyboard();state.update(enabled=rng.choice([False,True]),window_active=active,
                        current_scan_codes=rng.sample(range(256),35),previous_scan_codes=rng.sample(range(256),35),extended_keys=rng.sample(range(109,145),10))
                    if key<109 and rng.choice([False,True]):state['current_scan_codes'].append(self.codes[key])
                    current[side]=state
                if rng.choice([False,True]):current['secondary']=None
                frames.append(current)
            cases.append(dict(binding=dict(kind=rng.randrange(5),group=rng.randrange(5),key=key,suppressed_until_release=rng.choice([False,True])),frames=frames))
        self.compare(cases)
