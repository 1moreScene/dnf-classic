"""真实六职业 CHR 实例池与原动画消费者比较；动作切换和攻击框不能各持独立帧。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path,PurePosixPath
import re
import subprocess
import unittest
from reference_ani import parse
from reference_pvf import Archive
from reference_animation_operations_exe import OriginalAnimationOperations
from test_character_action_assets import declarations
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_CHARACTER_MOTION_PLAYER_PROBE',ROOT/'target/town-review/debug/examples/character_motion_player_probe.exe'))
TAGS=dict(Waiting='[waiting motion]',Moving='[move motion]',Sitting='[sit motion]',Jump='[jump motion]',JumpAttack='[jumpattack motion]',Dash='[dash motion]',DashAttack='[dashattack motion]',NormalAttack='[attack motion]',Damage1='[damage motion 1]',Damage2='[damage motion 2]',DamageDown='[down motion]',Overturn='[overturn motion]')


def source_clip(raw):
    """独立读取原二进制 ANI 的时间、标志与三维框，不用 Rust 装载结果构造原执行输入。"""
    source=parse(raw);frames=[];start=None;looping=False
    for parameter in source['global_parameters']:
        if parameter['code']==0:looping=parameter['value']['value']!=0
    for index,frame in enumerate(source['frames']):
        result=dict(delay_ms=0,loop_target=None,loop_repetitions=-1,flag=None,damage_type=None,attack_boxes=[],damage_boxes=[])
        for parameter in frame['parameters']:
            code=parameter['code'];value=parameter['value'].get('value')
            if code==12:result['delay_ms']=value
            elif code==13:result['damage_type']=(value+32768)%65536-32768
            elif code==16 and value['bytes']:result['sound']=value['text']
            elif code==23:result['flag']=(value+32768)%65536-32768
            elif code==25:start=index
            elif code==26:result.update(loop_target=start,loop_repetitions=value);start=None
        for parameter in frame['boxes']:
            if parameter['code'] in (14,15):result['damage_boxes' if parameter['code']==14 else 'attack_boxes'].append(parameter['value']['value'])
        frames.append(result)
    return dict(looping=looping,frames=frames)


def operations():
    """按键行为最终会驱动相同操作；本用例刻意交错缓存实例以暴露选择时错误重建的问题。"""
    def select(action,index=0):
        """探针输入只是明确资源选择，不根据资源名称推导状态或触发技能。"""
        return dict(kind='select',motion=dict(action=action,index=index))
    return [select('Waiting'),dict(kind='restart',now_ms=0),dict(kind='advance',now_ms=0),dict(kind='advance',now_ms=75),
            dict(kind='pause',now_ms=100,paused=True),select('Jump'),dict(kind='restart',now_ms=100),dict(kind='advance',now_ms=100),
            dict(kind='seek_frame',now_ms=180,frame=1),dict(kind='advance',now_ms=180),select('Waiting'),dict(kind='advance',now_ms=200),
            dict(kind='pause',now_ms=250,paused=False),dict(kind='change_speed',now_ms=270,speed=85),select('NormalAttack'),
            dict(kind='restart',now_ms=300),dict(kind='advance',now_ms=300),dict(kind='advance',now_ms=360),select('Jump'),
            dict(kind='advance',now_ms=400),select('NormalAttack',1),dict(kind='restart',now_ms=410),dict(kind='advance',now_ms=410),
            dict(kind='advance',now_ms=460),select('NormalAttack'),dict(kind='advance',now_ms=500),dict(kind='select',motion=None),select('Jump')]


class CharacterMotionPlayerTests(unittest.TestCase):
    """只比较实例持有和真实 ANI 时间/几何，不把它称为完整角色帧入口或网络验收。"""
    @classmethod
    def setUpClass(cls):
        """原运行时 PVF 提供全部六职业路径，来源列表决定职业数和文件名。"""
        cls.archive=Archive.open(ROOT/'dnf-client/Script.pvf')
        cls.characters=['character/'+path.lower() for _,path in re.findall(r'(\d+)\s+`([^`]+)`',cls.archive.read('character/character.lst').decode('utf-8-sig'))]

    def test_all_job_real_resource_instances_and_interleaved_original_timelines(self):
        """逐个原字段装入资源；缓存暂停、恢复、定位及当前攻击框与原当前帧同步。"""
        cases=[dict(character_path=path,operations=operations()) for path in self.characters]
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(result.returncode,0,result.stderr.decode());original=OriginalAnimationOperations()
        for case,actual in zip(cases,json.loads(result.stdout)):
            document=declarations(self.archive.read(case['character_path']));paths={}
            for action,tag in TAGS.items():
                for index,path in enumerate(document.get(tag,[])):
                    if path:paths[(action,index)]=str(PurePosixPath(case['character_path']).parent)+'/'+path.replace('\\','/').lower()
            self.assertEqual({(body['action'],body['index']):body['path'] for body in actual['bodies']},paths)
            grouped={};current=None
            for operation in case['operations']:
                if operation['kind']=='select':current=None if operation['motion'] is None else (operation['motion']['action'],operation['motion']['index'])
                elif current is not None:grouped.setdefault(current,[]).append(operation)
            expected={};initial={};clips={}
            for key,items in grouped.items():
                clip=source_clip(self.archive.read(paths[key]));clips[key]=clip
                states=original.replay_operations(dict(clip=clip,speed=100,frame_times=[],operations=[dict(kind='pause',now_ms=0,paused=False)]+items))['states']
                initial[key]=states[0];expected[key]=iter(states[1:])
            latest={key:copy.deepcopy(value) for key,value in initial.items()};current=None
            for operation,step in zip(case['operations'],actual['trace']):
                if operation['kind']=='select':
                    current=None if operation['motion'] is None else (operation['motion']['action'],operation['motion']['index'])
                    if current is not None:latest[current]['entered']=[]
                elif current is not None:latest[current]=next(expected[current])
                if current is None:self.assertEqual(step,dict(path=None,state=None,frame_data=None));continue
                state=latest[current];self.assertEqual(step['path'],paths[current]);self.assertEqual(step['state'],state,f"{case['character_path']}: {operation}")
                self.assertEqual(step['frame_data'],None if state['frame'] is None else clips[current]['frames'][state['frame']])

    def test_invalid_motion_identity_is_diagnostic(self):
        """直接选择未装载句柄不能静默回退到其它角色动作。"""
        for index in (99,2147483647):
            case=dict(character_path=self.characters[0],operations=[dict(kind='select',motion=dict(action='NormalAttack',index=index))])
            self.assertNotEqual(subprocess.run([str(PROBE)],input=json.dumps([case]).encode(),capture_output=True,timeout=10).returncode,0)
