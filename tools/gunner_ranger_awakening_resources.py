"""枪神 64、66 的 Citris-60 增量资源。只写专属 NPK 和清单。"""
import argparse
from gunner_skill_resources import (
    ROOT, Archive, animation_sound_tags, audio, build, character_paths,
    filename_key, hit_wav_tags, load_sources, parse, read_index, sha,
)

PREFIX = 'gunner_ranger_awakening'
GROUP = 'gunner-ranger-awakening'


def collect(client, output):
    """按 CHR 动作序号与 EXE 直接引用跟踪角色、枪口、子弹、击中特效和声音。"""
    pvf = Archive.open(output / 'Script.pvf')
    source = Archive.open(client / 'Script.pvf')
    actor = 'character/gunner/gunner.chr'
    paths = character_paths(pvf, actor, 'etc motion', [*range(25, 34), *range(53, 59)])
    paths.update(character_paths(pvf, actor, 'etc attack info', [8]))
    paths.update('character/gunner/effect/animation/' + name + '.ani' for name in (
        'desperado/gun', 'desperado/burst', 'desperado/ready1crash', 'desperado/ready2crash1',
        'desperado/ready2crash2', 'desperado/ready3crash', 'hiteffect/suddendeath',
        'bullet/desperado', 'bullet/desperadoaerial', 'bullet/desperadoeffect',
        'shooteffect/desperado', 'shooteffect/desperadoaerial',
    ))
    paths.update(['common/hiteffect/animation/knocksmall.ani', 'data/skill/gunner.sd',
                  'skill/gunner/desperado.skl', 'skill/gunner/suddendeath.skl'])
    images, scripts = set(), []
    for path in sorted(paths):
        body = pvf.read(path)
        assert body == source.read(path), path
        scripts.append(dict(path=path, bytes=len(body), sha256=sha(body)))
        if path.endswith('.ani'):
            for v in parse(body)['image_paths']:
                name = v['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add('sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for p in (output / 'ImagePacks2').glob('*.npk'):
        if not p.name.startswith(PREFIX):
            with p.open('rb') as stream:
                images.difference_update(e['path'].lower() for e in read_index(stream, p.stat().st_size, key))
    tags = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    tags.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    tags.update('''GN_SJ_START SG_GUN_SPIN SG_CRASH SG_GUN_OVER_01 SG_GNSPIN_01
        GN_SJ_SPIN SG_GNSPIN_02 SG_GNSPIN_03_LOOP SG_GNJUMP GN_MIRACLE SG_GNLANDING SG_KNOCK
        GN_PUNISHER_END_02 R_SG_GUN_SHOT SG_GUN_HIT SG_MON_CRASH SUDDEN_DEATH'''.split())
    return images, scripts, tags


def prepare(client, output, write=True):
    """使用项目现有维护工具重建所缺 IMG，并按 audio.xml 解析随机组。"""
    images, scripts, sounds = collect(client, output)
    if write:
        build(client, output, images, GROUP + '-resources.json', scripts, PREFIX,
              refresh_manifest=True, extend_packages=True)
        audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group=GROUP)
    print(len(scripts), '脚本', sorted(images), sorted(sounds))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    prepare(load_sources()['client'], ROOT / 'dnf-client', parser.parse_args().build)
