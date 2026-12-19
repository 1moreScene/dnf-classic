"""按 CNRDBaseInterface 和各窗口的加载路径选取 Citris-60 的 IMG。"""
from character_resources import build, load_sources, ROOT
from reference_pvf import Archive
from ui_resources import sha

IMAGES = {'sprite/interface/' + name + '.img' for name in (
    'globalnavigation/myinfomenu', 'globalnavigation/communitymenu',
    'globalnavigation/contentsmenu', 'globalnavigation/servicemenu',
    'auctionwindow', 'quest/questguide', 'community_comrade', 'newwindowui/favornpcface',
    'minimap_minimap_town', 'pvp/pvp_channel_window')}
SCRIPTS = ('quest/epicquest.lst', 'ui/rapidparty/rapidparty2nd.ui', 'etc/tutorialbook.etc',
           'ui/expertjob/new2enchanttoolforself.ui',
           'region/minimap/arad.mm', 'region/minimap/heaven.mm', 'region/minimap/warfare.mm')


def prepare():
    """复用系统菜单和通用 UI 已挂载的资源，脚本仍从原始 PVF 读取。"""
    root = ROOT / 'dnf-client'
    pvf = Archive.open(root / 'Script.pvf')
    scripts = [dict(path=path, bytes=len(body), sha256=sha(body))
               for path in SCRIPTS for body in [pvf.read(path)]]
    build(load_sources()['client'], root, IMAGES, 'navigation-resources.json',
          scripts, prefix='navigation', refresh_manifest=True, string_tables=['epicquest.txt'])
    effects = ('character/common/animation/minimap_effect_dodge.ani',
               'character/common/animation/minimap_quest_effect.ani',
               'npc/animation/minimap_effect_normal.ani', 'npc/animation/minimap_effect_dodge.ani')
    build(load_sources()['client'], root, {'sprite/interface/minimap_minimap_npc_icon.img'},
          'town-map-resources.json', [dict(path=path, bytes=len(body), sha256=sha(body))
                                      for path in effects for body in [pvf.read(path)]],
          prefix='town_map', refresh_manifest=True)


if __name__ == '__main__':
    prepare()
