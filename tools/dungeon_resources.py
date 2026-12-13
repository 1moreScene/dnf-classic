"""从 Citris-60 收集洛兰入口 MAP、TIL、OBJ、PTL、场景动画及声音。"""
import argparse
import json

from audio_resources import build as audio
from character_resources import build
from town_area_resources import dependencies
from ui_resources import ROOT
from version_manifest import load_sources


def main():
    """以 dungeon.lst 的洛兰编号为起点，复用城镇素材维护和音效依赖解析。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--refresh-manifests', action='store_true', help='仅刷新派生清单，不覆盖不同的素材正文')
    refresh = parser.parse_args().refresh_manifests
    client = load_sources()['client']
    root = ROOT / 'dnf-client'
    images, scripts, sounds = dependencies(root / 'Script.pvf', dungeon=1)
    for group in ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui'):
        images.difference_update(json.loads((root / (group + '-resources.json')).read_text('utf8')).get('image_candidates', {}))
    report = build(client, root, images, 'dungeon-resources.json', scripts, prefix='dungeon', refresh_manifest=refresh)
    sound = audio(client, root, False, sounds, refresh_manifest=refresh)
    print(dict(packages=len(report['packages']), images=len(images), scripts=len(scripts), tags=sound['tags']))


if __name__ == '__main__':
    main()
