"""按 4DABF0 和真实 EQU、LAY、ANI 构建默认武器相对旧外观包的增量。"""
import re
import sys
from character_resources import ROOT, build, load_sources, sha

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_ani import parse


def build_defaults(client, output):
    """只补齐旧五个武器未覆盖的层和职业音效，保留真实装备仍使用的旧层。"""
    from audio_resources import build as audio
    archive = Archive.open(output / 'Script.pvf')
    scripts, images, sounds = {}, set(), set()

    def read(path):
        """核对全部素材引用的脚本原文摘要。"""
        path = path.lower().replace('\\', '/')
        data = archive.read(path)
        scripts[path] = dict(path=path, sha256=sha(data), bytes=len(data))
        return data

    paths = {int(i): 'equipment/' + path.lower() for i, path in
             re.findall(r'(\d+)\s+`([^`]+)`', read('equipment/equipment.lst').decode('utf-8-sig'))}
    for item, job in [(27900, 'swordman'), (31300, 'gunner'), (33300, 'mage')]:
        path = paths[item]
        equ = read(path).decode('cp949')
        variation = tuple(map(int, re.search(r'\[variation\]\s+(\d+)\s+(\d+)', equ).groups()))
        for folder, lay in re.findall(r'`(\w+)`\s+<include>\s+`([^`]+)`', equ):
            rest = re.search(rb'\[rest motion\]\s+`([^`]+)', read(lay))[1].decode()
            ani = read(path.rsplit('/', 1)[0] + '/' + rest.replace('%s', folder))
            for image in parse(ani)['image_paths']:
                images.add('sprite/' + (image['text'] % variation).lower())
        kind = int(re.search(r'\[sub type\]\s+(\d+)', equ)[1])
        if job == 'gunner':
            etc = read('etc/gunnerdefaultguninfo.etc')
            row = re.findall(rb'\[string\](.*?)\[/string\]', etc, re.S)[kind]
            tags = re.findall(rb'`([^`]+)`', row)[3:5]
        else:
            chr_data = read(f'character/{job}/{job}.chr')
            row = re.findall(rb'\[weapon wav\](.*?)\[/weapon wav\]', chr_data, re.S)[kind]
            tags = re.findall(rb'`([^`]+)`', row)
        sounds.update(tag.decode() for tag in tags)
    build(client, output, images, 'default-weapon-resources.json', list(scripts.values()),
          prefix='default_weapon', refresh_manifest=True)
    if not (output / 'audio-resources.json').is_file():
        audio(client, output, False)
    audio(client, output, False, default_weapon=sounds)


if __name__ == '__main__':
    build_defaults(load_sources()['client'], ROOT / 'dnf-client')
