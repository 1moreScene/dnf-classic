"""保存原神枪手独立技能弹的入口、创建、命中、声音、场景登记与实际消费者证据。"""
import hashlib
import json
import sys
from exe_disasm import ROOT,load_pe
sys.path.insert(0,str(ROOT/'tests'))
from reference_gunner_shot_exe import headshot_parameters,headshot_inputs,skill_shakes,bullet_rotations
from reference_pvf import Archive


def collect():
    """原代码执行与静态范围分别记录，普通爆头不包含这批 APC 未学习的反向爆头二十。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    ranges=dict(input=(0x721E05,0x721ED4),entry=(0x71611D,0x716310),
        draw_rate=(0x716F8C,0x7171DC),damage=(0x6774F0,0x678170),
        gun_info=(0x705710,0x705AD0),muzzle=(0x705E50,0x706078),
        muzzle_creation=(0x71B997,0x71BB18),hit=(0x679B69,0x679BB0),
        hit_animations=(0x679440,0x6795DC),graphic_reference=(0x51F090,0x51F210),
        skill_shake=(0x5609F0,0x560A48),bullet_defaults=(0x6761D0,0x6762E0),
        bullet_graphics=(0x6765E0,0x6769D0),bullet_rotation=(0x676060,0x6760D0),
        particle_binding=(0x521F20,0x522060),particle_block=(0x4A2350,0x4A2354),
        particle_spawn_binding=(0x93C1B8,0x93C1E3),particle_receive_binding=(0x944EF4,0x944F40))
    paths=['skill/gunner/headshot.skl','skill/atgunner/headshot.skl','etc/gunnerdefaultguninfo.etc']
    paths.extend('character/gunner/effect/animation/'+name+'.ani' for name in
        ('headshotup','headshotdown','headshotmonsterdown','headshotmonsterup'))
    inputs=headshot_inputs()
    assert sum(bool(row['uses']) for row in inputs)==6
    assert sum(bool(row['requests']) for row in inputs)==3
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
        scope='原普通爆头5通过28[1,5]进入独立弹安装。控制端发射/15重放及公共成功接触共用既有对象链；反向爆头20未在这14个APC中学习。',
        ranges={name:dict(start=f'{lo:X}',end=f'{hi:X}',sha256=hashlib.sha256(raw[offset(lo):offset(hi)]).hexdigest()) for name,(lo,hi) in ranges.items()},
        scripts={path:hashlib.sha256(pvf.read(path)).hexdigest() for path in paths},
        headshot_parameters=headshot_parameters(),headshot_inputs=inputs,skill_shakes=skill_shakes(),bullet_rotations=bullet_rotations())


def main():
    """写入可由 Python 重建的固定映像和原资源证据。"""
    report=collect()
    (ROOT/'docs/pvf-script/evidence/gunner-shot.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print(len(report['headshot_parameters']),len(report['headshot_inputs']),len(report['skill_shakes']))


if __name__=='__main__':main()
