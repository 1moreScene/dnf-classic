"""按 70EABD、7108B3、71275A 和 67847C 的发射链核对男漫游动作与图形。"""
import argparse
import re
from gunner_skill_resources import (
    ROOT, Archive, character_paths, parse, animation_sound_tags, sha,
    filename_key, read_index, build, audio, load_sources,
)

CLIENT = load_sources()['client']
PREFIX = 'gunner_ranger_rapid'
OUTPUT = ROOT / 'dnf-client'


def collect(client=CLIENT, output=OUTPUT):
    """从本版 CHR、同版原生 ANI 名和角色脚本取路径，避免归档其它职业资源。"""
    pvf = Archive.open(output / 'Script.pvf')
    original = Archive.open(client / 'Script.pvf')
    paths = character_paths(pvf, 'character/gunner/gunner.chr', 'etc motion', [15, *range(25, 34), *range(40, 46)])
    paths.update(character_paths(pvf, 'character/gunner/atgunner.chr', 'etc motion', [*range(25, 34), *range(40, 46)]))
    paths.update(name for name in pvf.by_path if re.fullmatch(
        r'character/gunner/effect/animation/(walkshoot/(?:(?:at)?body.*|bullet|shadow[123]|shoot[12])|'
        r'multiheadshot/(?:range|shoot)|bullet/randomshoot|shooteffect/(?:randomshootbody[12]|randomshootfire|desperado)|'
        r'musketdust/(?:musketdustsmall[145]|musketdustlarge))\.ani', name))
    paths.update(('character/gunner/effect/particle/automaticshell.ptl',
                  'skill/atgunner/walkshoot.skl', 'skill/atgunner/multiheadshot.skl',
                  'skill/gunner/randomshoot.skl', 'skill/gunner/walkshoot.skl', 'skill/gunner/multiheadshot.skl'))
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update('''GN_MOVESHOT GN_RANDOMSHOT R_GN_RANDOMSHOT_CHANGE R_GUN_GRAZE_LOOP R_BOWGUN_GRAZE_LOOP
                  R_QUICK_MOTION MULTI_HEADSHOT GUN_ROTATE BOWGUN_ROTATE GUN_DRAW3 BOWGUN_DRAW3 R_FG_MVSHOT'''.split())
    images, scripts = set(), []
    for path in sorted(paths):
        body = pvf.read(path)
        assert body == original.read(path), path
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        if path.endswith('.ani'):
            for value in parse(body)['image_paths']:
                name = value['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    return scripts, images, sounds


def missing(images, rebuild=False, output=OUTPUT):
    """扫描已处理的 IMG 目录，重复生成时只排除本清单管理的包。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    wanted = images.copy()
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not rebuild or not pack.name.startswith(PREFIX + '_'):
            with pack.open('rb') as file:
                wanted.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    return wanted


def prepare(client=CLIENT, output=OUTPUT):
    """复用已核实的本地工具，仅重包本组使用且未在项目中的条目。"""
    scripts, images, sounds = collect(client, output)
    wanted = missing(images, True, output)
    build(client, output, wanted, PREFIX + '-resources.json', scripts, PREFIX, refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group=PREFIX)
    print(len(scripts), '脚本', len(wanted), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare()
    else:
        print(*sorted(missing(collect()[1])), sep='\n')
