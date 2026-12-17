"""仅处理普通装备已注册对象、ACT 子对象、怪物待机与召唤阵引用的本地 IMG。"""
import argparse
import json
import posixpath
import re
import sys
from character_resources import build
from item_script_research import registry
from ui_resources import ROOT, sha
from version_manifest import load_sources
sys.path.insert(0,str(ROOT/'tests'))
from reference_ani import parse
from reference_pvf import Archive
from test_pvf import decode


def dependencies(dest,warning=False,buff=False,object_ids=(),special=False,apc=False,summon_actions=False):
    """逐条解析 PVF 的相对引用，记录原档缺失项，不按文件名搜索替代资源。"""
    pvf=Archive.open(dest/'Script.pvf')
    objects={r['id']:r['path'] for r in registry(pvf,'passiveobject/passiveobject.lst')}
    refs=json.loads((ROOT/'docs/pvf-script/evidence/equipment-effects-exe.json').read_bytes())['references']
    scripts,images,missing={},set(),set()

    def visit(path):
        """ACT 的独立末动作、子物件和 PTL 同样使用声明文件的目录。"""
        path=posixpath.normpath(path.replace(chr(92),'/')).lower()
        if path in scripts:
            return
        if path not in pvf.by_path:
            missing.add(path)
            return
        data=pvf.read(path)
        scripts[path]=sha(data)
        if path.endswith('.ani'):
            for image in parse(data)['image_paths']:
                if image['text']:
                    images.add('sprite/'+image['text'].replace(chr(92),'/').lower())
            return
        text=decode(data)[1]
        if path.endswith('.mob'):
            names=re.findall(r'\[waiting (?:motion|action)\]\s*`([^`]+)`',text,re.I)
            if summon_actions:
                names = [name for body in re.findall(r'\[attack action\](.*?)\[/attack action\]', text, re.I | re.S)
                         for name in re.findall(r'`([^`]+\.act)`', body, re.I)]
        else:
            names=re.findall(r'`([^`]+\.(?:ani|act|ptl))`',text,re.I)
            for index in re.findall(r'\[CREATE PASSIVEOBJECT\]\s*\[INDEX\]\s*(\d+)',text,re.I):
                if int(index) in objects:
                    visit(objects[int(index)])
        for name in names:
            relative=posixpath.join(posixpath.dirname(path),name)
            # 6BA612 取 OBJ 字符串表的绝对路径，基本动作与额外动作仍相对 OBJ。
            if special and path==objects[30093].lower() and name.lower().endswith('.ptl'):
                relative=name
            visit(relative)
        if special and path.endswith('.ptl'):
            for image in re.findall(r'`([^`]+\.img)`',text,re.I):
                images.add('sprite/'+image.replace(chr(92),'/').lower())
    if apc:
        visit('monster/common/animation/unsummon.ani')
        visit(objects[24002])
        # CHR 主体 IMG 路径包含换装占位符，由角色外观包提供，另记动作脚本指纹。
        for motion in ('willdriver', 'willdriversecond'):
            path='character/priest/animation/'+motion+'.ani'
            scripts[path]=sha(pvf.read(path))
        return images, scripts, missing
    if special:
        visit('character/fighter/effect/animation/crazymountdown.ani')
        for index in (21024,21025,21026,21027,24012,24013,30066,30067,30092,30093,30362,30363,40004,40005,
                      48003,48019,48020,48021,48022,48023,48025,48030,48031,48057,48058):
            visit(objects[index])
        # 6BBE0F、6BC18C/1C4/1F9、6BF4E4 的构造参数在 EXE 中，未列在 OBJ 内。
        for name in ('shootingstarfire','shootingstarexpsmoke','shootingstarexp','shootingstarexpetc'):
            visit('passiveobject/common/particle/'+name+'.ptl')
        for name in ('earthquake','earthquakering','iceniddleglow'):
            visit('passiveobject/common/animation/'+name+'.ani')
        return images,scripts,missing
    if object_ids:
        for index in object_ids:
            visit(objects[index])
        if summon_actions:
            for row in refs:
                if row['tag'] == '[summon monster]' and '[ai pattern]' in decode(pvf.read(row['path']))[1].lower():
                    visit(row['path'])
        return images,scripts,missing
    if buff:
        for name in ('camouflage','decamouflage'):
            visit('common/commoneffect/animation/'+name+'.ani')
        return images,scripts,missing
    if warning:
        for index in (48012,48031,48058):
            visit(objects[index])
        visit('passiveobject/common/particle/shootingstarpath.ptl')
        return images,scripts,missing
    for row in refs:
        if row['tag'] in ('[passive object]','[summon monster]'):
            visit(row['path'])
    for suffix in ('','Back','Front'):
        visit('common/commoneffect/animation/summoncircle'+suffix+'.ani')
    return images,scripts,missing


