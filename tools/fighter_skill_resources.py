"""从当前 Citris 60 的 CHR、MOB、OBJ、PTL 与原生动作递归收集格斗家转职前技能。"""
import argparse
import json
import posixpath
import re
from character_resources import ROOT, build, load_sources, sha
from common_skill_resources import Archive, animation_sound_tags, character_paths, parse, registry
from audio_resources import build as audio, hit_wav_tags


def dependencies(pvf):
    """保留 CHR 空槽，显式列出 EXE 加载的附层及独立的消失动作。"""
    fighter = 'character/fighter/fighter.chr'
    paths = character_paths(pvf, fighter, 'etc motion', [0, 3, 4, 5, 11, *range(62, 67)])
    paths.update(character_paths(pvf, fighter, 'etc attack info', [2, 3, 4, 6, *range(30, 34)]))
    for motion in range(1, 4):
        for phase in (1, 2):
            paths.update(character_paths(pvf, fighter, f'throw motion {motion}-{phase}', [0]))
    effects = ['suplexdust', 'energyball/cast', 'energyball/shoot', 'earthbreakhit',
               'stomp/kick', 'stomp/lastkick', 'stomp/hit', 'stomp/lasthit']
    effects.extend(f'dashafterdash/dashafterdash{i}l{suffix}'
                   for suffix, first in [('b', 1), ('s', 2)] for i in range(first, 5))
    paths.update(f'character/fighter/effect/animation/{name}.ani' for name in effects)
    paths.update(f'common/commoneffect/particle/{name}{size}.ptl'
                 for name in ('dustdown', 'waterbubble', 'snowdown') for size in ('large', 'small'))
    paths.update(('character/fighter/particle/energyball.ptl',
                  'passiveobject/character/fighter/particle/throwsandparticle1.ptl',
                  'passiveobject/character/fighter/particle/throwsandparticle2.ptl',
                  'monster/fighter/fighterillusion.mob',
                  'monster/fighter/animation/illusiondestroy.ani',
                  'monster/fighter/animation/illusiondestroyeffect.ani'))
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update(table[i] for i in (21001, 21002, 21004, 21031, 21032))
    return expand(pvf, paths, table)


def expand(pvf, paths, table):
    """共用 OBJ、MOB、PTL 的相对路径和对象表展开，保留脚本本身供核对。"""
    todo = list(paths)
    while todo:
        path = todo.pop()
        if path.endswith(('.ani', '.atk')):
            continue
        raw = pvf.read(path)
        refs = {table[int(i)] for i in re.findall(rb'\[object\]\s+\x60\x60\s+(\d+)', raw)}
        for name in re.findall(rb'\x60([^\x60]+\.(?:ani|atk|ptl|act))\x60', raw, re.I):
            name = name.decode('ascii').lower().replace(chr(92), '/')
            if name not in pvf.by_path:
                name = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
            refs.add(name)
        todo.extend(refs - paths)
        paths.update(refs)
    return sorted(paths)


def collect(output):
    """剔除正式包已有图片；装备模板沿用现有穿戴系统和调色板。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths = dependencies(pvf)
    return collect_paths(pvf, output, paths)


def collect_paths(pvf, output, paths, extra_groups=(), extra_sounds=None):
    """以运行时确实挂载的图包为差集，动画、攻击音效逐项取原路径。"""
    images, scripts = set(), []
    for path in paths:
        raw = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace(chr(92), '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    # 只复用选人、RoomCombat 和两种地图入口均会挂载的清单。其他场景的同名图不能保证可见。
    for group in ('job', 'dungeon-vehicle', 'dungeon-monster-objects', 'dungeon-monster-actions', *extra_groups):
        manifest = output / (group + '-resources.json')
        if manifest.exists():
            for pack in json.loads(manifest.read_text('utf8'))['packages']:
                if (output / pack['output']).is_file():
                    images.difference_update(e['path'].lower() for e in pack['entries'])
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    if extra_sounds is not None:
        sounds.update(extra_sounds)
        return images, scripts, sounds
    sounds.update("""FT_SIT FT_KENSIN KENSIN_APPEAR KENSIN_DISAPPEAR FT_HOLD FT_SUPLEX HOLD G_SUPLEX_START
        SUPLEX_HIT R_SHOCKWAVE_HIT G_LOWKICK R_FT_KICK_LOW FT_SKYSTEP R_FT_ATK FT_HOSHIN FT_JUMP FT_KMKANG
        FLAMES_EXPLOSION BL_SHELL_HIT FT_NENTAN FT_HELLTER HELLTER NEN_BEGIN NEN_HIT FG_HIT_01
        SAND_SPREAD SAND_DROP""".split())
    return images, scripts, sounds


def prepare(client, output):
    """通过公共维护工具重打增量图包，并为原始音效生成独立来源清单。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, 'fighter-skill-resources.json', scripts, 'fighter_skill', refresh_manifest=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='fighter-skill')
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
