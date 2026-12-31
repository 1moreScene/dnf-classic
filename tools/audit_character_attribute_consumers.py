"""只读审计角色自身通用属性消费者，运行实际 Rust 探针并与原最终速度 getter 比较。"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
from reference_skill_exe import OriginalSkills
from exe_disasm import export

SOURCES=[
    'crates/game/src/character/attribute_record.rs','crates/game/src/character/attributes.rs',
    'crates/game/src/character/runtime.rs','crates/game/src/character/runtime_resources.rs',
    'crates/game/src/character/runtime_regeneration.rs','crates/game/src/character/damage.rs',
    'crates/game/src/character/action_entry.rs','crates/game/src/character/skill_use.rs',
    'crates/game/src/combat/character_damage.rs','crates/game/src/combat/stuck_defense.rs',
    'crates/game/src/combat/damage_motion.rs','crates/game/src/jobs/swordman/runtime.rs',
    'crates/client/src/diagnostics/hit.rs','crates/client/src/game_ui/status.rs',
    'crates/client/src/game_ui/mod.rs','crates/client/src/game_ui/item_inventory.rs',
    'crates/client/src/characters.rs','crates/client/src/town.rs','crates/server/src/player_store.rs',
    'crates/pvf/src/character.rs',
]


def digests():
    """固定当前审计源码身份，识别同一工作区的并行修改，避免把旧发现套到新代码。"""
    return {name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in SOURCES}


def run(command,output,name,env):
    """只创建验证产物并保留完整日志，不连接网络或改写生产角色资料。"""
    result=subprocess.run(command,cwd=ROOT,env=env,capture_output=True,timeout=600)
    (output/(name+'.stdout.txt')).write_bytes(result.stdout)
    (output/(name+'.stderr.txt')).write_bytes(result.stderr)
    print(json.dumps(dict(stage=name,returncode=result.returncode)),flush=True)
    if result.returncode:
        raise RuntimeError(f'{name} failed; see {output}')
    return result.stdout


def matrix(tags,personal,speed_differences):
    """逐项记录已核对的调用链，界面显示与实际玩法消费分别列明，不用文本命中数冒充调用链。"""
    entries=[]
    common={
        '[hp max]':('HP 请求/实际写入、上限重算',[0],['character/hp.rs','character/runtime.rs']),
        '[mp max]':('技能 MP、请求/实际写入、属性重算',[1],['combat/mp.rs','jobs/swordman/runtime.rs']),
        '[physical attack]':('力量：物理伤害封送/倍率/平加',[2],['combat/character_damage.rs','combat/damage.rs']),
        '[physical defense]':('体力：物理伤害平减',[4],['combat/character_damage.rs','combat/damage.rs']),
        '[magical attack]':('智力：魔法伤害封送/倍率/平加',[3],['combat/character_damage.rs','combat/damage.rs']),
        '[magical defense]':('精神：魔法伤害平减',[5],['combat/character_damage.rs','combat/damage.rs']),
        '[fire resistance]':('火元素伤害因子',[23],['combat/character_damage.rs','combat/damage.rs']),
        '[water resistance]':('水元素伤害因子',[25],['combat/character_damage.rs','combat/damage.rs']),
        '[light resistance]':('光元素伤害因子',[27],['combat/character_damage.rs','combat/damage.rs']),
        '[dark resistance]':('暗元素伤害因子',[29],['combat/character_damage.rs','combat/damage.rs']),
        '[hp regen speed]':('公共逐帧恢复→HP 请求/同步',[18],['character/regeneration.rs','character/runtime_regeneration.rs']),
        '[mp regen speed]':('公共逐帧恢复→MP 请求/0D 同步',[19],['character/regeneration.rs','character/runtime_regeneration.rs']),
        '[move speed]':('移动倍率；最终 getter 接入状态见同版本原函数比较',[14],['character/runtime.rs','character/runtime_resources.rs']),
        '[attack speed]':('普通/冲刺/跳跃攻击动画倍率；最终 getter 接入状态见同版本原函数比较',[12],['character/runtime.rs','character/runtime_resources.rs']),
        '[cast speed]':('已装载及提供源四，当前没有 Casting 入口/施放时间消费者',[13],['character/runtime_resources.rs','character/action_entry.rs']),
        '[hit recovery]':('普通受击硬直恢复；PVP 受击累计修正尚无活动对象连接',[21],['character/damage.rs','combat/damage_motion.rs']),
        '[jump power]':('普通跳跃浮空初速度',[],['character/action_entry.rs','physics.rs']),
        '[weight]':('跳跃/受击浮空初速度；不是背包当前负重',[],['character/action_entry.rs','character/damage.rs','physics.rs']),
        '[stuck resistance]':('仅普通无追加 HitTest 命中分派；完整 STUCK/PVP 累计模块未接活动对象',[17],['crates/client/src/diagnostics/hit.rs','combat/stuck_defense.rs','combat/damage_motion.rs']),
    }
    for tag in tags:
        if tag in common:
            consumer,indices,paths=common[tag]
            state='active'
            if tag in ['[cast speed]','[stuck resistance]','[hit recovery]']:
                state='partial'
        elif tag=='[inventory limit]':
            consumer='仅计算/查询；背包当前重量、容量约束与业务消费者未接入';indices=[];paths=['crates/client/src/game_ui/item_inventory.rs'];state='missing_mechanism'
        else:
            consumer='仅计算/查询；异常施加、容器、持续时间、结算消费者未接入';indices=[];paths=['character/runtime_resources.rs'];state='missing_mechanism'
        entries.append(dict(tag=tag,parsed=True,growth=True,consumer_state=state,consumer=consumer,
                            source_paths=[p if p.startswith('crates/') else 'crates/game/src/'+p for p in paths],ui_indices=indices,
                            ui_present=[i for i in indices if personal[i]['value'] is not None]))
        if tag in ['[move speed]','[attack speed]','[cast speed]']:
            entries[-1]['final_speed_getter_matches_original']=not any(case['tag']==tag for case in speed_differences)
    return entries


def main():
    """生成消费者清单与可复现差异；保留未实现边界，不修改生产逻辑或把差异当通过的回归。"""
    output=ROOT/'artifacts/attribute-consumer-audit';output.mkdir(parents=True,exist_ok=True)
    env=os.environ.copy();suffix='.exe' if os.name=='nt' else ''
    before=digests()
    run(['cargo','build','-p','dnf-client','--example','attribute_consumers_probe'],output,'build-probe',env)
    raw=run([str(ROOT/'target/debug/examples'/('attribute_consumers_probe'+suffix))],output,'probe',env)
    probe=json.loads(raw)
    native=OriginalSkills()
    native.write_i(native.actor_table+0x4c8,0x4bcfa0)
    differences=[]
    for case in probe['speeds']:
        native.reset()
        offset={'[move speed]':0x228,'[attack speed]':0x238,'[cast speed]':0x248}[case['tag']]
        native.protect(native.attributes+offset,case['base'])
        native.cpu.mem_write(native.attributes+offset+8,struct.pack('<f',case['multiplier']))
        expected=native.call(0x4c8eb0,[case['source']],receiver=native.actor)
        case['original']=expected
        if case['consumed']!=expected:
            differences.append(case)
    run(['cargo','build','-p','dnf-game','--example','attributes_probe','--example','damage_probe','--features','probe'],output,'build-attributes',env)
    for name in ['attributes','damage']:
        env['GAME_'+name.upper()+'_PROBE']=str(ROOT/'target/debug/examples'/(name+'_probe'+suffix))
    env['PVF_TOOL']=str(ROOT/'target/debug'/('pvf-tool'+suffix))
    run([sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_character_attributes.py','-v'],output,'attribute-regression',env)
    parser=(ROOT/'crates/pvf/src/character.rs').read_text(encoding='utf-8')
    tags=re.findall(r'"(\[[^\"]+\])"',parser.split('pub const ATTRIBUTE_TAGS: &[&str] = &[',1)[1].split('];',1)[0])
    if len(tags)!=36:
        raise ValueError('attribute count changed; audit classification needs reinspection')
    locations={tag:[] for tag in tags}
    calls={name:[] for name in ['receive_mp_body','receive_mp','receive_hp','update_regeneration','DamageMotionBonusState','target_stuck_modifier']}
    for path in (ROOT/'crates').rglob('*.rs'):
        if '/examples/' in path.as_posix():
            continue
        for number,line in enumerate(path.read_text(encoding='utf-8').splitlines(),1):
            for tag in tags:
                if f'"{tag}"' in line:
                    locations[tag].append(dict(path=path.relative_to(ROOT).as_posix(),line=number))
            for name in calls:
                if name in line:
                    calls[name].append(dict(path=path.relative_to(ROOT).as_posix(),line=number,text=line.strip()))
    evidence=ROOT/'docs/resources/evidence/character-attribute-consumers-exe.json'
    export(ROOT/'raw-exe/DNF.exe',[(0x4c8eb0,0x4c8f20),(0x4c94b0,0x4c95c3),(0x4c4570,0x4c45d6),
           (0x4bcfa0,0x4bd0d0),(0x4c4aa0,0x4c5ace),(0x4bdf40,0x4be05d)],evidence)
    after=digests()
    report=dict(scope='Read-only audit of 36 intrinsic CHR attributes and existing consumers; equipment additions excluded. No production code modified by this audit.',
                exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                sources=after,concurrent_changes=[p for p in before if before[p]!=after[p]],
                attribute_count=len(tags),speed_native_cases=len(probe['speeds']),speed_differences=differences,
                probe=probe,attributes=matrix(tags,probe['personal'],differences),literal_locations=locations,api_locations=calls,
                limitations=['Literal inventory is an index, not proof of semantic absence; missing links are confirmed by inspected owning source and runtime probe.',
                             'Speed comparison executes complete original 4C8EB0, selected getters and 4BCFA0 no-equipment path; protection float storage getter is an explicit fixture boundary.',
                             'Formal town uses CNRDVirtualCharacter. No claim that its movement must use combat CHR speed; session HP/MP and live combat owner integration remain separate.',
                             'No live original-client, online battle or new missing-mechanism implementation.'])
    (output/'report.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(attribute_count=len(tags),speed_cases=len(probe['speeds']),speed_mismatches=len(differences),
                          casting=probe['casting'],missing_personal_values=[v['index'] for v in probe['personal'] if v['value'] is None],
                          concurrent_changes=report['concurrent_changes']),ensure_ascii=False),flush=True)


if __name__=='__main__':
    main()
