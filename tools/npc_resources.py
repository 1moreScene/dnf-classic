"""只重封 Citris-60 已登记的场地 ANI、菜单头像及 NPC 声音。"""
import json
import re
from town_area_resources import Archive, ROOT, load_sources, parse, build, sha
from audio_resources import build as build_audio


def collect():
    """按登记表和实际脚本闭合依赖，金库、教程和召唤已有资源由原清单持有。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    archive = Archive.open(output / 'Script.pvf')
    scripts = {}
    images = set()
    sounds = {'ITEM_REPAIR'}

    def read(path):
        """记录读取过的来源脚本及其摘要。"""
        data = archive.read(path)
        scripts[path] = sha(data)
        return data

    for name in re.findall(rb'`([^`]+\.npc)`', read('npc/npc.lst'), re.I):
        path = 'npc/' + name.decode('ascii').lower()
        if path not in archive.by_path:
            continue
        npc = read(path)
        animation = re.search(rb'\[field animation\]\s*`([^`]+)`', npc)[1]
        ani = parse(read('npc/' + animation.decode('ascii').lower()))
        images.update('sprite/' + i['text'].lower() for i in ani['image_paths'] if i['text'])
        for face in re.findall(rb'\[popup face\]\s*`([^`]+)`', npc):
            images.add('sprite/' + face.decode('ascii').lower())
        for pair in re.findall(rb'\[popup wav\]\s*`([^`]*)`\s*`([^`]*)`', npc):
            sounds.update(v.decode('ascii') for v in pair if v)
    for manifest in ('storage-resources.json', 'item-summon-resources.json', 'ui-resources.json'):
        images.difference_update(json.loads((output / manifest).read_bytes())['image_candidates'])
    build(client, output, images, 'npc-resources.json', scripts, prefix='npc',
          string_tables=['itemshop.txt'])
    build(client, output, {'sprite/interface/skillshop.img'}, 'npc-skill-resources.json',
          {'skill/skilllist.lst':sha(archive.read('skill/skilllist.lst'))}, prefix='npc_skill')
    build(client, output, {'sprite/interface/cashshop/newcashshop.img'},
          'cash-shop-resources.json', [], prefix='cash_shop')
    build(client, output, {'sprite/interface/itemtoolwindow.img'}, 'upgrade-resources.json',
          {path:sha(archive.read(path)) for path in ['etc/upgrade.etc','etc/amplifyupgrade.etc','etc/amplifyitem.etc']},
          prefix='upgrade')
    build(client, output, {'sprite/interface/vendingmachine.img','sprite/interface/npc_favor_gauge.img'},
          'npc-service-resources.json',
          {path:sha(archive.read(path)) for path in ['etc/vendingmachine.lst','etc/pcroom.vm','npc/common.dat']},
          prefix='npc_service')
    build_audio(client, output, False,
                breakables={'EQUIP_STRENGTHEN','EQUIP_STRENGTHEN2','EQUIP_STRENGTHEN2_FIN',
                            'STRENGTHEN_FAIL','STRENGTHEN_ZERO','STRENGTHEN_SUCCESS'},
                breakable_group='upgrade')
    build(client, output, {'sprite/interface/mailwindow2.img', 'sprite/interface/newwindowui/mailwindow.img'}, 'mail-resources.json',
          {path:sha(archive.read(path)) for path in ['npc/npc.lst','etc/gmlist.etc']}, prefix='mail', refresh_manifest=True)
    build_audio(client, output, False, breakables=sounds, breakable_group='npc')


if __name__ == '__main__':
    collect()
