"""从决斗场地图顺序和登记表收集实际引用的地图素材。"""
import json
import re
from dungeon_resources import collect_maps, dependencies, load_sources, ROOT
from reference_pvf import Archive
from town_area_resources import map_sounds


def prepare():
    """随机项不指向 MAP，已有常驻包内的图片沿用原挂载。"""
    root = ROOT / 'dnf-client'
    pvf = root / 'Script.pvf'
    archive = Archive.open(pvf)
    order = archive.read('etc/pvpmapbasicdata.etc').split(b'[/pvp map order]')[0]
    maps = list(map(int, re.findall(rb'\d+', order)))
    images, scripts, sounds = dependencies(pvf, catalog=dict(maps=maps[1:], gates=[]))
    for group in ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui',
                  'dungeon', 'dungeon-maps'):
        images.difference_update(json.loads((root / (group + '-resources.json')).read_bytes())['image_candidates'])
    if images:
        collect_maps(load_sources()['client'], root, images, scripts, group='pvp')
    from character_resources import build
    ui = {'sprite/interface/' + name + '.img' for name in
          ('pvp/newpvproomlist', 'pvp/pvproominfowindow', 'pvp_result', 'pvp', 'pvp/pvproomlist')}
    build(load_sources()['client'], root, ui, 'pvp-ui-resources.json', prefix='pvp_ui')
    # A9A089、A9A09F 练习房只读取这两份图集，保留来源包原索引顺序。
    build(load_sources()['client'], root, {
        'sprite/interface/pvp/newpvp_practice.img', 'sprite/interface/pvp/pvp_practice_apc.img',
    }, 'pvp-practice-resources.json', prefix='pvp_practice')
    # A4C94E、A4BE0D 及 A47843…A478C0。增量包与原房间素材独立维护。
    build(load_sources()['client'], root, {
        'sprite/common/etc/pvpstartcount.img', 'sprite/interface/pvp_deathmatch.img',
        'sprite/interface/countdown.img',
    }, 'pvp-match-resources.json', prefix='pvp_match')
    prepare_bars(load_sources()['client'], root)
    prepare_room(load_sources()['client'], root, archive, sounds)
    prepare_balance(load_sources()['client'], root)
    # MAP 之外的子对象由 610710 和各自的生成器选择。
    from breakable_resources import collect
    collect(arena=True)
    print(len(images), maps)


def prepare_bars(client, root):
    """A52F39、A53215 和 A53400 读取预载 2E，单独收集战斗血条使用的原图。"""
    from character_resources import build
    build(client, root, {'sprite/interface/pvp_ongamenet.img'},
          'pvp-bar-resources.json', prefix='pvp_bar')


def prepare_balance(client, root):
    """4ECA91、4ECB6A 的 ANI、PTL 引用和两次 4498C0，保留已有比赛资源包。"""
    from character_resources import build
    from audio_resources import build as audio
    build(client, root, {'sprite/interface/pvp_normalizeeffect.img',
                         'sprite/interface/levelnormalizeparticle.img'},
          'pvp-normalize-resources.json', prefix='pvp_normalize')
    audio(client, root, False, breakable_group='pvp-normalize',
          breakables={'LEVELING_OFF', 'LEVELING_FLASH'})


def prepare_room(client, root, archive, battlefield_sounds):
    """按 A2ED4B 和待机、对战地图的 sound 段补齐公共控件和场景音频。"""
    from character_resources import build
    from audio_resources import build as audio
    build(client, root, {'sprite/interface/inputroompassword/inputroompassword.img'},
          'pvp-room-resources.json', prefix='pvp_room')
    sounds = battlefield_sounds | map_sounds(archive.read('map/hendonmyre/hendon_pub_pvp.map'))
    for manifest in ('dungeon-audio.json','dungeon-maps-audio.json'):
        sounds.difference_update(json.loads((root/manifest).read_bytes())['tags'])
    result = audio(client, root, False, breakable_group='pvp', refresh_manifest=True,
                   breakables=sounds | {'HK1_COUNT_3','HK1_COUNT_2','HK1_COUNT_1','HK1_FIGHT','POP_UP'})
    if missing := sounds.difference(result['tags']):
        raise ValueError(f'missing PVP scene audio: {sorted(missing)}')


if __name__ == '__main__':
    prepare()
