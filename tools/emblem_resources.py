"""按 4409A6、A2B079 和 4498C0 的调用点重建镶嵌窗口所需的图像与音效。"""
from audio_resources import build as audio
from character_resources import build
from version_manifest import ROOT, load_sources


def main():
    """只选择本地原包中的两份 IMG 和两项声音，已有文件须逐字节一致。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    build(client, output, {'sprite/interface/avatar_inchant.img'},
          'emblem-window-resources.json', [], prefix='emblem_window')
    # 484BEA 的满堆字体单独挂载，普通数量已在公共 UI 包的 SkillBuyWindow 中。
    build(client, output, {'sprite/interface/mininumberset.img'},
          'item-count-resources.json', [], prefix='item_count')
    audio(client, output, False, emblem='window')


if __name__ == '__main__':
    main()
