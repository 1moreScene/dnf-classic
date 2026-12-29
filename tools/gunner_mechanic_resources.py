"""由本地 Citris-60 的机械师动作、怪物、被动对象和粒子引用重建增量资源。"""
import argparse
import posixpath
import re
from pathlib import Path
from gunner_skill_resources import (ROOT, Archive, animation_sound_tags, audio, build, filename_key,
                                    hit_wav_tags, parse, read_index, registry, sha)

CLIENT = Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60'
OUTPUT = ROOT / 'dnf-client'
MANIFEST = ROOT / 'docs/pvf-script/evidence/gunner-mechanic-resources.txt'


def collect(client=CLIENT, output=OUTPUT):
    """从施放入口遍历 MOB、OBJ、PTL、ANI 与 ATK，复用已有的 IMG。"""
    origin = Archive.open(client / 'Script.pvf')
    pvf = Archive.open(output / 'Script.pvf')
    images, sounds, scripts, paths = set(), set(), [], set()
    for line in MANIFEST.read_text().splitlines():
        if not line or line.startswith('#'):
            continue
        if line.lower().endswith('.img'):
            images.add('sprite/' + line.lower().removeprefix('sprite/'))
        elif '/' in line:
            paths.add(line.lower())
        else:
            sounds.add(line)
    for kind, ids in [('monster', {60002,60003,60004,60013,60014,60015,60016,60017,60018,60019,60025}),
                      ('passiveobject', {22016,22214,22215,22216,*range(22222,22229),*range(22247,22253),22255,22256,22257})]:
        index = {row['id']: row['path'] for row in registry(origin, f'{kind}/{kind}.lst')}
        paths.update(index[k] for k in ids)
    for path in origin.by_path:
        if path.endswith('.ani') and path.startswith(('passiveobject/character/gunner/animation/g1/',
              'passiveobject/character/gunner/animation/g2/', 'passiveobject/character/gunner/animation/g3/',
              'character/gunner/effect/animation/gaebolgpunch','passiveobject/character/gunner/animation/gaebolgpunch',
              'monster/gunner/robot/fightingspirit_ani/')):
            paths.add(path)
    pending = list(paths)
    while pending:
        path = pending.pop()
        raw = origin.read(path)
        assert raw == pvf.read(path), path
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for item in parse(raw)['image_paths']:
                name = item['text'].lower().replace('\\','/')
                if name and '%' not in name:
                    images.add('sprite/' + name.removeprefix('sprite/'))
        elif not path.endswith('.atk'):
            for ref in re.findall(rb'`([^`]+\.(?:ani|atk|ptl|act))`', raw, re.I):
                name = ref.decode('cp949').lower().replace('\\','/')
                if name not in origin.by_path:
                    name = posixpath.normpath(posixpath.join(posixpath.dirname(path),name))
                if name not in paths:
                    paths.add(name)
                    pending.append(name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith('gunner_mechanic_'):
            with pack.open('rb') as stream:
                images.difference_update(e['path'].lower() for e in read_index(stream,pack.stat().st_size,key))
    sounds.update(animation_sound_tags(pvf, sorted(p for p in paths if p.endswith('.ani'))))
    sounds.update(hit_wav_tags(pvf, sorted(p for p in paths if p.endswith('.atk'))))
    return images, sorted(scripts, key=lambda row: row['path']), sounds


def prepare(client, output, collected=None):
    """独立和全量打包共用资源闭包，斗志机器人的长音效按原始 Ogg 登记。"""
    images, scripts, sounds = collected if collected is not None else collect(client, output)
    build(client, output, images, 'gunner-mechanic-resources.json', scripts,
          'gunner_mechanic', refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True,
          breakables=sounds, breakable_group='gunner-mechanic')
    audio(client, output, False, refresh_manifest=True,
          breakables={'FINALSPIRIT'}, breakable_group='gunner-mechanic-spirit')


def main():
    """只重建机械师独立资源清单和增量包。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    parser.add_argument('--client',type=Path,default=CLIENT)
    args = parser.parse_args()
    images, scripts, sounds = collect(args.client)
    print(len(scripts), '脚本', len(images), '增量 IMG', len(sounds), '声音标签')
    if args.build:
        prepare(args.client, OUTPUT, (images, scripts, sounds))
    else:
        print(*sorted(images),sep='\n')


if __name__ == '__main__':
    main()
