"""六项基础动作的真实主体/装备层装载；期望路径和帧数直接读取独立 PVF/ANI。"""
from __future__ import annotations
import json
import os
from pathlib import Path,PurePosixPath
import re
import subprocess
import unittest
from reference_pvf import Archive
from reference_ani import parse
from test_pvf import ROOT
TOOL=Path(os.environ.get('PVF_TOOL',ROOT/'target/town-review/debug/pvf-tool.exe'))
PROBE=Path(os.environ.get('CHARACTER_MOTION_PROBE',ROOT/'target/town-review/debug/examples/character_motion_probe.exe'))


def declarations(raw):
    """独立按原标签边界读取路径，不通过 Rust LAY 或 CHR 解析器生成预期值。"""
    return {tag.lower():re.findall(r'`([^`]*)`',body) for tag,body in re.findall(r'(\[[^\]]+\])([^\[]*)',raw.decode('cp949'))}


class CharacterActionAssetTests(unittest.TestCase):
    """动作装载只解决实际资源入口，不把它当作按键、物理或攻击生命周期的完整验收。"""
    @classmethod
    def setUpClass(cls):
        """固定读取项目实际完整 PVF，不从其它版本或网络取得动作数据。"""
        cls.archive=Archive.open(ROOT/'dnf-client/Script.pvf')

    def test_all_six_job_layer_attack_indices_and_invalid_requests(self):
        """职业原普攻段数各不相同，列表不选首项回退，越界也不沿用旧动作。"""
        paths=[entry['path'] for entry in self.archive.entries if entry['path'].endswith('.lay')]
        self.assertEqual(len(paths),6)
        for path in paths:
            motions=declarations(self.archive.read(path));attacks=motions['[attack motion]']
            for index,expected in enumerate(attacks):
                result=subprocess.run([str(TOOL),'lay-path',str(ROOT/'dnf-client/Script.pvf'),path,'[attack motion]','sample',str(index)],capture_output=True,timeout=10)
                self.assertEqual(result.returncode,0,result.stderr.decode());self.assertEqual(json.loads(result.stdout),expected.replace('%s','sample').lower())
            for tag,index in [('[attack motion]',None),('[attack motion]',len(attacks)),('[jump motion]',0)]:
                args=[str(TOOL),'lay-path',str(ROOT/'dnf-client/Script.pvf'),path,tag,'sample']+([] if index is None else [str(index)])
                self.assertNotEqual(subprocess.run(args,capture_output=True,timeout=10).returncode,0)

    def test_swordman_actual_seven_motion_selections_all_equipment_layers(self):
        """移动/跑/跳/空攻与三段普攻，主体和九层外观选择及实际时间轴逐项核对。"""
        pairs=[(1,39400),(4,40600),(5,41000),(7,41800),(8,42200),(9,27000)]
        character=dict(slot=0,name='鬼剑士',job=0,growth=0,level=1,pvp_grade=0,appearance=[dict(slot=slot,item=item,attribute=0,look=0,enchant=0) for slot,item in pairs])
        cases=[dict(character=character,tag=tag,index=index) for tag,index in [('[move motion]',None),('[dash motion]',None),('[jump motion]',None),('[jumpattack motion]',None),('[attack motion]',0),('[attack motion]',1),('[attack motion]',2)]]
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode());actual=json.loads(result.stdout)
        listing={int(number):path.replace('\\','/').lower() for number,path in re.findall(r'(\d+)\s+`([^`]+)`',self.archive.read('equipment/equipment.lst').decode('utf-8-sig'))}
        chr_motions=declarations(self.archive.read('character/swordman/swordman.chr'))
        for case,output in zip(cases,actual):
            tag=case['tag'];index=case['index'] or 0;body='character/swordman/'+chr_motions[tag][index].lower();layers=[(0,body,(0,0))]
            for _,item in pairs:
                if item==42200:continue
                path='equipment/'+listing[item];raw=self.archive.read(path).decode('cp949');variation=tuple(map(int,re.search(r'\[variation\]\s+(\d+)\s+(\d+)',raw).groups()))
                for priority,folder,include in re.findall(r'\[layer variation\]\s+(-?\d+)\s+`([^`]+)`\s+<include>\s+`([^`]+)`',raw):
                    layer_raw=self.archive.read(include.lower());motions=declarations(layer_raw);number=int(priority)
                    if number==0:number=int(re.search(r'\[layer\]\s+(-?\d+)',layer_raw.decode('cp949'),re.I)[1])
                    layers.append((number,str(PurePosixPath(path).parent)+'/'+motions[tag][index].replace('%s',folder).lower(),variation))
            expected=sorted(layers,key=lambda layer:layer[0]);self.assertEqual(len(output['layers']),len(expected))
            body_clip=parse(self.archive.read(body));body_delays=[next((p['value']['value'] for p in frame['parameters'] if p['code']==12),0) for frame in body_clip['frames']]
            for layer,(_,path,variation) in zip(output['layers'],expected):
                self.assertEqual(layer['path'],f'instance/{path}/{variation[0]}/{variation[1]}/{body}')
                frames=parse(self.archive.read(path))['frames'];self.assertEqual(len(layer['clip']['frames']),len(frames))
                for at,frame in enumerate(frames):
                    delay=body_delays[at] if at<len(body_delays) else next((p['value']['value'] for p in frame['parameters'] if p['code']==12),0)
                    self.assertEqual(layer['clip']['frames'][at]['delay_ms'],delay)
