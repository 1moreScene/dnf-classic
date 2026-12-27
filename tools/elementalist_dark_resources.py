"""按 Citris60 的 74F1F2、750579、750C5E 和三个派生物件列出额外资源。"""
from noirpera_apc_audit import registry


def declarations(pvf):
    """OBJ 自带的 ANI 与 ATK 交给 collect_apcs，补齐运行时拼接的图层和 PTL。"""
    objects = registry(pvf, 'passiveobject')
    roots = [dict(file=objects[index]) for index in (23012, 23015, 23025)]
    roots += [dict(file='character/mage/particle/void.ptl'),
              dict(file='passiveobject/character/mage/particle/blackholeexp.ptl')]
    roots += [dict(file=f'character/mage/effect/animation/sunburst{kind}{i}.ani')
              for kind in ('floor', 'cast') for i in (1, 2)]
    roots += [dict(file=f'passiveobject/character/mage/animation/sunburstlayer{i}.ani')
              for i in range(1, 6)]
    tags = """R_WZ_VOID_READY R_WZ_VOID VOID ZIEG_HIT
        R_WZ_SUNBURST_READY R_WZ_SUNBURST SUN_BURST FG_HIT_01
        WZ_NIGHTH_01 WZ_NIGHTH_02 NIGHTH_IN NIGHTH_LOOP NIGHTH_OUT NIGHTH_HIT"""
    return roots, [dict(tag=t) for t in tags.split()]
