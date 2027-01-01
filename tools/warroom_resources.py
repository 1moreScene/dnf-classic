"""按原版战场预载表和结算绘制器选择图集，交给公共 NPK 维护脚本打包。"""
from character_resources import ROOT, build, load_sources


def prepare(output=ROOT / 'dnf-client'):
    """440836、440866 预载战场和成绩图，A80D64、A80D77 读取排名与背景。"""
    images = {
        f'sprite/interface/battledungeon/battledungeon{suffix}.img'
        for suffix in ('', '_result', '_lankinglist', '_resultbg')
    }
    return build(load_sources()['client'], output, images,
                 'warroom-resources.json', prefix='warroom')


def prepare_talk(output=ROOT / 'dnf-client'):
    """只在战场内加载 warroombattletalk.tlk 的头像、底图、波次和消息。"""
    images = {'sprite/interface/battledungeon/battledungeon_battlestep.img'}
    return build(load_sources()['client'], output, images,
                 'warroom-talk-resources.json', prefix='warroom_talk')


if __name__ == '__main__':
    for report in (prepare(), prepare_talk()):
        for pack in report['packages']:
            print(pack['output'], len(pack['entries']), pack['sha256'])
