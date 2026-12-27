"""按 CNLotus 原版状态入口收集声音，复用已打包的共用章鱼挥击声。"""
from audio_resources import ROOT, build, load_sources


def prepare(check=False):
    """仅选择原 audio.xml 登记且 SoundPacks 可用的条目，缺失声音保留在清单。"""
    # 820750、81EA40、81F280、81FF65、820B30。TRAP_OCTOPUS_SWING 见 monster-hit-audio。
    tags = set(('LOTUS_READY_LOOP LOTUS_DMG LOTUS_LAUGH LOTUS_DIE LOTUS_BREAK '
                'LOTUS_TWIST LOTUS_READY LOTUS_ATK LOTUS_SWEEP LOTUS_SWEEP_LOOP '
                'TRAP_OCTOPUS_READY R_BELIEVER_ALERT').split())
    build(load_sources()['client'], ROOT / 'dnf-client', check, breakables=tags,
          breakable_group='spine-lotus', refresh_manifest=not check, content_addressed=True)


if __name__ == '__main__':
    prepare()
