"""按 4F5FB0、74F719、69881B 及被动对象原表收集光标、天雷、冰墙和极冰盛宴资源。"""
from noirpera_apc_audit import registry


def declarations(pvf):
    """只返回实际引用的脚本与音效，IMG、ANI 附层和音频变体仍走公共收集器。"""
    objects = registry(pvf, 'passiveobject')
    roots = [dict(file=objects[i]) for i in (23020, 23021, 23022, 23027)]
    for suffix in ('', 'disable', 'vanish', 'disablevanish', 'enable'):
        roots.append(dict(file=f'common/commoneffect/animation/aimpointmark{suffix}.ani'))
    for name in ('thunderstrikecast', 'thunderstrikeblast', 'thunderstrikearea', 'icefieldblast'):
        roots.append(dict(file=f'character/mage/effect/animation/{name}.ani'))
    for name, count in [('normal', 2), ('dodge', 2), ('dust', 2), ('disappear', 4), ('lighting', 1)]:
        for i in range(1, count + 1):
            suffix = '' if count == 1 else str(i)
            roots.append(dict(file=f'passiveobject/character/mage/animation/icefield{name}{suffix}.ani'))
    tags = """THUNDERC_ELEC_LOOP THUNDERC_TARGET THUNDERC_MCIRCLE WZ_THUNDERC_01 WZ_THUNDERC_02
        SG_KNOCK THUNDERC_LIGHTNING THUNDER_STRIKE THUNDERC_ELEC_HIT
        WZ_CHILLINGF CHILLINGF_ICEWALL CHILLINGF_ICEWALL_HIT CHILLINGF_ICEWALL_OUT BLUNT_HIT
        WZ_ARCTICF_011 WZ_ARCTICF_012 WZ_ARCTICF_02 ARCTICF_MCIRCLE ARCTICF_ICE_IN
        ARCTICF_ICE_OUT ARCTICF_HIT""".split()
    return roots, [dict(tag=tag) for tag in tags]
