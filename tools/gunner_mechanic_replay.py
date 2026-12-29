"""只用同一个工作区的测试程序重放男机械师。已有 Cargo 联合日志和帧时直接复验，避免重复构建。"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from at_mechanic_replay import read_frame
from gunner_mechanic_gseries_replay import check_frames

ROOT=Path(__file__).resolve().parents[1]
SUBDIRS={'ROBOT':'robots','AIR':'air','AWAKENING':'awakening','GSERIES':'gseries'}
REQUIRED=(
    'mechanic_cross_training', 'mechanic_crisis', 'mechanic_robot_inputs', 'mechanic_area_commands',
    'mechanic_runner_direction', 'gunner_mechanic_air_drop_edge', 'gunner_mechanic_air_hover',
    'gunner_mechanic_cross_ice_fast_shoot', 'gunner_mechanic_cross_steyr',
    'gunner_ranger_cross_crisis', 'gunner_launcher_cross_crisis', 'gunner_spitfire_cross_crisis',
    'mechanic_cloth_and_leather', 'mechanic_ground_peer', 'mechanic_detonation_owner', 'mechanic_viper_muzzle',
    'mechanic_party_ez8_and_dispel', 'mechanic_spirit_audio', 'mechanic_robots_wide', 'mechanic_hold_and_aim', 'mechanic_touch_quickslot',
    'gunner_ordnance_rx78_double_permission', 'gunner_ordnance_rx78_attack', 'gunner_ordnance_rx78_peer',
    'gunner_ordnance_grab_punisher', 'gunner_ordnance_grab_bbq', 'gunner_ordnance_grab_flag',
    'gunner_ordnance_bbq_same_frame_peer',
    *('mechanic_awakening_'+case for case in (
        'teacher', 'punch', 'spirit', 'collision', 'pvp_and_modifiers', 'command_and_room', 'touch_render')),
    *('gunner_mechanic_gseries_'+case for case in (
        'shortcut_and_bullet', 'peer_and_raptor', 'transform_refresh_mp', 'arena_relay', 'touch_render')),
    *('gunner_mechanic_air_'+case for case in (
        'shortcut_and_peer', 'tempester', 'arena_equipment', 'missile', 'sparrow_sector',
        'apc_peer', 'special_drop', 'impact_peer', 'touch_render')),
)


def run(program,root,variables):
    """复用 Rust 的绑定、地下城和 Canvas 路径，测试进程没有启动服务或连接真实账户。"""
    log=root/(program.name+'.log')
    with log.open('w') as out:
        r=subprocess.run([str(program.resolve()),'--test-threads=1','--nocapture','mechanic','gunner_ordnance',
                          'cross_crisis','cross_ice_fast_shoot','cross_steyr'],
                         env={**os.environ,**variables},stdout=out,stderr=subprocess.STDOUT,cwd=ROOT)
    if r.returncode:
        raise RuntimeError(f'Rust 回放未通过，请核对 {log}')
    return log.read_text()


def sequence(root,skill,count):
    """从文件名读取实际毫秒，依次核验各阶段的 PNG、行距、透明边界及方向差异。"""
    outputs={}
    for right in ['false','true']:
        phases={}
        previous=-1
        for n in range(count):
            image,=root.glob(f'{skill}-{right}-{n}-*.png')
            t=int(image.stem.split('-')[-1])
            if t<=previous:
                raise ValueError(f'阶段时钟倒退 {image}')
            previous=t
            phases[image.name]=read_frame(image,854)
        if len(set(phases.values()))<3:
            raise ValueError(f'{skill} {right} 缺少独立阶段')
        outputs[right]=phases
    if list(outputs['true'].values())==list(outputs['false'].values()):
        raise ValueError(f'{skill} 左右画面完全相同')
    return outputs


def air(root,skill):
    """校验投放、存续、爆炸、退出均来自同一回放的真实时间和更新统计。"""
    result={}
    for side in ['false','true']:
        stats=json.loads((root/f'{skill}-{side}.json').read_text())
        if stats['skill']!=skill or str(stats['right']).lower()!=side or stats['visible_peak']<1:
            raise ValueError(f'{skill} {side} 统计来源不匹配')
        rows=stats['frames']
        if not (any(r['explosion'] for r in rows) and any(r['visible'] for r in rows)):
            raise ValueError(f'{skill} {side} 缺少机体或爆炸帧')
        if rows[-1]['field'] or rows[-1]['visible'] or not stats['updates']:
            raise ValueError(f'{skill} {side} 未退出')
        for frame in rows:
            frame['sha256']=read_frame(root/f"{skill}-{side}-{frame['ms']}.png",854)
        result[side]=stats
    return result


def check(root,log):
    """联合记录必须同时包含角色、组队、客户端和触屏，缺失时不生成通过报告。"""
    success=re.findall(r'test result: ok\. (\d+) passed; 0 failed',log)
    if len(success)<2 or 'test result: FAILED' in log:
        raise ValueError('需要完整通过的 dnf-game 和 dnf-client 两份测试记录')
    for name in REQUIRED:
        if '::'+name+' ...' not in log:
            raise ValueError(f'未执行 {name}')
    result={'tests':sum(map(int,success)), 'required':REQUIRED, 'log_sha256':sha256(log.encode()).hexdigest()}
    for skill,name,n in [(28,'robots',4),(29,'robots',4),(67,'awakening',6),(68,'awakening',4)]:
        result[str(skill)]=sequence(root/(name+'-frames'),skill,n)
    for skill in [59,63,83]:
        result[str(skill)]=air(root/'air-frames',skill)
    result['gseries']=check_frames(root/'gseries-frames',log)
    return result


def main():
    """传入两个测试程序，或传入带联合日志和子目录的已有结果目录。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game',type=Path)
    parser.add_argument('--client',type=Path)
    parser.add_argument('--existing',type=Path)
    args=parser.parse_args()
    if args.existing and not (args.game or args.client):
        folder=args.existing
        report=check(folder,(folder/'joint.log').read_text())
    elif args.game and args.client and not args.existing:
        folder=Path(tempfile.mkdtemp(prefix='mechanic-replay-',dir=ROOT/'artifacts'))
        variables={f'DNF_MECHANIC_{k}_FRAMES':str(folder/(v+'-frames')) for k,v in SUBDIRS.items()}
        log='\n'.join(run(p,folder,variables) for p in [args.game,args.client])
        (folder/'joint.log').write_text(log)
        report=check(folder,log)
        report['programs']={str(p):sha256(p.read_bytes()).hexdigest() for p in [args.game,args.client]}
    else:
        parser.error('需要 --game 与 --client 或 --existing')
    dest=folder/'verified.json'
    dest.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print(dest,report['tests'])


if __name__=='__main__':
    main()
