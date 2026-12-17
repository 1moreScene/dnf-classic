"""从普通装备的称号动画、武器音效引用建立原客户端资源增量。"""
import posixpath
import re
from equipment_effect_resources import Archive, ROOT, build, load_sources, parse, registry, sha
from equipment_fields_evidence import fields, SLOTS
from audio_resources import build as audio_build
from npk_img_probe import filename_key, read_index


def weapon_sounds(pvf):
    """按职业表收集每种武器可用的声音，空槽仍由运行时按原位置处理。"""
    sounds = set()
    for row in registry(pvf, 'character/character.lst'):
        for block in re.findall(rb'\[weapon wav\](.*?)\[/weapon wav\]', pvf.read(row['path']), re.S):
            sounds.update(re.findall(rb'`([^`]*)`', block))
    # GunInfo 的前三项为 PTL，随后是普通射击、末击和命中声音。
    for block in re.findall(rb'\[string\](.*?)\[/string\]', pvf.read('etc/gunnerdefaultguninfo.etc'), re.S):
        sounds.update(re.findall(rb'`([^`]*)`', block)[3:6])
    return {name.decode('ascii') for name in sounds if name}


def run():
    """按装备所在目录读取 ANI，声音节点和随机分支交给公共音频打包器。"""
    client = load_sources()['client']
    dest = ROOT / 'dnf-client'
    pvf = Archive.open(dest / 'Script.pvf')
    images, scripts, sounds = set(), {}, weapon_sounds(pvf)
    for row in registry(pvf, 'equipment/equipment.lst'):
        data = pvf.read(row['path'])
        if not any(tag in data.lower() for tag in (b'[custom animation]', b'[custom wav]')):
            continue
        tree = fields(data)
        if next(v[0] for k, v, _ in tree if k == '[equipment type]') not in SLOTS:
            continue
        for key, values, _ in tree:
            if key == '[custom wav]':
                sounds.update(filter(bool, values))
            if key != '[custom animation]':
                continue
            for name in filter(bool, values):
                path = posixpath.normpath(posixpath.join(posixpath.dirname(row['path']), name.replace(chr(92), '/'))).lower()
                if path in scripts:
                    continue
                ani = pvf.read(path)
                scripts[path] = sha(ani)
                if ani[2:4] == bytes(2):
                    print('ANI 声明的图像数为零', path)
                    continue
                for image in parse(ani)['image_paths']:
                    if image['text']:
                        images.add('sprite/' + image['text'].replace(chr(92), '/').lower())
    audio_build(client, dest, False, equipment_weapon=sounds, refresh_manifest=True)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    missing = images.copy()
    for pack in (client / 'ImagePacks2').glob('*.npk'):
        with pack.open('rb') as source:
            missing.difference_update(e['path'].lower() for e in read_index(source, pack.stat().st_size, key))
    print('原包没有对应图像', sorted(missing))
    images.difference_update(missing)
    build(client, dest, images, 'equipment-title-resources.json', scripts, prefix='equipment_title')


if __name__ == '__main__':
    run()
