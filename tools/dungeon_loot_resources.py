"""核对地面物品、分配窗口、拾取和掷骰所用的 Citris-60 资源。"""
from audio_resources import build as build_audio
from character_resources import build
from town_area_resources import Archive, ROOT, load_sources, parse


def collect():
    """从同版 PTL、ANI 和 EQU 图像声明选择 IMG，按原始音频标识解析声音。"""
    output = ROOT / 'dnf-client'
    client = load_sources()['client']
    archive = Archive.open(output / 'Script.pvf')
    images = {'sprite/item/field_creature.img'}
    for prefix, names in [('common/commoneffect', ['fielditemparticle1', 'fielditemparticle2']),
                          ('common/etc', ['dice', 'diceglow'])]:
        for name in names:
            data = archive.read(f'{prefix}/animation/{name}.ani')
            images.update('sprite/' + i['text'].lower() for i in parse(data)['image_paths'] if i['text'])
    print(sorted(images))
    build(client, output, images, 'dungeon-loot.json', prefix='dungeon_loot')
    build(client, output, {'sprite/common/etc/moneyup.img'}, 'loot-feedback.json', prefix='loot_feedback')
    build_audio(client, output, False, breakables={'GOLD_DROP1', 'GOLD_DROP2'}, breakable_group='gold-drop')
    build_audio(client, output, False, breakables={'GET_ITEM'}, breakable_group='loot-feedback')
    build_audio(client, output, False, breakables={'ITEM_DROP', 'DICE_ROLL', 'DICE_GET', 'DICE_OUT'},
                breakable_group='dungeon-loot')


if __name__ == '__main__':
    collect()
