"""从城镇金库 NPC 和窗口构造引用重打包本地资源。"""
from town_area_resources import Archive, ROOT, load_sources, parse
from character_resources import build
from audio_resources import build as build_audio
import re


def collect():
    """从实际场景动画取图集，按需处理两个窗口图集。"""
    output = ROOT / 'dnf-client'
    archive = Archive.open(output / 'Script.pvf')
    images = {'sprite/interface/newwindowui/storagewindow.img',
              'sprite/interface/newwindowui/storagewindowtitle.img'}
    npc = archive.read('npc/storage.npc')
    assert b'[item storage]' in npc
    for path in re.findall(rb'`([^`]+\.ani)`', npc, re.I):
        animation = parse(archive.read('npc/' + path.decode('ascii')))
        images.update('sprite/' + p['text'].lower() for p in animation['image_paths'] if p['text'])
    build_audio(load_sources()['client'], output, False,
                breakables={'SAFE_OPEN', 'SAFE_CLOSE', 'SAFE_DIA_OPEN', 'SAFE_DIA_CLOSE'},
                breakable_group='storage')
    build(load_sources()['client'], output, images, 'storage-resources.json', prefix='storage')


if __name__ == '__main__':
    collect()
