"""气功师环绕、念气罩与念兽的原版依赖入口。"""


def dependencies(pvf):
    """按 6F728E、651F90、6F9DE4 与 6DA180 的原动作表列出入口。"""
    from re import findall

    base = "character/fighter/"
    objects = "passiveobject/" + base
    paths = {base + "particle/spiralnen.ptl"}
    for name in ("spiralnen", "nenguard"):
        paths.add(objects + name + ".obj")
        paths.add(objects + "animation/" + name + ".ani")
        paths.add(objects + "attackinfo/" + name + ".atk")
    for suffix in ("floor", "effect"):
        paths.add(objects + "animation/nenguard" + suffix + ".ani")
    for suffix in range(1, 5):
        paths.add(objects + f"animation/spiralnentail{suffix}.ani")
    for suffix in ("1", "2", "3", "4", "5", "_dash", "_jump"):
        paths.add(base + "effect/animation/nenmonster/whitetiger/rn" + suffix + ".ani")
    chr_text = pvf.read(base + "fighter.chr").decode("cp949", "replace")
    for tag, start in (("etc motion", 47), ("etc attack info", 38)):
        rows = chr_text.split("[" + tag + "]")[1].split("[/" + tag + "]")[0]
        files = findall(r"`([^`]+)`", rows)
        paths.update(base + s.lower() for s in files[start : start + 7])
    for path in paths:
        pvf.read(path)
    return paths, {
        "FT_SPIRAL_NEN", "BUFF_SPIRAL_NEN", "SPIRAL_NEN_HIT", "FT_NEN_GUARD",
        "NEN_GUARD", "CONDTION_LIGHT", "NIGHTH_HIT", "FT_NEN_TIGER",
        "R_NEN_TIGERATK", "NEN_RIGERATK_FIN", "R_FT_ATK", "R_FT_KICK_AX",
        "KICK_AX", "JUMP_KICK", "R_FT_KICK_JUMP", "R_FT_PAM_BREAST",
    }
