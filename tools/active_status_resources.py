"""从本机 Citris-60 按 EXE 使用的 ANI、PTL 和音频声明重打包。"""
import json
import posixpath
import re
import sys
from audio_resources import build as audio
from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources
sys.path.insert(0, str(ROOT/'tests'))
from reference_ani import parse
from reference_pvf import Archive

SOUNDS = """ITEM_BREAK CONDITION_LIGHT_ADD SIZZLE_HIT BLUNT_HIT CONDITION_SLOW FROZEN CONDITION_POSION CONDITION_CURSE CONDITION_BLIND
CONDTION_LIGHT CONDITION_STONE CONDITION_SLEEP CONDITION_BLOODING CONDITION_HASTE
CONDITION_BLESS CONDITION_CONFUSE CONDITION_REMOVE STONE_CUT FROZEN_DIE STONE_DIE
G_POISON_LOOP CONDITION_LIGTHNING_LOOP BLOOD_DROP_LOOP ZIEG_NOVA_READY_LOOP""".split()


def animation_collector(a, images, scripts):
    """共用 ANI 和 PTL 引用遍历，资源目录独立于战斗逻辑。"""
    def visit(path):
        """记录实际使用的资源正文指纹。"""
        path = posixpath.normpath(path).lower()
        if path in scripts:
            return
        raw = a.read(path)
        scripts[path] = sha(raw)
        if path.endswith('.ptl'):
            for item in re.findall(rb'`([^`]+\.ani)`', raw, re.I):
                visit(posixpath.join(posixpath.dirname(path),item.decode()))
        else:
            for item in parse(raw)['image_paths']:
                images.add('sprite/'+item['text'].replace('\\','/').lower())
    return visit


def dependencies(pvf):
    """按 PTL 相对目录闭合动画依赖，IMG 保留整份帧表与链接。"""
    a = Archive.open(pvf)
    scripts = {}
    # 保留本版原遮罩三帧用于 EXE 空帧复核。游戏中的视野渐变不再读取该 IMG。
    images = {'sprite/common/activestatus/blind1.img'}
    visit = animation_collector(a, images, scripts)
    for name in """slow freeze1 freeze2 freeze3 freezedie poisonfloor1 poisonfloor2
        stun1 stun2 blind1 blind2 lightning stonecurse sleep activestatus_burndamage_effect
        weaponbreaknormal weaponbreaklineardodge bleeding confuse confuseglow hold
        armorbreaknormal armorbreaklineardodge""".split():
        visit(f'common/activestatus/animation/{name}.ani')
    for name in 'freezeparticle poisonparticle curseparticle stonecursing stonecursedestroy badeffectparticle'.split():
        visit(f'common/activestatus/particle/{name}.ptl')
    for name in 'move_speed_up attack_speed_up_front attack_speed_up_back'.split():
        visit(f'common/commoneffect/animation/status_effect/{name}.ani')
    for name in 'pattack pmattack pdefense pmdefense'.split():
        visit(f'common/commoneffect/particle/status_effect/{name}.ptl')
    for name in ("lightningsub","commonmagicalnonedamage","commonabsolutefiredamage"):
        for path in (f"passiveobject/common/{name}.obj",f"passiveobject/common/attackinfo/{name}.atk"):
            scripts[path]=sha(a.read(path))
    return images, scripts


def build_appendage(client, dest, *, refresh_manifest=False):
    """5BF1E5 和 5E7850、5E9AF0 指定的 ANI、PTL 与音效，单独核对原包。"""
    archive = Archive.open(dest/'Script.pvf')
    path = 'common/commoneffect/animation/status_effect/mindcontrol.ani'
    raw = archive.read(path)
    images = {'sprite/' + item['text'].replace(chr(92), '/').lower() for item in parse(raw)['image_paths']}
    scripts = {path: sha(raw)}
    visit = animation_collector(archive, images, scripts)
    # 5E7850、5E9AF0。主附加和受体发射器由构造器装载，独立于怪物动作清单。
    visit('common/etc/animation/aura/iceauramaster.ani')
    for name in ('iceauraminionsnowflake', 'iceauraminionsteam'):
        visit(f'common/etc/particle/aura/{name}.ptl')
    # 5E9C17 主光环和 5E9CFB 受体预警各有独立的 PTL 和相对 ANI。
    visit('common/etc/particle/aura/curseaura.ptl')
    visit('monster/ghoul/particle/ghoulcurse.ptl')
    manifest = 'appendage-resources.json'
    for other in dest.glob('*resources.json'):
        if other.name != manifest:
            images.difference_update(json.loads(other.read_bytes()).get('image_candidates', {}))
    report = build(client, dest, images, manifest, scripts, prefix='appendage', refresh_manifest=refresh_manifest)
    audio(client, dest, False, appendage=['CHANGE_MIND', 'AURA_ICE_SET', 'AURA_ICE_DMG'], refresh_manifest=refresh_manifest)
    return report


def build_active_status(client, dest, *, refresh_manifest=False):
    """复用已交付 IMG 和音频，单独登记尚未交付的资源。"""
    images,scripts = dependencies(dest/'Script.pvf')
    for manifest in dest.glob('*resources.json'):
        if manifest.name != 'active-status-resources.json':
            images.difference_update(json.loads(manifest.read_bytes()).get('image_candidates',{}))
    report = build(client,dest,images,'active-status-resources.json',scripts,prefix='active_status',refresh_manifest=refresh_manifest)
    # A4BE91 与 A4C8A2 的本机 HUD 由独立包交付，保留原状态包和共享 IMG。
    archive = Archive.open(dest / 'Script.pvf')
    hud_images = {'sprite/interface/status_icon.img'}
    hud_scripts = {}
    for path in ('common/etc/animation/shake1.ani', 'common/etc/animation/shake2.ani'):
        raw = archive.read(path)
        hud_scripts[path] = sha(raw)
        for item in parse(raw)['image_paths']:
            hud_images.add('sprite/' + item['text'].replace('\\', '/').lower())
    for manifest in dest.glob('*resources.json'):
        if manifest.name != 'active-status-hud-resources.json':
            hud_images.difference_update(json.loads(manifest.read_bytes()).get('image_candidates', {}))
    hud = build(client, dest, hud_images, 'active-status-hud-resources.json', hud_scripts,
                prefix='active_status_hud', refresh_manifest=refresh_manifest)
    audio(client,dest,False,active_status=SOUNDS)
    appendage = build_appendage(client, dest, refresh_manifest=refresh_manifest)
    # 构建汇总包含状态、HUD 和附加对象，磁盘上仍分开挂载。
    summary = dict(report, packages=report['packages'] + hud['packages'] + appendage['packages'])
    return (summary, len(scripts) + len(hud_scripts) + len(appendage['scripts']),
            len(images) + len(hud_images) + len(appendage['image_candidates']))


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--appendage', action='store_true', help='只重建附加对象资源和音效')
    parser.add_argument('--refresh-manifests', action='store_true', help='更新派生清单')
    flags = parser.parse_args()
    client, root = load_sources()['client'], ROOT / 'dnf-client'
    if flags.appendage:
        report = build_appendage(client, root, refresh_manifest=flags.refresh_manifests)
        print(len(report['scripts']), [p['output'] for p in report['packages']])
    else:
        report, scripts, images = build_active_status(client, root, refresh_manifest=flags.refresh_manifests)
        print(scripts, images, [p['output'] for p in report['packages']])
