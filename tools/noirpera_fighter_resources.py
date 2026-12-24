"""CNFighter 已闭合入口的原隐式资源，临时 EQU 完整展开自身 LAY，保留原变化参数。"""
import re
from pvf_paths import relative


def declarations(pvf):
    """只登记原函数引用及原 EQU 声明，不以相似图名推断额外特效。"""
    resources=[dict(entry=entry,file='character/fighter/effect/animation/'+name+'.ani')
        for entry,name in [('6F299A','dashpunch'),('6F29E3','dashpunchsub'),('6F2A29','dashpunchdust'),('6F8F10','gangcast'),
            ('6F09E4','whirlwindkick1'),('6F0A2E','whirlwindkick2')]]
    resources.extend([dict(entry='6F2841',file='character/fighter/animation/dashpunch.ani'),
        dict(entry='6F2863',file='character/fighter/attackinfo/dashpunch.atk')])
    resources.extend([dict(entry='6F099F',file='character/fighter/animation/whirlwindkick.ani'),
        dict(entry='6F0B92',file='character/fighter/attackinfo/whirlwindkick.atk')])
    resources.append(dict(entry='5BBBA0',file='common/commoneffect/particle/superarmor_damage_break.ptl'))
    path='equipment/character/fighter/custom/slowdownpowerup.equ'
    text=pvf.read(path).decode('cp949')
    resources.append(dict(entry='6F8F10',file=path))
    variation=tuple(map(int,re.search(r'\[variation\]\s+(\d+)\s+(\d+)',text,re.I).groups()))
    for layer,folder,lay in re.findall(r'\[layer variation\]\s+(-?\d+)\s+`([^`]+)`\s+<include>\s+`([^`]+)`',text,re.I):
        resources.append(dict(entry='466400',file=lay.lower(),declaration=path))
        for declared in re.findall(r'`([^`]+\.ani)`',pvf.read(lay.lower()).decode('cp949'),re.I):
            resources.append(dict(entry='466400',file=relative(path,declared.replace('%s',folder)),
                declaration=lay.lower(),layer=int(layer),variation=variation))
    sounds=[dict(entry='6F27EC',tag=tag) for tag in ('FT_BOONG','DDASH')]
    sounds.extend([dict(entry='6F8F10',tag='BUFF_POWERFIST'),dict(entry='6EC9B0',tag='FT_STRONG_FIST')])
    sounds.extend([dict(entry='6F0C1B',tag='FT_MOUNTAIN_ATK_01'),dict(entry='6F0C30',tag='WHIRL_WIND_LOOP')])
    sounds.extend([dict(entry='5BBBA0',tag='SUPERARMOR'),dict(entry='6F8F10',tag='FT_SUPERARMOR'),dict(entry='6F8F10',tag='BUFF_SUPERARMOR')])
    return resources,sounds
