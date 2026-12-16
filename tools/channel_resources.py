"""按 CNEntranceChannel::create 挂载缺少的频道 IMG，保留来源独立 PVF 原件。"""
from character_resources import build
from audio_resources import build as build_audio
from ui_resources import ROOT, sha, write_exact
from version_manifest import load_sources


def prepare():
    """ChannelBase 已由账号界面重包，不再复制第二份。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    raw = (client / 'ChannelScript.pvf').read_bytes()
    images = {'sprite/interface/newwindowui/' + name + '.img'
              for name in ('channelbackground', 'channelslot')}
    build(client, output, images, 'channel-resources.json',
          [dict(path='ChannelScript.pvf', bytes=len(raw), sha256=sha(raw))], prefix='channel')
    # Community 与 MainHUD 已在城镇和 HUD 包内。地下城标题使用独立的 Minimap 原图。
    build(client, output, {'sprite/interface/minimap.img'}, 'minimap-resources.json', prefix='minimap')
    write_exact(output / 'ChannelScript.pvf', raw)
    if not (output / 'audio-resources.json').is_file():
        build_audio(client, output, False)
    build_audio(client, output, False, channel=True)


if __name__ == '__main__':
    prepare()
