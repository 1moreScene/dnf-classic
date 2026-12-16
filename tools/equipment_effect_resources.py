"""仅处理普通装备已注册对象、ACT 子对象、怪物待机与召唤阵引用的本地 IMG。"""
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

MANIFEST='equipment-effect-resources.json'


def dependencies(dest,warning=False,buff=False,object_ids=(),special=False):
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


def object_resources(dest):
    """双端落石使用 8854 的 ACT 主体、附层和脚本创建的子对象，复用已有 IMG。"""
    name='equipment-object-resources.json'
    images,scripts,missing=dependencies(dest,object_ids=(8854,))
    if missing:
        raise ValueError(sorted(missing))
    for manifest in sorted(dest.glob('*resources.json')):
        if manifest.name != name:
            images.difference_update(json.loads(manifest.read_bytes()).get('image_candidates',{}))
    return build(load_sources()['client'],dest,images,name,scripts,prefix='equipment_object')


def special_resources(dest):
    """对照原 NPK 和现有清单，仅增量打包雷击、落点和气体所缺图集。"""
    name='passive-special-resources.json'
    images,scripts,missing=dependencies(dest,special=True)
    if missing:
        raise ValueError(sorted(missing))
    for manifest in sorted(dest.glob('*resources.json')):
        if manifest.name != name:
            images.difference_update(json.loads(manifest.read_bytes()).get('image_candidates',{}))
    return build(load_sources()['client'],dest,images,name,scripts,prefix='passive_special')


def run():
    """通过项目已有维护技能按白名单重建，已有清单只校验相同正文。"""
    dest=ROOT/'dnf-client'
    images,scripts,missing=dependencies(dest)
    for manifest in sorted(dest.glob('*resources.json')):
        if manifest.name not in (MANIFEST,'equipment-warning-resources.json','equipment-buff-resources.json'):
            images.difference_update(json.loads(manifest.read_bytes()).get('image_candidates',{}))
    print('引用',len(scripts),'待打包',len(images),'原档缺失',sorted(missing))
    report=build(load_sources()['client'],dest,images,MANIFEST,scripts,prefix='equipment_effect')
    print('包数',len(report['packages']))
    # CNMagicTargetWarning 由 4FAA40 内部产生，原始 EQU 参数中没有这一行。
    extra,extra_scripts,absent=dependencies(dest,warning=True)
    for manifest in sorted(dest.glob('*resources.json')):
        if manifest.name not in ('equipment-warning-resources.json','equipment-buff-resources.json'):
            extra.difference_update(json.loads(manifest.read_bytes()).get('image_candidates',{}))
    print('预警及落地',len(extra_scripts),len(extra),sorted(absent))
    build(load_sources()['client'],dest,extra,'equipment-warning-resources.json',extra_scripts,prefix='equipment_warning')
    # 4C2C75 与 4C2DA6 的两次状态切换各创建一次跟随动画。
    images,scripts,missing=dependencies(dest,buff=True)
    for manifest in sorted(dest.glob('*resources.json')):
        if manifest.name!='equipment-buff-resources.json':
            images.difference_update(json.loads(manifest.read_bytes()).get('image_candidates',{}))
    print('伪装',len(scripts),len(images),sorted(missing))
    build(load_sources()['client'],dest,images,'equipment-buff-resources.json',scripts,prefix='equipment_buff')

    object_resources(dest)
    special_resources(dest)


if __name__=='__main__':
    run()
