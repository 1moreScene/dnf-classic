"""按原始枪械动作、弹体、手雷和大将军独立物件的引用装配增量包。"""
import argparse
import json
import posixpath
import re

from gunner_skill_resources import (
    ROOT, Archive, animation_sound_tags, audio, build, filename_key, hit_wav_tags, load_sources,
    parse, read_index, registry, sha,
)


def scripts(pvf):
    """角色的本机动作及附层由原调用指定，递归读取 OBJ、PTL 引用的动作与攻击资料。"""
    ids = {22209, 22210, 22213, 22220, 22221, 22253, 42003, *range(22229, 22237), *range(22242, 22247)}
    paths = {row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst') if row['id'] in ids}
    assert len(paths) == len(ids)
    for name in pvf.by_path:
        if name.startswith('character/gunner/') and re.fullmatch(
                r'(?:animation/(?:setrobot|command[12]|c4remote(?:ready|throw)|blackrose|crossshoot)'
                r'|effect/animation/(?:bullet/(?:advancedbullet|(?:flame|freeze)(?:bowgun|pistol|musket))'
                r'|hiteffect/(?:flame|freeze)bowgun|grenade/reload(?:light|water)(?:at)?'
                r'|shooteffect/(?:improvehitdelay|improvepiercing(?:loop)?|(?:up|down|jump|tread)(?:pistol|musket|handcannon|bowgun|revolver|automatic))'
                r'|(?:nielsniping|blackrose|c4remote|crossshoot)/(?!at).*|napalmbombshoot))\.ani', name[17:]):
            paths.add(name)
        if re.fullmatch(r'passiveobject/character/gunner/(?:animation/(?:napalmbomb/areafire[12]|blackroseeffectconcentric\d)\.ani'
                        r'|particle/(?:blackrose.*|flashminedestroy|napalmbombareafirelight)\.ptl)', name):
            paths.add(name)
    paths.update(['character/gunner/particle/napalmbomb.ptl', 'character/gunner/effect/particle/crossshot.ptl',
                  'common/commoneffect/animation/flashscreen.ani'])
    paths.update('character/mage/effect/animation/' + stem + suffix + '.ani'
                 for stem in ('magiconcharge', 'magicfullcharge') for suffix in ('01', '02'))
    todo = list(paths)
    while todo:
        path = todo.pop()
        if path.endswith(('.ani', '.atk')):
            continue
        for match in re.findall(rb'`([^`]+\.(?:ani|atk|ptl))`', pvf.read(path), re.I):
            name = match.decode('ascii').lower().replace('\\', '/')
            if name not in pvf.by_path:
                name = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
            if name not in paths:
                paths.add(name)
                todo.append(name)
    return sorted(paths)


def collect(output):
    """只给枪口的两个弹种填充 728EE0 返回值。排除项目中已经可用的 IMG。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths = scripts(pvf)
    images = {'sprite/character/gunner/effect/nielsniping/' + p + '.img'
              for p in ('gauge_bar', 'gauge', 'bullet', 'scope_frame')}
    images.add('sprite/common/etc/monolayer.img')
    records = []
    for path in paths:
        raw = pvf.read(path)
        records.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for item in parse(raw)['image_paths']:
                name = item['text'].lower().replace('\\', '/')
                if '/shooteffect/' in path and '%d%d' in name:
                    images.update('sprite/' + name % (0, v) for v in (0, 1))
                elif name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    # 动作回放和非地下城场景不会挂载地下城地图包。仅对角色入场时共同挂载的包去重。
    for group in ('character', 'appearance', 'job', 'character-action', 'initial-skill',
                  'common-skill', 'gunner-skill'):
        shared = json.loads((output / (group + '-resources.json')).read_bytes())
        for item in shared.get('packages', []):
            pack = output / item['output']
            with pack.open('rb') as f:
                images.difference_update(e['path'].lower() for e in read_index(f, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    sounds.update('''GN_METALJACKET GN_NSHOT GN_FLAMESHOT GN_ICESHOT BUFF_FLAMESHOT BUFF_ICESHOT R_FREEZE_SHOT
        FG_METALJACKET FG_NSHOT FG_FSHOT FG_ISHOT GN_FLASH_READY GN_FREEZE_READY FG_FLASHER_READY
        FG_FREEZER_READY FLASH_GRENADE_BOMB FREEZE_GRENADE_BOMB LASER_HIT_02 ICICLE_HIT CROSS_SHOT
        GN_FLASHMINE GN_C4_FIRE GN_SNIPING FG_FLASHMINE FG_C4_FIRE FG_SNIPING R_FG_SNIPING_SUC R_FG_SNIPING_FAIL C4_READY C4_LOOP SNIPING_SHOT SNIPING_BULLET SNIPING_START
        R_GN_SNIPING_SUC R_GN_SNIPING_FAIL BOMB_05 SIZZLE_HIT FIRE_EXPLOSION_CREATE NAPALM_SHOT GN_BURNING_SHOT
        GN_CANNONBALL_GET CANNONBALL_READY SIZZLE_LOOP ENERGY_CHARGE ENERGY_CHARGE_END
        GN_BLACKROSE BL_BIGROSE BL_CONCENTRIC_FIRE BL_COUNT BL_IN BL_OUT BL_SHOTCUN BL_RIFLE_001
        BL_RIFLE_002 BL_SHELL BL_SHELL_CRASH BL_THROW_ROSE BL_ROSE_BURST BL_ENTRANCE BL_SHELL_HIT R_SHOTGUNA_HIT R_GUN_HIT'''.split())
    sounds.update(f'BL_{name}_{state}' for name in ('RO', 'AN', 'OL', 'ES') for state in ('ATK', 'ATK2', 'OUT'))
    return images, records, sounds


def main():
    """保留现有通用包不变，每次核验增量清单和原始来源。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    output = ROOT / 'dnf-client'
    images, records, sounds = collect(output)
    print(len(records), '脚本', len(images), '图像', len(sounds), '声音')
    if parser.parse_args().build:
        client = load_sources()['client']
        build(client, output, images, 'gunner-spitfire-resources.json', records, 'gunner_spitfire',
              refresh_manifest=True, extend_packages=True)
        audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='gunner-spitfire')
    else:
        print(*sorted(images), sep='\n')


if __name__ == '__main__':
    main()
