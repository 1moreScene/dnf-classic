"""68E0C0与68E780实际资源赋值调用的闭包，不以目录近似或资源名猜测对象。"""
from pvf_paths import relative


def declarations(pvf):
    """三档构造、方向动画外的共用尾层和大成功首帧独立层均来自原字面实参。"""
    base='passiveobject/character/mage/enhancedmagicmissile.obj'
    paths=[f'Animation/EnhancedMagicMissile/Familiar/{name}.ani' for name in
        ('fail_n','fail_d','Fail1','Fail2','success_n','success_d','great_n','great_d','Great1','Great2')]
    paths += [f'Animation/EnhancedMagicMissile/Tail{i}.ani' for i in range(1,6)]
    paths += [f'character/mage/effect/animation/familiar/{name}.ani' for name in
        ('flashfail','flashsuccess1','flashsuccess2','flashgreat1','flashgreat2')]
    rows=[]
    for name in paths:
        path=name.lower() if name.startswith('character/') else relative(base,name)
        if path not in pvf.by_path:raise ValueError(f'原强化魔法星弹资源缺失: {path}')
        rows.append(dict(entry='68E0C0',file=path))
    path=relative(base,'Animation/EnhancedMagicMissile/Familiar/great_d2.ani')
    if path not in pvf.by_path:raise ValueError(f'原强化魔法星弹独立层缺失: {path}')
    rows.append(dict(entry='68E780',file=path))
    return rows,[dict(entry='68D100',tag='ARCTICF_MCIRCLE')]
