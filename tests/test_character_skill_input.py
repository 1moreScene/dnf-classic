"""原技能管理器完整查询，独立验证快捷键和最后一组设备绑定的输出。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_skill_input_exe import OriginalSkillInput
from test_character_skill_commands import command
from test_character_skills import skill_case
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_SKILL_INPUT_PROBE',ROOT/'target/town-review/debug/examples/skill_input_probe.exe'))


def binding(index):
    """显式来源设置上下文，每个绑定可区分，不从预期匹配结果生成。"""
    return dict(kind=index%4,group=index%3,key=index,suppressed_until_release=bool(index%2))


def context(rng,position):
    """生成有效注册技能、重复记录、快捷键及方向上下文。"""
    entries=[rng.choice([None,99]) for _ in range(position)]+[46,46]
    commands=[]
    for _ in range(rng.randrange(4)):
        item=command([[rng.randrange(9)] for _ in range(rng.randrange(1,4))]);item.update(enabled=bool(rng.getrandbits(1)),state=rng.randrange(3));commands.append(item)
    return dict(enabled=bool(rng.getrandbits(1)),blocked=bool(rng.getrandbits(1)),advantage=bool(rng.getrandbits(1)),commands=commands,
                collection=dict(entries=entries,shortcuts_pressed=[bool(rng.getrandbits(1)) for _ in range(6)],extended_shortcuts_pressed=[bool(rng.getrandbits(1)) for _ in range(6)],pending_skill=rng.choice([None,46,99])),
                environment=dict(owner=True,local=bool(rng.getrandbits(1)),input=rng.choice(['Left','Right','Stopped']),facing=rng.choice(['Left','Right']),ai=bool(rng.getrandbits(1)),bindings={index:binding(index+10) for index in range(9)},shortcuts=[[binding(30+bank*10+index) for index in range(6)] for bank in range(3)]),
                output=rng.choice([None,[],[binding(100)]]),queries=[404,46,46],cool_reduction=rng.choice([-1,0,1,100]),mp_reduction=rng.choice([-1,0,1,50]))


class SkillInputTests(unittest.TestCase):
    """输出预期由原消费者产生，不只根据技能自身命令叶函数推断。"""
    @classmethod
    def setUpClass(cls):
        """准备原完整查询与设备绑定输出存储。"""
        cls.original=OriginalSkillInput()

    def compare(self,cases):
        """逐次比较方向、优惠、待触发字段和原输出绑定。"""
        process=subprocess.run([str(PROBE)],input=json.dumps([skill_case()['data'],cases]).encode(),capture_output=True,timeout=60)
        if process.returncode:raise RuntimeError(process.stderr.decode())
        for index,(case,actual) in enumerate(zip(cases,json.loads(process.stdout))):
            expected=self.original.run_input(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/skill-input-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {index}; see skill-input-mismatch.json')

    def test_original_complete_input_with_shortcuts_and_pending_override(self):
        """六槽、扩展槽边界、无槽、重复记录和待触发优先覆盖；三种绑定表保持分离。"""
        rng=random.Random(0x56b360);cases=[context(rng,position) for position in [0,1,5,6,215,216,217,221,222] for _ in range(48)]
        self.compare(cases)

    def test_original_no_owner_and_empty_manager_preserve_pending(self):
        """无所有者时中性匹配保留中性方向；空管理器不消费待触发技能。"""
        rng=random.Random(0x56b538);cases=[]
        for count in (0,1,2,3):
            for _ in range(12):
                case=context(rng,0);case['environment'].update(owner=False,local=False);case['collection']['pending_skill']=99;case['commands']=case['commands'][:count];cases.append(case)
                case=context(rng,0);case['collection']['entries']=[];case['collection']['pending_skill']=46;cases.append(case)
        self.compare(cases)
