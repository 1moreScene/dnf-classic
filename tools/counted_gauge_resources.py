"""独立重包 4E38D4…4E3983 为职业共用 CustomUI 登记的六个图集。"""
from character_resources import ROOT, build, load_sources

IMAGES = {f'sprite/character/common/customui/{name}.img'
          for name in ('frame', 'gauge', 'redgauge', 'number_color', 'number_gray', 'icon')}
MANIFEST = 'counted-gauge-resources.json'


def prepare(client, output):
    """所有角色共享一份图包，不要求调用者先加载某一职业的技能资源。"""
    return build(client, output, IMAGES, MANIFEST, prefix='counted_gauge',
                 refresh_manifest=True, extend_packages=True)


if __name__ == '__main__':
    prepare(load_sources()['client'], ROOT / 'dnf-client')