def incremental(dest, group, prefix, dependencies_of_group, shared, refresh_manifest):
    """仅复用地下城实际挂载的前置清单，避免旧清单或生成顺序改变 IMG 的归属。"""
    images, scripts, missing = dependencies_of_group
    if missing and group not in ('equipment-effect', 'equipment-warning'):
        raise ValueError(sorted(missing))
    for name in shared:
        manifest = json.loads((dest / f'{name}-resources.json').read_bytes())
        images.difference_update(manifest['image_candidates'])
    print(group, '引用', len(scripts), '待打包', len(images), '原档缺失', sorted(missing))
    return build(load_sources()['client'], dest, images, f'{group}-resources.json', scripts,
                 prefix=prefix, refresh_manifest=refresh_manifest)


def object_resources(dest, refresh_manifest=False):
    """落石与脚本召唤怪物的攻击动作共用 ACT 递归依赖收集。"""
    return incremental(dest, 'equipment-object', 'equipment_object',
                       dependencies(dest, object_ids=(8854,), summon_actions=True),
                       ('dungeon-monsters', 'dungeon-summons', 'equipment-effect'), refresh_manifest)


def special_resources(dest, refresh_manifest=False):
    """雷击、落点和气体复用地图火光、怪物死亡闪光和装备已有的 IMG。"""
    return incremental(dest, 'passive-special', 'passive_special_v2', dependencies(dest, special=True),
                       ('dungeon-maps', 'dungeon-deaths', 'equipment-effect', 'equipment-warning'),
                       refresh_manifest)


def attack_resources(dest, refresh_manifest=False):
    """5A887F、5A99D5 的预警子对象共用现有雷击图像，只补齐追踪冰波。"""
    return incremental(dest, 'equipment-attack', 'equipment_attack', dependencies(dest, object_ids=(10000,48080)),
                       ('equipment-effect',), refresh_manifest)


def apc_resources(dest, refresh_manifest=False):
    """4D1983 引用 D26BC0 的召唤解除动画，按 ANI 的完整路径区分同名图像。"""
    return incremental(dest, 'equipment-apc', 'equipment_apc', dependencies(dest, apc=True),
                       ('dungeon-monsters', 'dungeon-summons', 'equipment-effect'), refresh_manifest)


def run(refresh_manifest=False):
    """先复用普通怪物图集，再从原包按引用生成装备和专用对象增量。旧版 NPK 保持不变。"""
    from audio_resources import build as build_audio
    dest = ROOT / 'dnf-client'
    incremental(dest, 'equipment-effect', 'equipment_effect_v2', dependencies(dest),
                ('dungeon-monsters',), refresh_manifest)
    # CNMagicTargetWarning 由 4FAA40 内部产生，原始 EQU 参数中没有这一行。
    incremental(dest, 'equipment-warning', 'equipment_warning', dependencies(dest, warning=True),
                (), refresh_manifest)
    # 4C2C75 与 4C2DA6 的两次状态切换各创建一次跟随动画。
    incremental(dest, 'equipment-buff', 'equipment_buff', dependencies(dest, buff=True),
                (), refresh_manifest)
    object_resources(dest, refresh_manifest)
    special_resources(dest, refresh_manifest)
    attack_resources(dest, refresh_manifest)
    apc_resources(dest, refresh_manifest)
    build_audio(load_sources()['client'], dest, False, passive_hits=True, refresh_manifest=refresh_manifest)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--refresh-manifests', action='store_true', help='只更新派生清单，不覆盖已有的不同 NPK')
    run(parser.parse_args().refresh_manifests)
