"""Citris-60 远程格挡、复仇反击、双鹰回旋的同源增量资源。"""
import argparse
from gunner_skill_resources import (ROOT, Archive, parse, read_index, filename_key, sha,
                                   animation_sound_tags, audio, build, hit_wav_tags, load_sources)

PREFIX = 'gunner_ranger_hawk'


def collect(output):
    """读取实际引用的脚本、资源名和声音标签，过滤其它 NPK 中已安装的 IMG。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths = ['character/gunner/animation/' + name + '.ani' for name in
             ['bulletguard', 'countershootready', 'countershootshoot', 'doublegunhawkthrow', 'doublegunhawkcatch']]
    paths += ['character/gunner/effect/animation/' + name + '.ani' for name in
              ['bulletguard', 'bulletguardeffect', 'countershoot/shoot', 'countershoot/hand',
               'doublegunhawk/throw', 'doublegunhawk/catch', 'doublegunhawk/gun']]
    paths += ['character/gunner/attackinfo/countershoot.atk', 'passiveobject/character/gunner/doublegunhawk.obj',
              'passiveobject/character/gunner/attackinfo/doublegunhawk.atk']
    paths += sorted(p for p in pvf.by_path if p.startswith('passiveobject/character/gunner/animation/doublegunhawk/'))
    images, scripts = set(), []
    for path in paths:
        raw = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith(PREFIX + '_'):
            with pack.open('rb') as file:
                images.difference_update(e['path'].lower() for e in read_index(file, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    sounds.update(('REVENGE_SHOT', 'SWD_GUARDED', 'GN_DGUNHAWK_FIRST', 'GN_DGUNHAWK_SEC', 'GN_DGUNHAWK_THIRD',
                   'G_WREVOLVERA', 'GUNHAWK_GUN', 'GUNHAWK_12', 'GUNHAWK_3'))
    return images, scripts, sounds


def prepare(client, output):
    """重包当前技能需要的原始条目，不改其它职业归档。"""
    images, scripts, sounds = collect(output)
    build(client, output, images, 'gunner-ranger-hawk-resources.json', scripts, PREFIX,
          refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='gunner-ranger-hawk')
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    if parser.parse_args().build:
        prepare(load_sources()['client'], ROOT / 'dnf-client')
    else:
        print(*sorted(collect(ROOT / 'dnf-client')[0]), sep='\n')
