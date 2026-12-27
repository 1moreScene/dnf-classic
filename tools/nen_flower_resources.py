"""Citris-60 雷霆背摔、千莲怒放和乱舞千叶花的脚本、运行时附层与音效。"""


def dependencies(pvf):
    """按 6EF295、7D5A60、7D6A26、651A49 和 6D9320 的路径收集资源。"""
    paths = {
        "common/commoneffect/animation/flashscreen.ani",
        "character/fighter/animation/nenflower.ani",
        "monster/fighter/nenflower.mob",
        "passiveobject/character/fighter/nenflowerblast.obj",
        "passiveobject/character/fighter/attackinfo/nenflowerblast.atk",
        "passiveobject/character/fighter/thunderbolt.obj",
        "passiveobject/character/fighter/attackinfo/thunderbolt.atk",
        "passiveobject/common/animation/thunderbolt.ani",
        "passiveobject/character/fighter/particle/nenflower.ptl",
        "passiveobject/character/fighter/particle/nenflowerdisappear.ptl",
    }
    roots = (
        "character/fighter/effect/animation/nenflower/",
        "character/fighter/effect/animation/nenshield/",
        "monster/fighter/animation/nenflower/",
        "passiveobject/character/fighter/animation/nenflower/",
    )
    paths.update(row["path"] for row in pvf.entries
                 if row["path"].startswith(roots) and row["path"].endswith(".ani"))
    sounds = {
        "FT_NENKA", "FT_NEN_FLOWER_EXPLOSION", "NEN_FLOWER_EXPLOSION",
        "NENWHA_SEED", "NENWHA_FLOWER", "NEN_FLOWER_BLOW", "NEN_FLOWER_LIGHT",
        "NENWHA_DISAPPEAR_READY", "NENWHA_EXPLOSION_READY",
        "NEN_SHIELD_LOOP", "NEN_SHIELD_DMG", "NEN_SHIELD_SCATTER", "THUNDER_STRIKE",
    }
    return paths, sounds
