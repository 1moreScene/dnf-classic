"""按 4409A6、4409B6、A2B079 和 4498C0 重建镶嵌窗口、图标孔位与音效。"""
import argparse
from audio_resources import build as audio
from character_resources import build
from version_manifest import ROOT, load_sources


def main():
    """选择本地原包的三份 IMG 和镶嵌音效，复用频道的按钮音。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--refresh-manifests', action='store_true', help='只刷新派生清单，不覆盖不同的素材正文')
    args = parser.parse_args()
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    build(client, output, {'sprite/interface/avatar_inchant.img'},
          'emblem-window-resources.json', [], prefix='emblem_window')
    build(client, output, {'sprite/interface/avatar_iconslot.img'},
          'avatar-iconslot-resources.json', [], prefix='avatar_iconslot')
    # 484BEA 的满堆字体单独挂载，普通数量已在公共 UI 包的 SkillBuyWindow 中。
    build(client, output, {'sprite/interface/mininumberset.img'},
          'item-count-resources.json', [], prefix='item_count')
    audio(client, output, False, emblem='window', refresh_manifest=args.refresh_manifests)


if __name__ == '__main__':
    main()
