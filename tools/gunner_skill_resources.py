"""从 Citris-60 装配男女神枪手通用动作、子弹、装弹及粒子实际引用的增量资源。"""
import argparse
import posixpath
import re
from character_resources import ROOT, build, filename_key, load_sources, read_index, sha
from common_skill_resources import Archive, animation_sound_tags, character_paths, parse, registry
from audio_resources import build as audio, hit_wav_tags


def dependencies(pvf):
    """由 CHR 动作、原生附层、PTL、OBJ 和 MOB 逐层解析图像和声音的来源。"""
    chr_path = 'character/gunner/gunner.chr'
    paths = character_paths(pvf, chr_path, 'etc motion', (12, 13, 19, 20, 23, 24, 34, 36))
    paths.update(character_paths(pvf, chr_path, 'etc attack info', [2]))
    female = 'character/gunner/atgunner.chr'
    paths.update(character_paths(pvf, female, 'etc motion', (9, 10, 11, 12, 13, 14, 19, 20, 23, 24, 34, 36, 61)))
    paths.update(character_paths(pvf, female, 'etc attack info', (0, 1, 2, 3)))
    paths.update(f'character/gunner/atanimation/{name}{i}.ani'
                 for name in ('throw', 'momentarythrow') for i in (1, 2))
    paths.update(f'character/gunner/effect/animation/subweapon/{weapon}/{prefix}{direction}rapid{slot}.ani'
                 for prefix in ('', 'at') for weapon, direction in [('gatling', 'front'), ('gatling', 'up'), ('flamethrower', 'front')]
                 for slot in ('1a', '1b', '2a', '2b'))
    paths.update(('character/gunner/effect/particle/automaticshell.ptl',
                  'character/gunner/effect/animation/musketdust/musketdustsmall4.ani',
                  'character/gunner/effect/animation/musketdust/musketdustlarge.ani'))
    sources = ROOT / 'crates/game/src'
    skills = ('common/punisher', 'launcher/heavy', 'common/ammo', 'common/ordnance',
              'spitfire/grenade', 'common/shooting')
    files = [sources / 'jobs/gunner' / skill / 'mod.rs' for skill in skills]
    files.extend(sources / 'passive_object' / (name + '.rs') for name in ('heavy', 'silver', 'grenade'))
    for file in files:
        code = file.read_text('utf8')
        paths.update(re.findall(r'"((?:passiveobject|character)/[a-z0-9_./]+\.(?:ani|ptl))"', code))
    # 705710 以装备对应的三条 PTL 获取弹体。银弹附层仍然绘制原武器的弹体。
    paths.update(name.decode('ascii').lower() for name in
                 re.findall(rb'`([^`]+\.ptl)`', pvf.read('etc/gunnerdefaultguninfo.etc'), re.I))
    # 705E50 的普通三方向枪口和踏射共用 728EE0 的变化参数。
    paths.update(f'character/gunner/effect/animation/shooteffect/{direction}{kind}.ani'
                 for direction in ('up', 'down', 'jump')
                 for kind in ('pistol', 'musket', 'handcannon', 'bowgun'))
    paths.add("common/hiteffect/animation/knocksmall.ani")
    paths.update(f'character/gunner/particle/grenade{v}.ptl' for v in ('center', 'up', 'down', 'drop', 'jump'))
    # 原可见附层之外，PTL 的运动子弹和 610710 的定点创建共用被动对象登记。
    indices = {22201, 22207, 22214, 22219, 42006}
    for path in paths:
        if path.endswith('.ptl'):
            indices.update(map(int, re.findall(rb'\[object\]\s+\x60\x60\s+(\d+)', pvf.read(path))))
    for kind, wanted in [('monster', {60002}), ('passiveobject', indices)]:
        table = {row['id']: row['path'] for row in registry(pvf, f'{kind}/{kind}.lst')}
        paths.update(table[index] for index in wanted)
    todo = list(paths)
    while todo:
        path = todo.pop()
        if path.endswith(('.ani', '.atk')):
            continue
        for name in re.findall(rb'\x60([^\x60]+\.(?:ani|atk|ptl))\x60', pvf.read(path), re.I):
            name = name.decode('ascii').lower().replace('\\', '/')
            if name not in pvf.by_path:
                name = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
            if name not in paths:
                paths.add(name)
                todo.append(name)
    return sorted(paths)


def collect(output):
    """跳过角色各装备槽已安装的格式串及其他 NPK 已收录的同名 IMG。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths = dependencies(pvf)
    images, scripts = set(), []
    for path in paths:
        raw = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace('\\', '/')
                if '/shooteffect/' in path and '%d%d' in name:
                    # 银弹和普通弹分别为 3、4。固定 IMG（弩箭）直接使用 ANI 路径。
                    images.update('sprite/' + name % (0, variation) for variation in (3, 4))
                elif name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith('gunner_skill_'):
            with pack.open('rb') as file:
                images.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    sounds.update('''GN_AIRSHOT GN_BINGO GN_SILVERSHOT BUFF_SILVERSHOT R_SILVER_SHOT CONDITION_LIGHT_ADD
        ROBOT_SET_01 GN_LADNRUNNER GN_BURST_READY GRENADE_LOAD GN_GRENADE GRENADE_MISS
        FIRE_EXPLOSION_CREATE FIRE_PILLAR_HIT THROW_GRENADE_LOOP G_MACHINEGUNA GN_GATTLING
        GN_FLAMETHROWER FLAMETHROWER_FIRE FLAMETHROWER_LOOP SUBWEAPON_GRAB MACHINEGUN_OVERHIT
        BBQ_STUCK R_MACHINEGUNA_HIT SIZZLE_HIT R_GN_BBQ SUBWEAPON_DRAW LIFT_UP GN_PUNISHER R_GN_PUNISHER_END
        PUNISHER_SWING R_SHOCKWAVE_HIT GUN_DRAW1 BOWGUN_DRAW1 BOWGUN_DRAW3 BOWGUN_GRAB GUN_IN BOWGUN_IN
        FG_SKYSHOT FG_HIGH_SLIDING FG_SSHOT R_FG_LRUNNER FG_BURSTER_READY FG_GRENADE
        FG_GATTLING FG_FGUN R_FG_BBQ FG_SPGUN_SLIDING R_FG_SPGUN
        R_FG_MROSE R_FG_TOPSPIN DOWN_LIGHT DOWN_MIDDLE DOWN_HEAVY STEP_ON'''.split())
    return images, scripts, sounds


def prepare(client, output):
    """只用原客户端中按目录定位的条目重包，并由两个清单分别记录来源。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, 'gunner-skill-resources.json', scripts, 'gunner_skill', refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='gunner-skill')
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
