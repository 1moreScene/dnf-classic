"""按 CHR 和原生入口重包技能 35 两性动作、女枪 10、26、51、94 的关联 IMG 与音频。"""
import argparse
from common_skill_resources import character_paths
from dungeon_resources import collect_maps
from gunner_skill_resources import (ROOT, Archive, parse, read_index, filename_key, sha,
                                    animation_sound_tags, audio, hit_wav_tags, load_sources)

GROUP = 'at_ranger_sonic'


def collect(output):
    """读取原动作、攻击资料和实际渲染的切割第一层，过滤其他归档已安装的 IMG。"""
    pvf = Archive.open(output / 'Script.pvf')
    paths = set()
    for actor in ('gunner', 'atgunner'):
        chr_path = f'character/gunner/{actor}.chr'
        paths.update(character_paths(pvf, chr_path, 'etc motion', [46]))
        paths.update(character_paths(pvf, chr_path, 'etc attack info', [5]))
        paths.add(f'skill/{actor}/airraid.skl')
    # 70F19D 仅女枪使用 BulletGuardAT，共用的枪与枪口图层由 gunner-ranger-hawk 装载。
    paths.update(character_paths(pvf, 'character/gunner/atgunner.chr', 'etc motion', [16, 49, 50, 51, 52]))
    paths.update(character_paths(pvf, 'character/gunner/atgunner.chr', 'etc attack info', [7]))
    paths.add('character/gunner/effect/animation/bulletguardat.ani')
    paths.update('character/gunner/effect/animation/' + name + '.ani'
                 for name in ('airraid', 'atairraid', 'atairraiddust'))
    paths.update(p for p in pvf.by_path if 'veiledcut' in p
                 and p.startswith('passiveobject/character/gunner/')
                 and p.endswith(('.obj', '.atk', '1.ani')))
    scripts, images = [], set()
    for path in sorted(paths):
        raw = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        if path.endswith('.ani'):
            for entry in parse(raw)['image_paths']:
                name = entry['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.stem.startswith(GROUP):
            with pack.open('rb') as stream:
                images.difference_update(e['path'].lower() for e in read_index(stream, pack.stat().st_size, key))
    sounds = animation_sound_tags(pvf, (p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith('.atk'))))
    sounds.update(('R_FG_SONIC_SPIKE', 'SCYTHE_MASTER',
                   'FG_DGUNHAWK_FIRST', 'FG_DGUNHAWK_SEC', 'FG_DGUNHAWK_THIRD'))
    return images, scripts, sounds


def prepare(client, output):
    """复用现有跨来源合包器，保留原始 IMG 正文和每个源包的独立散列证据。"""
    images, scripts, sounds = collect(output)
    if sha((ROOT / 'raw-exe/DNF.exe').read_bytes()) != '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a':
        raise ValueError('EXE version mismatch')
    collect_maps(client, output, images, scripts, refresh_manifest=True, package_name=GROUP+'_{sha256}', manifest_name=GROUP+'-resources.json')
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group=GROUP)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    root = ROOT / 'dnf-client'
    if parser.parse_args().build:
        prepare(load_sources()['client'], root)
    else:
        images, _, sounds = collect(root)
        print(sorted(images), sorted(sounds))
