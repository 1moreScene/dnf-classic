"""从 Citris-60 脚本与原生创建入口构建气功师技能资源增量。"""
import argparse
import nen_attack_resources
import nen_aura_resources
import nen_flower_resources
from audio_resources import build as audio
from character_resources import ROOT, build, load_sources
from fighter_skill_resources import Archive, collect_paths, expand, registry


def dependencies(pvf):
    """按对象工厂和职业入口列举根脚本，包括 5B828F、7D5526 和 6F7995。"""
    paths = {"monster/fighter/fighterillusionbomb.mob",
             "passiveobject/common/lightexplosion.obj",
             "common/commoneffect/animation/lightweapon.ani"}
    sounds = set("FT_KENSIN KENSIN_APPEAR KENSIN_DISAPPEAR FIRE_EXPLOSION_CREATE "
                 "FT_SUN_CURTAIN BUFF_SUNCURTAIN FT_FAST_FIST_BUFF BUFF_FASTFIST BUFF_ICON_SET".split())
    for module in (nen_attack_resources, nen_aura_resources, nen_flower_resources):
        scripts, tags = module.dependencies(pvf)
        paths.update(scripts)
        sounds.update(tags)
    table = {row["id"]: row["path"] for row in registry(pvf, "passiveobject/passiveobject.lst")}
    return expand(pvf, paths, table), sounds


def collect(output):
    """气功师与转职前动作共用一个角色装载入口。"""
    pvf = Archive.open(output / "Script.pvf")
    paths, sounds = dependencies(pvf)
    return collect_paths(pvf, output, paths, ("fighter-skill",), sounds)


def prepare(client, output):
    """仅重包现有清单未提供的 IMG，声音按原标签和声音组查找。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, "nen-skill-resources.json", scripts, "nen_skill", refresh_manifest=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group="nen-skill")
    print(len(scripts), "脚本", len(images), "新增图像", len(sounds), "声音标签")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", action="store_true")
    if parser.parse_args().build:
        prepare(load_sources()["client"], ROOT / "dnf-client")
    else:
        print(*sorted(collect(ROOT / "dnf-client")[0]), sep="\n")
