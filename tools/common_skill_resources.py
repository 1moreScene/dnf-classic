"""从六职业共用的附加对象动画闭合原图，使用原音频表登记的声音。"""
import sys
import re
import posixpath
from item_script_research import registry
from character_resources import ROOT, build, load_sources, sha
from audio_resources import build as audio
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_ani import parse


def disjoint_shop(client, output, pvf):
    """49E304 的店铺实例持有动画，单独生成摊位所需的原始图包。"""
    path = 'character/expertjob/disjointshop.ani'
    body = pvf.read(path)
    images = {'sprite/' + image['text'].lower().replace(chr(92), '/')
              for image in parse(body)['image_paths']}
    images.add('sprite/character/common/privatestore/donkey/store.img')
    scripts = [dict(path=path, sha256=sha(body), bytes=len(body))]
    build(client, output, images, 'disjoint-shop-resources.json', scripts, 'disjoint_shop', refresh_manifest=True)


def quest_selection_resources(client, output):
    """98690C 的可选奖励指示仅使用原版 ItemSelect 图集。"""
    build(client, output, {'sprite/interface/itemselect.img'},
          'quest-selection-resources.json', [], 'quest_selection', refresh_manifest=True)


def quest_resources(client, output):
    """440646 的转职奖励及 A13F09 的两类非 NPC 头像，仅重包索引实际使用的图集。"""
    build(client, output, {'sprite/interface/' + name + '.img' for name in (
        'questreward', 'apcdialogface', 'monsterdialogface')},
        'quest-dialog-resources.json', [], 'quest_dialog', refresh_manifest=True)
    build(client, output, {'sprite/interface/questwindow.img'},
          'quest-slot-resources.json', [], 'quest_slot', refresh_manifest=True)
    quest_selection_resources(client, output)


def window_resources(client, output):
    """只封装制作、任务、分解与公会窗口实际使用的图集。"""
    quest_resources(client, output)
    images = {'sprite/interface/' + name + '.img' for name in (
        'expertjob/expertproducewindow', 'expertjob/privatedisjointshop',
        'quest/reformquestwindow', 'quest/quest_tag', 'guildwindow_addition')}
    build(client, output, {'sprite/interface/compound.img'}, 'compound-resources.json', [], 'compound', refresh_manifest=True)
    images.add('sprite/common/etc/getgold.img')
    build(client, output, images, 'common-window-resources.json', [], 'common_window', refresh_manifest=True)


def prepare(client, output):
    """只重包公共附加动画，角色的 buff motion 复用已有的装备整图。"""
    quest = (client / 'Strings' / 'quest.txt').read_bytes()
    target = output / 'Strings' / 'quest.txt'
    if not target.exists():
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(quest)
    elif target.read_bytes() != quest:
        raise ValueError('本地任务词条与指定客户端不同')
    pvf = Archive.open(output / 'Script.pvf')
    disjoint_shop(client, output, pvf)
    window_resources(client, output)
    images, scripts = set(), []
    for name in ('selfbuff_start', 'selfbuff_loop', 'selfbuff_end', 'buffstarticon',
                 'buffstarticonglow', 'buffendicon', 'buffendiconglow', 'quickstandingeffect',
                 'superarmoreffect'):
        path = f'common/commoneffect/animation/{name}.ani'
        body = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        for image in parse(body)['image_paths']:
            images.add('sprite/' + image['text'].lower().replace(chr(92), '/'))
    objects = {row['id']: row['path'] for row in registry(pvf, 'passiveobject/passiveobject.lst')}
    seen = set()

    def visit(path):
        """递归解析投掷物引用的动作、运动和动画，原包缺失的引用不增加替代图片。"""
        path = posixpath.normpath(path.lower().replace(chr(92), '/'))
        if path in seen or path not in pvf.by_path:
            return
        seen.add(path)
        body = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        if path.endswith('.ani'):
            for image in parse(body)['image_paths']:
                if image['text']:
                    images.add('sprite/' + image['text'].lower().replace(chr(92), '/'))
            return
        for name in re.findall(r'`([^`]*)`', body.decode('cp949', 'replace')):
            if name.lower().endswith(('.ani', '.ptl', '.act')):
                visit(posixpath.join(posixpath.dirname(path), name))
            elif name.lower().endswith('.img'):
                images.add('sprite/' + name.lower().replace(chr(92), '/'))

    for row in registry(pvf, 'stackable/stackable.lst'):
        if row['path'] not in pvf.by_path:
            continue
        body = pvf.read(row['path']).decode('cp949', 'replace')
        if re.search(r'\[stackable type\]\s+`\[(throw|set)\]', body):
            if index := int(body.split('[int data]')[1].split()[0]):
                visit(objects[index])
            for path in re.findall(r'`([^`]*\.ptl)`', body, re.I):
                visit(path)
    build(client, output, images, 'common-skill-resources.json', scripts, 'common_skill', refresh_manifest=True)
    audio(client, output, False, breakables={'MOON_CURTAIN_LIGHT', 'BUFF_ICON_SET',
          'BUFF_LEAP', 'BUFF_INTUP'}, breakable_group='common-skill')
    # A18353、A1837A 首次创建与复用另一对白窗的不同翻页声音。
    audio(client, output, False, breakables={'OTHER_PAGE', 'NEXT_PAGE_BUTTON'}, breakable_group='npc-dialog')
    audio(client, output, False, breakables={'POTION_PRODUCTION','DOLL_PRODUCTION'}, breakable_group='expert-production')


if __name__ == '__main__':
    prepare(load_sources()['client'], ROOT / 'dnf-client')
