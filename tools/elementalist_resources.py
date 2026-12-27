"""从 Citris-60 追踪元素师施法、被动对象与派生附层，使用现有公共资源优先。"""
import json
from audio_resources import build as build_audio
from character_resources import build
from noirpera_apc_audit import Archive, ROOT, collect_apcs, registry
from noirpera_apc_resources import mounted_images
from version_manifest import load_sources
import elementalist_awakening_resources as awakening
import elementalist_dark_resources as dark
import elementalist_storm_resources as storm


def collect(pvf):
    """4DFB40 原四组充能层、已有杰克降临与烈焰冲击对象和三个派生入口。"""
    objects = registry(pvf, 'passiveobject')
    roots = [dict(file=objects[i]) for i in (23013, 23023)]
    roots.append(dict(file='character/mage/particle/halloweenbuster.ptl'))
    roots.extend(dict(file=f'character/mage/effect/animation/{phase}{group}{layer}.ani')
                 for phase in ('magiconcharge', 'magicfullcharge')
                 for group in range(4) for layer in (1, 2))
    tags = [dict(tag=t) for t in ('R_WZ_SHOOTING_STAR_READY', 'R_WZ_SHOOTING_STAR',
                                  'WZ_FLAMES', 'ENERGY_CHARGE', 'ENERGY_CHARGE_END')]
    for module in (dark, storm, awakening):
        files, audio = module.declarations(pvf)
        roots.extend(files)
        tags.extend(audio)
    return collect_apcs(pvf, {}, roots, tags)


def main():
    """按原目录选择 IMG 并重打包，音效组从同版本音频索引获取。"""
    root = ROOT / 'dnf-client'
    client = load_sources()['client']
    report = collect(Archive.open(root / 'Script.pvf'))
    images = (set(report['images']) | awakening.EXTRA_IMAGES) - mounted_images(root, 'elementalist')
    tags = set(report['sound_tags'])
    for path in root.glob('*-audio.json'):
        if path.name != 'elementalist-audio.json':
            tags.difference_update(json.loads(path.read_bytes()).get('tags', {}))
    print('images', sorted(images), 'audio', sorted(tags), 'missing', report['missing'],
          'rejected', report['rejected_animations'], flush=True)
    if report['missing'] or report['rejected_animations']:
        raise ValueError('元素师技能资源链有缺项')
    build(client, root, images, 'elementalist-resources.json', report['scripts'],
          'elementalist', refresh_manifest=True)
    build_audio(client, root, False, refresh_manifest=True, content_addressed=True,
                breakables=tags, breakable_group='elementalist')


if __name__ == '__main__':
    main()
