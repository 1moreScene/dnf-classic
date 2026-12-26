"""收集 823F30、5E9F60、823890、823920 和 6D1BB0 在运行时指定的粒子与效果音。"""
from audio_resources import build as build_audio
from dungeon_resources import collect_maps
from monster_resources import animation_resources
from pvf_paths import relative
from town_area_resources import Archive, ROOT, load_sources, sha
import re


def build():
    """只补充原 MOB 静态引用之外的资源，已有共享声音由公共打包器去重。"""
    client = load_sources()["client"]
    root = ROOT / "dnf-client"
    pvf = Archive.open(root / "Script.pvf")
    scripts, images = {}, set()
    sounds = {
        "B_RELIGION_01", "B_RELIGION_DIE", "R_B_RELIGION_DMG", "R_KATANAA_HIT",
        "R_B_RELIGION_ATK", "B_RELIGION_SWING", "B_RELIGION_THROW", "NEN_GUARD",
        "CONDTION_LIGHT", "THROW_STONE", "POWER_DOWN", "BELIEVER_FIND", "BELIEVER_DMG",
        "BELIEVER_DIE", "KNIFE_HIT",
    }
    animations = set()
    for path in ("monster/zealotrebirth/particle/dust.ptl",
                 "common/commoneffect/particle/monsterpowerdown.ptl"):
        particle = pvf.read(path)
        scripts[path] = sha(particle)
        motions = re.findall(r"`([^`]+\.ani)`", particle.decode("cp949"), re.I)
        if not motions:
            raise ValueError(path)
        animations.update(relative(path, motion) for motion in motions)
    for ani in sorted(animations):
        data = pvf.read(ani)
        scripts[ani] = sha(data)
        animation_resources(data, images, sounds)
    collect_maps(client, root, images, scripts, "bloodhell", True,
                 package_name="dungeon_bloodhell_{sha256}")
    report = build_audio(client, root, False, breakables=sounds, breakable_group="bloodhell",
                         refresh_manifest=True, content_addressed=True)
    if report.get("missing_roots"):
        raise ValueError(report["missing_roots"])
    print("天帷禁地", sorted(images), len(report["tags"]))


if __name__ == "__main__":
    build()
