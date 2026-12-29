"""读取男女共用的 RandomShoot 原声明，只重包 70ECD2 与 71D107 所用的缺失条目。"""
import argparse
from pathlib import Path
from character_resources import ROOT, build, filename_key, read_index, sha
from common_skill_resources import Archive, animation_sound_tags, character_paths, parse
from audio_resources import build as audio, hit_wav_tags


def collect(client, output):
    """从原客户端直接取 ANI、CHR、ATK、SKL，再逐字节检查项目归档。"""
    source = Archive.open(client / 'Script.pvf')
    pvf = Archive.open(output / 'Script.pvf')
    files = {'character/gunner/effect/animation/musketdust/musketdustsmall5.ani',
             'character/gunner/effect/animation/musketdust/musketdustlarge.ani'}
    for gender in ('', 'at'):
        chr_path = f'character/gunner/{gender}gunner.chr'
        files |= set(character_paths(source, chr_path, 'etc motion', [15]))
        files.add(f'skill/{gender}gunner/randomshoot.skl')
        files.add(f'character/gunner/effect/animation/bullet/{gender}randomshoot.ani')
        for ending in ('fire', 'body1', 'body2'):
            files.add(f'character/gunner/effect/animation/shooteffect/{gender}randomshoot{ending}.ani')
    files.update(character_paths(source, 'character/gunner/atgunner.chr', 'etc attack info', [9]))
    files.update(f'character/gunner/effect/animation/shooteffect/atrandomshootblade{i}.ani' for i in [1, 2])
    images, scripts = set(), []
    for path in sorted(files):
        raw = source.read(path)
        assert raw == pvf.read(path), path
        scripts.append(dict(path=path, sha256=sha(raw), size=len(raw)))
        if path.endswith('.ani'):
            for item in parse(raw)['image_paths']:
                name = item['text'].replace('\\', '/').lower()
                if name and '%' not in name:
                    images.add('sprite/' + name)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    for pack in (output / 'ImagePacks2').glob('*.npk'):
        if not pack.name.startswith('at_ranger_dance_'):
            with pack.open('rb') as stream:
                images.difference_update(e['path'].lower() for e in read_index(stream, pack.stat().st_size, key))
    sounds = animation_sound_tags(source, (p for p in files if p.endswith('.ani')))
    sounds.update(hit_wav_tags(source, (p for p in files if p.endswith('.atk'))))
    sounds.update('R_BOWGUN_GRAZE_LOOP R_GUN_GRAZE_LOOP R_FG_RANDOMSHOT GN_RANDOMSHOT R_GN_RANDOMSHOT_CHANGE R_QUICK_MOTION GC_012'.split())
    return images, scripts, sounds


def prepare(client, output):
    """调用本项目的 NPK 维护器，图形和声音独立登记，不扩充其他会话的包。"""
    if sha((ROOT / 'raw-exe/DNF.exe').read_bytes()) != '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a':
        raise ValueError('EXE version mismatch')
    images, scripts, sounds = collect(client, output)
    build(client, output, images, 'at_ranger_dance-resources.json', scripts, 'at_ranger_dance',
          refresh_manifest=True, extend_packages=True)
    audio(client, output, False, refresh_manifest=True, breakables=sounds, breakable_group='at_ranger_dance')
    print(len(scripts), '脚本', len(images), '新增图像', len(sounds), '声音标签')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', type=Path, default=Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60')
    parser.add_argument('--output', type=Path, default=ROOT / 'dnf-client')
    args = parser.parse_args()
    prepare(args.client, args.output)
