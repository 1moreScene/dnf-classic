"""按已接入的地图物件、战斗派生物和临时装备入口收集实际调用的图集。"""
import json
import re

from audit_death_actions import CLIENT, registry, relative
from dungeon_resources import collect_maps
from monster_act_objects import script_dependencies
from town_area_resources import Archive, ROOT, load_sources, sha
from ui_resources import EXE_HASH

GROUP = 'object-layers'
OWNER = f'dungeon-{GROUP}-resources.json'


def apc_objects(pvf, scripts):
    """沿 AIC 的 KEY 声明和限制表查 APC 直接创建请求。召唤怪物走独立的编号表。"""
    actors = registry(pvf, 'aicharacter')
    # 脚本与现有 APC 回放中的创建请求相互核对，保留每个 KEY 的来源。
    expected = {613: {8065}, 5613: {8092, 8093}, 10302: {8368, 8369}, 25624: {8088}}
    for index, wanted in expected.items():
        owner = actors[index]
        raw = pvf.read(owner)
        scripts[owner] = sha(raw)
        source = raw.decode('cp949', 'replace')
        blocked = {int(i) for section in re.findall(
            r'\[limit passiveobject\](.*?)\[/limit passiveobject\]', source, re.S | re.I)
                   for i in re.findall(r'\d+', section)}
        found = set()
        for name in re.findall(r'`([^`]+\.key)`', source, re.I):
            path = relative(owner, 'key/' + name)
            data = pvf.read(path)
            requested = {int(i) for i in re.findall(
                rb'\[CREATE PASSIVEOBJECT\]\s*\[INDEX\]\s*(\d+)', data, re.I)}
            if ids := (requested - blocked) & wanted:
                scripts[path] = sha(data)
                found.update(ids)
        if found != wanted:
            raise ValueError(f'APC {index} 的物件请求变化 {wanted - found}')
        yield from sorted(found)


def dependencies(pvf):
    """依据 OBJ 实际读取的槽位选择入口，然后共用原有的 PTL、EQU 和 ANI 遍历器。"""
    objects = registry(pvf, 'passiveobject')
    scripts, roots = {}, set()

    def text(path):
        """保留选择入口的声明摘要，防止动作用的 PVF 与发布版本不一致。"""
        data = pvf.read(path)
        scripts[path] = sha(data)
        return data.decode('cp949', 'replace')

    def field(index, tag, count=1):
        """从对应的动作或字符串表取路径，区分根目录引用和相对引用。"""
        owner = objects[index]
        src = text(owner)
        row = re.search(r'(?im)^\[' + re.escape(tag) + r'\]\s*((?:`[^`]*`\s*)+)', src)
        names = re.findall(r'`([^`]+)`', row[1]) if row else []
        if len(names) < count:
            raise ValueError(f'{owner} [{tag}] 缺少路径')
        for name in names[:count]:
            normalized = name.replace('\\', '/').lower()
            roots.add(normalized if normalized in pvf.by_path else relative(owner, name))

    # MapObject::create 先选主体或 ACT，仅没有主体时才读字符串表中的粒子。
    field(1, 'string data')
    for index in (21, 847, 1065, 8467):
        field(index, 'basic motion')
    field(1065, 'string data', 2)
    field(8461, 'destroy particle')

    # 已登记的 MAP 可单独装入场景。读取地图的实际动画声明，不改迷宫或准入条件。
    maps = registry(pvf, 'map')
    for index, motion in ((232, 'animation/stonetower1.ani'), (12013, 'animation/aniflowerf.ani')):
        path = maps[index]
        if f'`{motion}`' not in text(path).lower().replace('\\', '/'):
            raise ValueError(f'{path} 未声明 {motion}')
        roots.add(relative(path, motion))

    # HunterSpittle 起飞和首次触地使用不同动画。
    for index in (30017, 30101):
        field(index, 'basic motion')
        field(index, 'etc motion')

    # CNCreateOnDestroyObject 从首个整数取得子物件编号。通用子物件只播放主体。
    for index in (60004, 60006):
        field(index, 'basic motion')
        child = re.search(r'(?im)^\[int data\]\s*(\d+)', text(objects[index]))
        if not child:
            raise ValueError(f'{objects[index]} 未声明销毁时创建的物件')
        field(int(child[1]), 'basic motion')

    # 7E0FE0 缓存的临时武器不走 equipment.lst。沿当前实现的 STAFF 数组取得三份 EQU。
    source = (ROOT / 'crates/game/src/dungeon/battle/rune.rs').read_text('utf8')
    staff = re.search(r'const STAFF\b[^=]+=\s*\[(.*?)\];', source, re.S)
    weapons = re.findall(r'"([^"]+\.equ)"', staff[1]) if staff else []
    if len(weapons) != 3:
        raise ValueError('请复核符文柱三件临时装备的来源')
    roots.update(weapons)
    for index in (51324, 51325, 51326):
        field(index, 'basic motion')
        field(index, 'etc motion', 2)

    # ACT 上的粒子和对象销毁后的末动作同样会取图，不能只检查 APC 本体或 MAP 摆放。
    roots.update(objects[index] for index in apc_objects(pvf, scripts))

    images, linked, missing = script_dependencies(pvf, sorted(roots), objects, registry(pvf, 'monster'))
    if missing:
        raise ValueError(f'物件依赖不完整 {sorted(missing)}')
    scripts.update(linked)
    return set(images), scripts


def additional(root, images):
    """只扣除进入对应场景时已经挂载的图包，不能依赖开发目录其他 NPK。"""
    result = set(images)
    for name in ('dungeon-monster-objects', 'dungeon-room-edges', 'dungeon-devices'):
        doc = json.loads((root / f'{name}-resources.json').read_bytes())
        result.difference_update(doc['image_candidates'])
    return result


def collect(root=CLIENT):
    """对照本机 Citris-60 的原始声明与项目 PVF，按正文摘要生成新包，重跑时逐字节复查。"""
    client = load_sources()['client']
    if sha((ROOT / 'raw-exe/DNF.exe').read_bytes()) != EXE_HASH:
        raise ValueError('DNF.exe 版本不一致')
    images, scripts = dependencies(Archive.open(root / 'Script.pvf'))
    # 项目宽屏 MAP 调整了物件坐标。两端分别走同一套取图路径，非地图声明仍校验原文。
    original, sources = dependencies(Archive.open(client / 'Script.pvf'))
    if original != images or scripts.keys() != sources.keys():
        raise ValueError('项目 PVF 与原版的物件图集或引用链不一致')
    for path, digest in scripts.items():
        if not path.endswith('.map') and sources[path] != digest:
            raise ValueError(f'项目与原版引用不一致 {path}')
    wanted = additional(root, images)
    collect_maps(client, root, wanted, scripts, GROUP, refresh_manifest=True,
                 package_name='dungeon_object_layers_{sha256}')
    print(f'{len(scripts)} 份脚本，{len(wanted)} 张新增，{len(images - wanted)} 张沿用已挂载图集')


if __name__ == '__main__':
    collect()
