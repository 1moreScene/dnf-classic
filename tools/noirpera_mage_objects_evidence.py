"""记录法师原生OBJ的固定映像、完整函数执行输出和类型字段数据流。"""
import hashlib
import json
import sys
from exe_disasm import ROOT,load_pe
sys.path.insert(0,str(ROOT/'tests'))
from reference_mage_objects_exe import fluorescent_parameters,element_masteries,flame_parameters,halloween_parameters,halloween_landing,creation_limits,warning_creator,enhanced_parameters,enhanced_flight_state,enhanced_tail_samples,enhanced_head_directions,enhanced_first_targets,enhanced_depths,enhanced_tracking_updates


def collect():
    """5F4AA0与72DA60保留原运算；原SKL只提供正式查询边界的数据。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    ranges=dict(fluorescent=(0x5F4AA0,0x5F4DE0),element_mastery=(0x72DA60,0x72DB27),
        skill_class_declaration=(0x91DCEF,0x91DD21),skill_class_instance=(0x56440C,0x5644A0),halloween=(0x694D70,0x694F60),halloween_sub=(0x694F70,0x6951C4),halloween_land=(0x6951D0,0x695340),stationary_creation=(0x4FA3A0,0x4FA60D),moving_creation=(0x4FA610,0x4FA8E1),warning_update=(0x6CBD60,0x6CBEF1))
    # 将原生召唤对象的函数区间随脚本保留，清缓存后也能从本机 EXE 重验。
    ranges.update(
        enhanced_depth=(0x68CC40, 0x68CC72),
        enhanced_reader=(0x68DC20, 0x68E0B6),
        enhanced_state=(0x68D100, 0x68D839),
        enhanced_update=(0x68E780, 0x68EE00),
        enhanced_first=(0x68CEC0, 0x68D050),
        enhanced_next=(0x68D8E0, 0x68DC12),
        enhanced_heading=(0x68C9F0, 0x68CC38),
        tail_samples=(0x87EDC0, 0x87F4DD),
    )
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),
        pvf_sha256=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        fluorescent_parameters=fluorescent_parameters(),element_masteries=element_masteries(),flame_parameters=flame_parameters(),halloween_parameters=halloween_parameters(),halloween_landing=halloween_landing(),creation_limits=creation_limits(),warning_creator=warning_creator(),enhanced_parameters=enhanced_parameters(),enhanced_flight_state=enhanced_flight_state(),enhanced_tail_samples=enhanced_tail_samples(),enhanced_head_directions=enhanced_head_directions(),enhanced_first_targets=enhanced_first_targets(),enhanced_depths=enhanced_depths(),enhanced_tracking_updates=enhanced_tracking_updates(),
        ranges={name:dict(start=f'{lo:X}',end=f'{hi:X}',sha256=hashlib.sha256(raw[offset(lo):offset(hi)]).hexdigest()) for name,(lo,hi) in ranges.items()},
        scope='法师原生OBJ参数、完整元素精通、APC直接来源创建限制及预警后继的真实创建者。资源/技能查询、绘制安装及报文输出在各原CPU读取器中明确隔离；实际施放、命中、联机和Canvas另以正式Game/client路径验证。')


def main():
    """更新单独的对象证据，不覆盖CNMage施法生产者的并行调查结果。"""
    result=collect();(ROOT/'docs/pvf-script/evidence/noirpera-mage-objects.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print({name:len(result[name]) for name in ('fluorescent_parameters','element_masteries')})


if __name__=='__main__':main()
