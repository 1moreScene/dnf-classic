"""按散打和武神的职业动作、附层及被动对象收集 Citris-60 增量。"""
import argparse
from character_resources import ROOT, build, load_sources
from audio_resources import build as audio
from fighter_skill_resources import Archive, character_paths, collect_paths, expand, registry
import counted_gauge_resources
import striker_combo_resources
import striker_kick_resources


def dependencies(pvf):
    """6EDF3D、6F0022、6F2319 的 CHR 实参和原命中回调的独立动画。"""
    fighter = 'character/fighter/fighter.chr'
    paths = character_paths(pvf, fighter, 'etc motion', [1, 15, 41])
    paths.update(character_paths(pvf, fighter, 'etc attack info', [0, 10, 11]))
    table = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    paths.update([table[21009], 'passiveobject/character/fighter/animation/closepunchsubfront.ani'])
    layers = ['shouldercharge/up', 'shouldercharge/down', 'closepunchexecute',
              'crashlowkick/kick', 'crashlowkick/bonenormal', 'crashlowkick/bonedodge',
              'aimvitalpoint', 'aimvitalpointdust', 'muscleshift', 'powerupondash/maintain',
              'powerupondash/dashfloor', 'powerupondash/dashnormal']
    paths.update('character/fighter/effect/animation/' + layer + '.ani' for layer in layers)
    sounds = set('G_SHOULDER FT_ONEINCH ONE_INCH_PUNCH G_BONECRUSHER R_FT_KICK_LOW '
                 'FT_FATAL_SPOT BUFF_FATAL_POINT FT_SHIFT_MODE STAMPEDE_WALK CANCEL_EFFECT'.split())
    for module in (striker_combo_resources, striker_kick_resources):
        scripts, tags = module.dependencies(pvf)
        paths.update(scripts)
        sounds.update(tags)
    return expand(pvf, paths, table), sounds


def collect(output):
    """只从角色与战斗确实加载的清单扣除已有图片。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths, sounds = dependencies(pvf)
    images, scripts, sounds = collect_paths(pvf, output, paths, ('fighter-skill', 'nen-skill'), sounds)
    return images, sorted(scripts, key=lambda item: item['path']), sounds


def prepare(client, output):
    """增量图包与声音各自保留来源及摘要，缺失原声仅列入清单。"""
    counted_gauge_resources.prepare(client, output)
    images, scripts, sounds = collect(output)
    build(client, output, images, 'striker-skill-resources.json', scripts, 'striker_skill',
          refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds,
          breakable_group='striker-skill')
    print(client, len(scripts), '脚本', len(images), '图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
