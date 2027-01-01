"""只重封 Citris-60 已登记的场地 ANI、菜单头像及 NPC 声音。"""
import json
import re
from town_area_resources import Archive, ROOT, load_sources, parse, build, sha
from audio_resources import build as build_audio
from cash_shop_language import produce as cash_language
from dungeon_resources import collect_maps


def cash_previews(client, output):
    """将商城礼包的原版附窗、STK 预览和 Citris 预览图合并重封，保留各条目的原包名。"""
    images = {f'sprite/interface/cashshop/{name}.img' for name in (
        'choosukavatar', '2008childrensdayeventavatar', '2008_choosuk_avatar',
        '2008_christmas_avatar', '2009_newyear_avatar', '2009_wedding_avatar',
        'citris_pkg_preview',
    )}
    collect_maps(client, output, images, [], package_name='cash_preview',
                 manifest_name='cash-shop-preview.json')


def cash_resources(client, output):
    """只重建商城界面、礼包预览、商品角标及本版中文词条，不改动其他场景清单。"""
    build(client, output, {'sprite/interface/cashshop/newcashshop.img'},
          'cash-shop-resources.json', [], prefix='cash_shop')
    build(client, output, {'sprite/interface/cashshop/cs_eventtag.img'},
          'cash-shop-tags.json', [], prefix='cash_tags')
    build(client, output, {'sprite/interface/digit/small_nonstroke.img'},
          'cash-shop-digit.json', [], prefix='cash_digit')
    build(client, output, {'sprite/interface/cashshop/cashshopimg.img'},
          'cash-shop-level.json', [], prefix='cash_level')
    cash_previews(client, output)
    cash_language(client, output)


def npc_overhead(client, output):
    """4A2657、4406E6 只取任务标识与教学箭头，选中指示沿用已挂载的 Popup。"""
    return build(client, output, {'sprite/common/etc/npcquest.img', 'sprite/interface/tutorial.img'},
                 'npc-overhead-resources.json', prefix='npc_overhead')


def collect():
    """按登记表和实际脚本闭合依赖，金库、教程和召唤已有资源由原清单持有。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    npc_overhead(client, output)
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
    cash_resources(client, output)
    build(client, output, {'sprite/interface/itemtoolwindow.img'}, 'upgrade-resources.json',
          {path:sha(archive.read(path)) for path in ['etc/upgrade.etc','etc/amplifyupgrade.etc','etc/amplifyitem.etc']},
          prefix='upgrade')
    build(client, output, {'sprite/interface/vendingmachine.img','sprite/interface/npc_favor_gauge.img'},
          'npc-service-resources.json',
          {path:sha(archive.read(path)) for path in ['etc/vendingmachine.lst','etc/pcroom.vm','npc/common.dat']},
          prefix='npc_service')
    build_audio(client, output, False,
                breakables={'DISSOLVE_WORK','DISSOLVE_ITEM',
                            'EQUIP_STRENGTHEN','EQUIP_STRENGTHEN2','EQUIP_STRENGTHEN2_FIN',
                            'STRENGTHEN_FAIL','STRENGTHEN_ZERO','STRENGTHEN_SUCCESS'},
                breakable_group='upgrade', refresh_manifest=True)
    build(client, output, {'sprite/interface/mailwindow2.img', 'sprite/interface/newwindowui/mailwindow.img'}, 'mail-resources.json',
          {path:sha(archive.read(path)) for path in ['npc/npc.lst','etc/gmlist.etc']}, prefix='mail', refresh_manifest=True)
    build_audio(client, output, False, breakables=sounds, breakable_group='npc')


if __name__ == '__main__':
    collect()
