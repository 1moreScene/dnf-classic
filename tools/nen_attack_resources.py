"""从 Citris-60 的六份 OBJ 和格斗家施法附层收集气功师攻击资源。"""
import re


def dependencies(pvf):
    """保留 OBJ 全部动作和攻击信息，补齐 EXE 直接创建的独立特效与声音。"""
    base = "passiveobject/character/fighter/"
    skills = ("energyball", "energyballcharge", "sajahu", "kikouken", "lightningdragon")
    paths = {"skill/fighter/" + name + ".skl" for name in skills}
    paths.update({
        "character/fighter/particle/energyball.ptl",
        "character/fighter/animation/lightningdragon.ani",
        base + "animation/energyballchargehit.ani",
    })
    for name in ("energyball", "roarstun", "energyfield", "lightningdragonhead",
                 "lightningdragonbody", "lightningdragontail"):
        path = base + name + ".obj"
        paths.add(path)
        for ref in re.findall(r"\x60([^\x60]+\.(?:ani|ptl|atk))\x60", pvf.read(path).decode("cp949"), re.I):
            paths.add(base + ref.lower())
    for effect in ("energyball/cast", "energyball/shoot", "energyball/charge", "energyball/fullcharge",
                   "roarstun1", "roarstun2", "energyfield/charge_ball", "energyfield/charge_body",
                   "energyfield/gigong_body", "lightningdragon/start-back",
                   "lightningdragon/character", "lightningdragon/start-front"):
        paths.add("character/fighter/effect/animation/" + effect + ".ani")
    return paths, {
        "FT_NENTAN", "NEN_BEGIN", "NEN_HIT", "CHASERP_PRESS", "FT_NEN_CANNON_GET",
        "FT_NEN_CANNON_SHOT", "FT_SAJAHU_CAST", "SAJAHU_SPREAD", "ARCTICF_HIT",
        "ENERGYING", "FT_ENERGYING", "FT_ENERGY_SHOT", "ENERGY_EXPLOTION", "ASTORM_HIT_LIGHT",
        "NEN_DRAGONATK_START", "NEN_DRAGONATK_LOOP", "FT_NEN_DRAGON", "NEN_DRAGONATK_SHOT",
        "NEN_DRAGONATK",
    }
