"""按需重打包角色页面 IMG，并保留 Citris 客户端中文词条原文。"""
from __future__ import annotations
import argparse
import importlib.util
import json
import os
import re
import tempfile
from pathlib import Path
from ui_resources import ROOT, EXE_HASH, MAINTENANCE_SCRIPT, sha, write_exact
from npk_img_probe import filename_key, read_index
from version_manifest import load_sources

IMAGES = {f'sprite/interface/{name}.img' for name in ('newselectcharacter','newcreatecharacter','selectcharacter')}


def build(client, output, images=None, manifest_name='character-resources.json', scripts=None, prefix='appearance', refresh_manifest=False, string_tables=None, extend_packages=False, image_aliases=None):
    """逐包闭合所需 IMG，通过维护技能重建新包；完整 PVF 保持现有可编辑副本。"""
    exe = ROOT/'raw-exe/DNF.exe'
    if sha(exe.read_bytes()) != EXE_HASH:
        raise ValueError('EXE version mismatch')
    key = filename_key(exe)
    needed=IMAGES if images is None else images
    candidates = {}
    for item in os.scandir(client/'ImagePacks2'):
        pack = Path(item.path)
        if not item.is_file() or pack.suffix.lower() != '.npk':
            continue
        with pack.open('rb') as source:
            for entry in read_index(source,pack.stat().st_size,key):
                if entry['path'].lower() in needed:
                    candidates.setdefault(entry['path'].lower(),[]).append((pack,entry))
    if needed-candidates.keys():
        raise ValueError(f'missing images: {needed-candidates.keys()}')
    spec=importlib.util.spec_from_file_location('npk_maintenance',MAINTENANCE_SCRIPT)
    maintenance=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(maintenance)
    from priest_weapon_resources import order_sources
    order_sources(client, candidates)
    groups={}
    for name, owners in candidates.items():
        groups.setdefault(owners[-1][0],[]).append(name)
    report=dict(schema_version=1,exe_sha256=EXE_HASH,packages=[],files=[],image_candidates={})
    if image_aliases:
        # 只登记逐项核实的脚本拼写差异，原包内的名称和正文保持不变。
        from client_images import validate_aliases
        report['image_aliases'] = validate_aliases(manifest_name, image_aliases, candidates)
    if scripts is not None:
        report['scripts']=scripts
    pending=[]
    # 已经发布的增量包只允许按同源 IMG 扩充。原清单、当前文件和同一原包重建三者都须一致。
    previous = {}
    manifest = output / manifest_name
    if extend_packages and refresh_manifest and manifest.is_file():
        previous = {p['output']: p for p in json.loads(manifest.read_bytes())['packages']}
    expandable = {}
    for pack,names in sorted(groups.items()):
        raw=pack.read_bytes()
        packed,plan=maintenance.rebuild(raw,key,include=names)
        path='ImagePacks2/'+(prefix+'_' if images is not None else 'characters_')+pack.name.lower()
        if path in previous:
            old = previous.pop(path)
            old_names = {e['path'].lower() for e in old['entries']}
            if not old_names <= set(names) or sha(raw) != old['source_sha256']:
                raise ValueError(f'not an expansion of original package: {path}')
            if old_names != set(names):
                before, _ = maintenance.rebuild(raw, key, include=old_names)
                if sha(before) != old['sha256'] or (output/path).read_bytes() != before:
                    raise ValueError(f'changed package: {path}')
                expandable[output/path] = before
        pending.append((output/path,packed))
        report['packages'].append(dict(source='ImagePacks2/'+pack.name,output=path,source_sha256=sha(raw),sha256=sha(packed),entries=[v['after'] for v in plan['retained']]))
    if previous:
        raise ValueError(f'missing original packages: {sorted(previous)}')
    for name,owners in sorted(candidates.items()):
        report['image_candidates'][name]=[]
        for pack,entry in owners:
            with pack.open('rb') as source:
                source.seek(entry['offset'])
                body=source.read(entry['bytes'])
            report['image_candidates'][name].append(dict(source='ImagePacks2/'+pack.name,sha256=sha(body)))
    for name in (string_tables if string_tables is not None else ([] if images is not None else ['etc.txt','character.txt'])):
        raw=(client/'Strings'/name).read_bytes()
        raw.decode('gbk')
        path='Strings/'+name
        report['files'].append(dict(path=path,sha256=sha(raw),encoding='gbk'))
        pending.append((output/path,raw))
    pending.append((output/manifest_name,(json.dumps(report,ensure_ascii=False,indent=2)+'\n').encode('utf-8')))
    for path,raw in pending:
        if path.exists() and path.read_bytes()!=raw:
            if path in expandable or (refresh_manifest and path==output/manifest_name):
                continue
            raise ValueError(f'existing output differs: {path}')
    for path,raw in pending:
        if path in expandable or (refresh_manifest and path==output/manifest_name and path.exists() and path.read_bytes()!=raw):
            # 只原子更新派生清单和已逐字节校验过的增量包。
            if path in expandable and path.read_bytes() != expandable[path]:
                raise ValueError(f'package changed during expansion: {path}')
            with tempfile.NamedTemporaryFile(dir=path.parent,prefix=path.name+'.',delete=False) as temporary:
                temporary.write(raw)
                replacement=Path(temporary.name)
            os.replace(replacement,path)
        else:
            write_exact(path,raw)
    return report


