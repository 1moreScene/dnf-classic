"""执行原安装分支和两个完整技能指令函数，不用 Rust 的预期数据反向决定原分支。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_pvf import Archive
from reference_skill_commands_exe import OriginalSkillCommands
from test_character_skills import skill_case
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_SKILL_COMMANDS_PROBE',ROOT/'target/town-review/debug/examples/skill_commands_probe.exe'))


def command(groups=()):
    """来源结构的有效测试值，不作为游戏缺省值写进实现。"""
    return dict(units=[dict(keys=list(keys),hold_ms=0,interval_ms=300) for keys in groups],required_held_keys=[],trigger='DOWN_ONCE',state=0,enabled=True)


def run(cases):
    """调用实际公共技能与命令检查器，原期待值另在隔离 CPU 中产生。"""
    result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
    if result.returncode:raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)


class SkillCommandTests(unittest.TestCase):
    """技能只保存全局命令检查器的索引，状态允许改变不能造成两份状态不一致。"""
    @classmethod
    def setUpClass(cls):
        """准备原安装块、原布尔字段写入和原指令查询。"""
        cls.original=OriginalSkillCommands()

    def test_original_installation_group_order_and_directional_variants(self):
        """首次单向组之前的双向组不反转；原声明插在表首，不按直觉对调两个方向。"""
        rng=random.Random(0x5650d4);cases=[]
        for _ in range(400):
            data=command([rng.choices(range(9),k=rng.randrange(1,5)) for _ in range(rng.randrange(5))])
            data['required_held_keys']=rng.choices(range(9),k=rng.randrange(5))
            for unit in data['units']:unit.update(hold_ms=rng.choice([0,100,1000]),interval_ms=rng.choice([150,300,1000]))
            data['trigger']=rng.choice(['DOWN','DOWN_ONCE','UP','UP_ONCE'])
            cases.append(dict(kind='install',command=data))
        cases += [dict(kind='install',command=command(groups)) for groups in ([[2,3],[2],[3]],[[2,3],[0],[2,3]],[[4]],[])]
        for at,(case,actual) in enumerate(zip(cases,run(cases))):
            expected=self.original.installed_commands(case['command'])
            if actual!=expected:(ROOT/'artifacts/character-actions/skill-commands-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {at}; see skill-commands-mismatch.json')

    def test_original_enabled_setter_matching_and_unchanged_setter(self):
        """禁止匹配立即保留优惠；空表保留优惠；重复设置允许状态不刷新已存在的命令字节。"""
        rng=random.Random(0x5619d0);cases=[]
        for enabled in (False,True):
            for blocked in (False,True):
                for advantage in (False,True):
                    for count in range(4):
                        for _ in range(8):
                            commands=[command([[4]]) for _ in range(count)]
                            for item in commands:item.update(state=rng.randrange(3),enabled=bool(rng.getrandbits(1)))
                            operations=[dict(kind='match')]
                            for value in (True,True,False,False,True):operations += [dict(kind='enable',value=value),dict(kind='match')]
                            cases.append(dict(kind='skill',data=skill_case()['data'],commands=commands,enabled=enabled,blocked=blocked,advantage=advantage,operations=operations))
        for at,(case,actual) in enumerate(zip(cases,run(cases))):
            expected=self.original.run_skill_commands(case)
            self.assertEqual(actual,expected,f'case {at}')

    def test_all_valid_source_commands_register_and_upper_slash_is_one_skill_command(self):
        """来源脚本装载烟测独立列出；该项不声称运行原完整文件词法读取器。"""
        archive=Archive.open(ROOT/'dnf-client/Script.pvf');cases=[];paths=[]
        keys=dict(UP=0,DOWN=1,LEFT=2,RIGHT=3,SKILL=4,ATTACK=5,JUMP=6,CREATURE=7,BUFF=8)
        excluded={'skill/fighter/dashpunch.skl','skill/mage/summonspiritwaterhigher.skl','sample/skillsample.skl'}
        for path in sorted(archive.by_path):
            if not path.endswith('.skl') or path in excluded:continue
            raw=archive.read(path);text=raw.decode('cp949')
            if '[level info]' in text.lower() and '[/level info]' not in text.lower():continue
            cases.append(dict(kind='document',raw=list(raw),mode=0,key_indexes=keys));paths.append(path)
        actual=run(cases);self.assertEqual(len(actual),len(paths))
        result=actual[paths.index('skill/swordman/upperslash.skl')]
        self.assertEqual(result,dict(commands=[command([[4]])],directional=False))

    def test_original_command_block_toggle_empty_table_and_stale_enabled_flags(self):
        """原封印声音路径之前的完整分支；空指令技能不写封印值，重复设置不刷新标记。"""
        rng=random.Random(0x561de0);cases=[]
        for enabled in (False,True):
            for blocked in (False,True):
                for count in range(4):
                    for _ in range(8):
                        commands=[command([[4]]) for _ in range(count)]
                        for item in commands:item.update(state=rng.randrange(3),enabled=bool(rng.getrandbits(1)))
                        operations=[]
                        for value in (True,True,False,False,True):operations += [dict(kind='block',value=value),dict(kind='match')]
                        cases.append(dict(kind='skill',data=skill_case()['data'],commands=commands,enabled=enabled,blocked=blocked,advantage=True,operations=operations))
        for case,actual in zip(cases,run(cases)):self.assertEqual(actual,self.original.run_skill_commands(case))
