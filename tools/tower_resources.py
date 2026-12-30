"""只从 Citris-60 的界面包闭合两塔排行榜与翻牌图片。"""
from character_resources import ROOT, build
from version_manifest import load_sources


def collect():
    """ACAD87、ACCD57 同一套排行和翻牌资源，沿用项目的原条目校验与打包过程。"""
    images = {'sprite/interface/deathtower_rank.img', 'sprite/interface/deathtower_reward.img'}
    build(load_sources()['client'], ROOT / 'dnf-client', images, 'dungeon-tower.json', prefix='dungeon_tower')


if __name__ == '__main__':
    collect()
