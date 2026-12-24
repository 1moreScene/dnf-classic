"""保留同版 FastKnee 普通形态的输入、参数、安装/退出与公共命中消费者证据。"""
import hashlib
import json
import sys

from exe_disasm import ROOT, load_pe
sys.path.insert(0, str(ROOT / 'tests'))
from reference_gunner_melee_exe import (inputs, parameters, windmill_parameters, windmill_phases,
    afterimage_parameters,afterimage_sampling,windmill_windows,triple_lift_parameters)
from reference_pvf import Archive


def collect():
    """原指令边界与隔离执行分开保存，不把整函数反编译失败记录当作成功输出。"""
    raw, _, _, offset=load_pe(ROOT / 'raw-exe/DNF.exe')
    pvf=Archive.open(ROOT / 'dnf-client/Script.pvf')
    ranges=dict(input=(0x7218DF,0x7219CD), entry=(0x70E6B3,0x70EABD),
        exit=(0x70BDEF,0x70BE35), cancel=(0x6FD550,0x6FD721),
        hit_info_scale=(0x8A2A13,0x8A2A49), hit=(0x4FAF50,0x4FB384),
        windmill_entry=(0x70D2B3,0x70D7B0),windmill_phases=(0x71C9EA,0x71CC3E),
        availability=(0x702420,0x702D00),afterimage_configuration=(0x5B9FC0,0x5BA120),
        windmill_hit_window=(0x70A43D,0x70A4B2),windmill_recovery_arm=(0x71773F,0x7177CF),
        windmill_window_update=(0x721394,0x721493),recover_gate=(0x7A6B50,0x7A6B8A),
        afterimage_consumers=(0x5BA120,0x5BA9B0),afterimage_constructor=(0x663070,0x663140))
    ranges.update(triple_lift_damage=(0x677794,0x677906),triple_lift_entry=(0x7162AB,0x7162F4),
        triple_lift_draw=(0x7171A5,0x7171DB),triple_lift_input=(0x721FA1,0x72207E),
        afterimage_recursive_draw=(0xAD8BD0,0xAD8D85))
    scripts=('skill/gunner/fastknee.skl','skill/atgunner/fastknee.skl',
        'character/gunner/attackinfo/fastknee.atk','character/gunner/atattackinfo/fastknee.atk',
        'character/gunner/effect/animation/fastknee.ani','character/gunner/effect/animation/atfastknee.ani',
        'skill/gunner/windmill.skl','skill/atgunner/windmill.skl',
        'skill/gunner/airraid.skl','skill/atgunner/airraid.skl',
        'skill/gunner/risingwindmill.skl','skill/atgunner/risingwindmill.skl',
        'skill/atgunner/tripleclutch.skl','skill/atgunner/liftshot.skl')
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
        scope='普通形态原状态19/23/28：两性回旋、瞬踢、起身回旋8、移动35和三重控制32的输入/阶段/独立弹/残影生产及绘制链。TwinGun52/54与VeiledCut94未在这14个APC资料中学习，不以普通形态验证代替这些分支。',
        ranges={name:dict(start=f'{lo:X}',end=f'{hi:X}',sha256=hashlib.sha256(raw[offset(lo):offset(hi)]).hexdigest()) for name,(lo,hi) in ranges.items()},
        scripts={path:hashlib.sha256(pvf.read(path)).hexdigest() for path in scripts},
        parameters=parameters(),triple_parameters=parameters(triple=True),inputs=inputs(),
        windmill_parameters=windmill_parameters(),windmill_phases=windmill_phases(),
        afterimage_parameters=afterimage_parameters(),afterimage_sampling=afterimage_sampling(),
        windmill_windows=windmill_windows(),triple_lift_parameters=triple_lift_parameters())


def main():
    """输出原映像和原档的可复查摘要及原代码执行输入输出。"""
    report=collect()
    (ROOT / 'docs/pvf-script/evidence/gunner-melee.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print(len(report['parameters']),len(report['inputs']))


if __name__=='__main__':
    main()
