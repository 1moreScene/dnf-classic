"""追踪男枪炮师和狂暴者用到的 CHR、OBJ、PTL、ANI 和 ATK，只重封本地 Citris-60 的增量。"""
import argparse
import posixpath
import re

from character_resources import ROOT, build, filename_key, load_sources, read_index, sha
from common_skill_resources import Archive, animation_sound_tags, character_paths, parse, registry
from audio_resources import build as audio, hit_wav_tags


def dependencies(pvf):
    """从原生构造的对象、武器附层及粒子入口递归解析引用。"""
    gun = 'character/gunner/'
    obj = 'passiveobject/' + gun
    table = {r['id']: r['path'] for r in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths = {table[i] for i in (22017, 22203, 22204, 22206, 22211, 22218, 22237,
                                22238, 22239, 22240, 22241, 48012)}
    paths.update(character_paths(pvf, gun+'gunner.chr', 'etc motion', (17, 18, 19, 20, 21, 22, 37, 38, 39)))
    paths.update(character_paths(pvf, gun+'gunner.chr', 'etc attack info', (4,)))
    paths.update(gun+'effect/animation/'+n+'.ani' for n in
                 ['hitonsubweapon', 'shooteffect/steyrshoot', 'hiteffect/steyrhit', 'radarstuckdown', 'turningshoot'])
    paths.update(gun+x+'.ptl' for x in ('particle/subweapon/steyr', 'particle/subweapon/stinger',
                                        'particle/cannonball', 'effect/particle/flamethrowerboost'))
    paths.update(obj+'particle/'+x+'.ptl' for x in ('stingerdisjoint', 'stingersub', 'satelaser', 'satelaserburn', 'extruderstone'))
    paths.add('common/commoneffect/animation/gunneraimpointmark.ani')
    paths.update(x for x in pvf.by_path if x.endswith('.ani') and (
        x.startswith((obj+'animation/satelaser', obj+'animation/extruder/',obj+'animation/uraniumbomb/',
                      obj+'animation/stinger/smoke',obj+'animation/subweaponbulletsteyr',gun+'animation/command',
                      gun+'animation/extruder')) or
        x.startswith(gun+'effect/animation/') and re.search(
            r'/(satelaser|subweaponstuckdown|cannonball|extruder|subweapon/(laserrifleeffect|flamethrowerboost|steyrheavyrifle|stinger))/(?!at|uprapid|.*woman)', x)))
    # 54 退场缩放当前光束。已核对的构造、粒子和退场都未引用这一资源。
    paths.discard(obj+'animation/satelaserdisappeardust.ani')
    todo = list(paths)
    while todo:
        path = todo.pop()
        if path.endswith(('.ani', '.atk')):
            continue
        for name in re.findall(rb'`([^`]+\.(?:ani|atk|ptl))`', pvf.read(path), re.I):
            name = name.decode('ascii').lower().replace('\\', '/')
            if name not in pvf.by_path:
                name = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
            if name not in paths:
                paths.add(name)
                todo.append(name)
    return sorted(paths)


def collect(output):
    """与来源 PVF 逐项对比，复用其他清单中已有的 IMG。"""
    pvf = Archive.open(output / 'Script.pvf')
    original = Archive.open(load_sources()['client'] / 'Script.pvf')
    paths = dependencies(pvf)
    images, scripts = set(), []
    for path in paths:
        raw = pvf.read(path)
        if original.read(path) != raw:
            raise ValueError(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith('gunner_launcher_'):
            with pack.open('rb') as file:
                images.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    sounds.update('''GN_STEYR GN_CANNONBALL_GET GN_CANNONBALL_FIRE MIRACLE_BUFF DIFFUSION_GUN_EX DIFFUSION_GUN_CHARGE
        R_GN_FLAMETHROWER_SHOT GN_MVISION CANNONBALL_SHOT CANNONBALL_READY
        SATELLITE_CALL SATELLITE_FIRE SATELLITE_LOOP SATELLITE_BEAM_FADEOUT ELECTRIC_HIT GN_SBEAM SIZZLE_LOOP
        GN_LASER R_GN_LASER_SHOT G_LASERGUNB G_LASERGUNA R_LASERGUNA_HIT LASERGUN_CHARGE_LOOP
        EXTRUDER_BLACK_READY EXTRUDER_BLACK_LOOP GHOSTSLASH_CHARGE_END R_GN_URANIUM DROP_04 BOMB_EXPLOSION BOMB_06 BOMB_03
        GN_STINGER STINGER_SHOT STINGER_DROP STINGER_SEPARATE FIRE_PILLAR_HIT'''.split())
    return images, scripts, sounds


def prepare(client, output):
    """按专用前缀重新封包，不修改来源和其他职业的包。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, 'gunner-launcher-resources.json', scripts,
          'gunner_launcher', refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, content_addressed=True,
          breakables=sounds, breakable_group='gunner-launcher')
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
