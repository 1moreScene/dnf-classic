"""元素师觉醒的原生对象、附层、发声和粒子加载项。"""
from noirpera_apc_audit import registry

# 5F99B1 直接从 NPK 获取贴图，不能靠 ANI 的 [IMAGE] 追到这里。
EXTRA_IMAGES = {'sprite/character/mage/effect/elementalshower/dummy.img'}


def declarations(pvf):
    """72DC00 选择四个 OBJ，750000 加载光标，5F9540 独立播放落地和爆裂声。"""
    objects = registry(pvf, 'passiveobject')
    roots = [dict(file=objects[i]) for i in range(23033, 23037)]
    roots += [dict(file='character/mage/' + path) for path in
              ('particle/elementalshower.ptl', 'effect/animation/elementalshowerarea.ani')]
    roots += [dict(file='common/commoneffect/particle/elemental_tolerance_' + element + '_down.ptl')
              for element in ('fire', 'water', 'dark', 'light')]
    tags = """ARCTICF_MCIRCLE ASTORM_LOOP WZ_ASTORM R_ASTORM_CRASH
        ASTORM_EXP_FIRE ASTORM_EXP_WATER ASTORM_EXP_DARK ASTORM_EXP_LIGHT""".split()
    return roots, [dict(tag=tag) for tag in tags]
