"""只补入诺伊佩拉 APC 声明链与已接入技能实际需要的原版 IMG、声音。"""
import json

from audio_resources import build as build_audio
from dungeon_resources import collect_maps
from noirpera_apc_audit import Archive, ROOT, collect
from verify_client_resources import DUNGEON_IMAGES, DUNGEON_IMAGE_SUPPLEMENTS
from version_manifest import load_sources


def mounted_images(root, exclude='dungeon-noirpera-apc'):
    """仅扣除正式房间、角色和装备懒加载清单，不把磁盘上未挂载的同名条目当成资源。"""
    names = set(DUNGEON_IMAGES) - {exclude}
    names.update(('character', 'appearance', 'initial-skill', 'throw', 'common-skill',
                  'character-dialog', 'character-effects', 'equipment-effect', 'equipment-warning',
                  'equipment-attack', 'equipment-buff', 'equipment-object', 'character-action',
                  'passive-special'))
    images = set()
    for name in sorted(names):
        path = root / (name + '-resources.json')
        # 首次打包时其他副本的增量清单可能尚未生成，已生成的清单仍参与去重。
        if name in DUNGEON_IMAGE_SUPPLEMENTS and not path.exists():
            continue
        document = json.loads(path.read_bytes())
        for package in document.get('packages', []):
            images.update(row if isinstance(row, str) else row['path'] for row in package['entries'])
    for name in ('avatar-equipment-runtime', 'equipment-runtime'):
        document = json.loads((root / (name + '.json')).read_text())
        images.update(name for package in document['packages'] for name in package['entries'])
    return images


def main():
    """所有源正文只读，新增包使用摘要命名；原档缺项保留在调查记录，不造替代素材。"""
    root = ROOT / 'dnf-client'
    source = load_sources()['client']
    report = collect(Archive.open(root / 'Script.pvf'))
    images = set(report['images']) - mounted_images(root)
    collect_maps(source, root, images, report['scripts'], group='noirpera-apc',
                 refresh_manifest=True, package_name='dungeon_noirpera_apc_{sha256}')
    build_audio(source, root, False, refresh_manifest=True, content_addressed=True,
                breakables=set(report['sound_tags']) | {'MACH_SWING', 'MACH_HIT', 'R_GN_WINDMILL', 'R_FG_TOPSPIN', 'WINDMILL_SWING'},
                breakable_group='noirpera-apc')
    print(json.dumps(dict(images=len(images), sound_roots=len(report['sound_tags'])), ensure_ascii=False))


if __name__ == '__main__':
    main()
