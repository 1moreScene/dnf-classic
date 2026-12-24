"""复用公共 NPK 维护器，只重封诺伊佩拉闭包中现有清单尚未提供的原图与声音。"""
import json

from audio_resources import build as build_audio
from dungeon_resources import collect_maps
from noirpera_audit import collect, Archive, ROOT
from npk_img_probe import filename_key, read_index
from verify_client_resources import DUNGEON_IMAGES
from version_manifest import load_sources


def main():
    """原包索引区分未打包与源档不存在；任何新的原档缺项都要求先复核。"""
    root = ROOT / 'dnf-client'
    client = load_sources()['client']
    report = collect(Archive.open(root / 'Script.pvf'))
    manifests = (set(DUNGEON_IMAGES) | {'dungeon-entry', 'dungeon-devices', 'dungeon-mechanism',
                                      'dungeon-monster-sources', 'dungeon-starfish'}) - {'dungeon-event'}
    mounted = {row['path'] for n in manifests for pack in
               json.loads((root / f'{n}-resources.json').read_text())['packages'] for row in pack['entries']}
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    original = set()
    for path in sorted((client / 'ImagePacks2').iterdir()):
        if path.is_file() and path.suffix.lower() == '.npk':
            with path.open('rb') as stream:
                original.update(row['path'].lower() for row in read_index(stream, path.stat().st_size, key))
    required = set(report['images']) - mounted
    absent = required - original
    if absent != {'sprite/monster/cosmofiend/v'}:
        raise ValueError(f'原图缺项发生变化，须复核：{sorted(absent)}')
    collect_maps(client, root, required - absent, report['scripts'], group='event',
                 refresh_manifest=True, package_name='dungeon_event_{sha256}',
                 non_img_references=absent)
    build_audio(client, root, False, refresh_manifest=True,
                breakables=set(report['sound_tags']), breakable_group='noirpera')
    build_audio(client, root, False, refresh_manifest=True, content_addressed=True,
                breakables=set(report['native_sound_tags']) - set(report['sound_tags']),
                breakable_group='noirpera-native')


if __name__ == '__main__':
    main()