def appearance_dependencies(pvf):
    """独立解析默认鬼剑士装备引用、LAY 和 ANI，收集选角休息动作所需 IMG。"""
    import sys
    sys.path.insert(0,str(ROOT/'tests'))
    from reference_pvf import Archive
    from reference_ani import parse
    archive=Archive(pvf.read_bytes())
    pairs={int(n):p.replace('\\','/').lower() for n,p in re.findall(r'(\d+)\s+`([^`]+)`',archive.read('equipment/equipment.lst').decode('utf-8-sig'))}
    scripts={}
    def read(path):
        """记录从完整归档读取的真实正文摘要。"""
        body=archive.read(path)
        scripts[path]=dict(path=path,sha256=sha(body),bytes=len(body))
        return body
    animations=[('character/swordman/animation/rest.ani',(0,0))]
    read('character/character.lst');read('character/swordman/swordman.chr');read('equipment/equipment.lst')
    for number in [39400,40600,41000,41800,42200,27000]:
        path='equipment/'+pairs[number]
        text=read(path).decode('cp949')
        variation=tuple(map(int,re.search(r'\[variation\]\s+(\d+)\s+(\d+)',text).groups()))
        for priority,folder,include in re.findall(r'\[layer variation\]\s+(-?\d+)\s+`([^`]+)`\s+<include>\s+`([^`]+)`',text):
            declaration=read(include.lower()).decode('cp949')
            resting=re.search(r'\[rest motion\]\s+`([^`]+)`',declaration)[1]
            animations.append((str(Path(path).parent).replace('\\','/')+'/'+resting.replace('%s',folder).lower(),variation))
    images=set()
    for path,variation in animations:
        clip=parse(read(path))
        for image in clip['image_paths']:
            template=image['text'];count=template.count('%')
            name=(template%variation[:count] if count else template).replace('\\','/').lower()
            if '%' in name:
                raise ValueError(f'unsupported appearance image format: {path}: {name}')
            images.add(name if name.startswith('sprite/') else 'sprite/'+name)
    return images,list(scripts.values())


def action_dependencies(pvf):
    """沿用主体与装备整份 IMG，仅闭合上挑两份原 ANI 的附加图像引用。"""
    import sys
    sys.path.insert(0, str(ROOT/'tests'))
    from reference_pvf import Archive
    from reference_ani import parse
    archive = Archive(pvf.read_bytes())
    images = set(); scripts = []
    for path in ['character/swordman/effect/animation/upperslash1.ani', 'character/swordman/effect/animation/upperslash2.ani']:
        body = archive.read(path)
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        for image in parse(body)['image_paths']:
            name = image['text'].replace('\\', '/').lower()
            if '%' in name:
                raise ValueError(f'undeclared action effect variation: {path}: {name}')
            images.add(name if name.startswith('sprite/') else 'sprite/'+name)
    return images, scripts


def main():
    """读取本机来源并生成可复核的独立角色素材清单。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output',type=Path,default=ROOT/'dnf-client')
    parser.add_argument('--refresh-manifests',action='store_true',help='仅更新派生 JSON 清单；素材正文仍必须完全相同')
    args=parser.parse_args()
    report=build(load_sources()['client'],args.output)
    images,scripts=appearance_dependencies(args.output/'Script.pvf')
    appearance=build(load_sources()['client'],args.output,images,'appearance-resources.json',scripts,refresh_manifest=args.refresh_manifests)
    dialog=build(load_sources()['client'],args.output,{'sprite/interface/createcharacter.img'},'character-dialog-resources.json',[],prefix='character_dialog')
    effects=build(load_sources()['client'],args.output,{'sprite/interface/selectcharactereffect.img','sprite/interface/selectcharactereffectanimation.img'},'character-effects-resources.json',[],prefix='character_effects')
    account=build(load_sources()['client'],args.output,{'sprite/interface/newwindowui/channelbase.img'},'account-resources.json',[],prefix='account')
    action_images, action_scripts = action_dependencies(args.output/'Script.pvf')
    actions = build(load_sources()['client'], args.output, action_images, 'character-action-resources.json', action_scripts, prefix='character_actions', refresh_manifest=args.refresh_manifests)
    from job_resources import dependencies, skill_resources
    skill_resources(load_sources()['client'], args.output, refresh_manifest=args.refresh_manifests)
    job_images,job_scripts=dependencies(args.output/'Script.pvf')
    jobs=build(load_sources()['client'],args.output,job_images,'job-resources.json',job_scripts,prefix='jobs',refresh_manifest=args.refresh_manifests)
    from default_weapon_resources import build_defaults
    build_defaults(load_sources()['client'], args.output)
    from active_status_resources import build_active_status
    statuses, status_scripts, status_images = build_active_status(load_sources()['client'], args.output, refresh_manifest=args.refresh_manifests)
    from equipment_weakness_resources import prepare as prepare_weakness
    weakness, weakness_images = prepare_weakness(load_sources()['client'], args.output)
    from client_language import produce
    language,language_manifest=produce(load_sources()['client'])
    write_exact(args.output/'native/ui-numbered-zh.str',language)
    write_exact(args.output/'character-language.json',(json.dumps(language_manifest,ensure_ascii=False,indent=2)+'\n').encode('utf-8'))
    print(json.dumps(dict(packages=sum(len(r['packages']) for r in [report,appearance,dialog,effects,actions,account,jobs,statuses,weakness]),images=len(IMAGES)+len(images)+4+len(action_images)+len(job_images)+status_images+weakness_images,scripts=len(scripts)+1+len(action_scripts)+len(job_scripts)+status_scripts+2)))


if __name__=='__main__':
    main()
