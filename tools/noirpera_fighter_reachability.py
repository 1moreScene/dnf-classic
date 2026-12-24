"""只沿诺伊佩拉格斗家 action/event 根收集 KEY；保留未被选择的声明用于审计。"""
import hashlib
import json
import re
import sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
from reference_pvf import Archive
from reference_fighter_availability_exe import collect as availability
from noirpera_apc_audit import script_path,section


def collect():
    """原脚本与原允许位分别提供证据，不把目的地和移动方式的整数返回误当动作下标。"""
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    source=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-apcs.json').read_text())
    digest=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
    assert source['pvf_sha256']==digest
    rows=[]
    for index in ('5606','5607','5609'):
        actor=source['apcs'][index];owner=actor['path'];keys=actor['key_stream']
        scripts={};selected=set()
        def walk(path):
            """两条执行根递归原 import，留存原字节摘要及每个终端，不假设条件可满足。"""
            if path in scripts:return
            raw=pvf.read(path);scripts[path]=hashlib.sha256(raw).hexdigest();text=raw.decode('cp949')
            selected.update(re.findall(r'\[return(?: str)?\]\s*`([^`]+)`',text,re.I))
            for number in re.findall(r'\[return\]\s*(-?\d+)',text,re.I):
                if 0<=int(number)<len(keys):selected.add(keys[int(number)]['name'])
            for name in re.findall(r'\[import ai\]\s*`([^`]+)`',text,re.I):walk(script_path(owner,'ai',name))
        for slot in (0,2):walk(actor['ai_roots'][slot])
        raw=pvf.read(owner);scripts[owner]=hashlib.sha256(raw).hexdigest()
        limited=list(map(int,section(raw.decode('cp949'),'limit passiveobject').split()));assert not limited
        key_rows=[];reachable=set()
        shortcut_names=('a','s','d','f','g','h','q','w','e','r','t','y')
        for key in keys:
            raw=pvf.read(key['file']);scripts[key['file']]=hashlib.sha256(raw).hexdigest();text=raw.decode('cp949')
            inputs=re.findall(r'\[input\]\s*(?:\[state check2?\]\s*)?`([^`]+)`\s*(-?\d+)',text,re.I)
            skills=[]
            for name,hold in inputs:
                if name in shortcut_names:
                    slot=shortcut_names.index(name)
                    if slot<len(actor['quick_skills']):skills.append(actor['quick_skills'][slot])
            if key['name'] in selected:reachable.update(id for id,level in skills if level>0)
            key_rows.append(dict(**key,selected=key['name'] in selected,quick_skills=skills))
        rows.append(dict(index=int(index),path=owner,selected_keys=sorted(selected),reachable_quick_skills=sorted(reachable),
            quick_skills=actor['quick_skills'],keys=key_rows,limited_objects=limited,source_sha256=dict(sorted(scripts.items()))))
    assert rows[2]['reachable_quick_skills']==[20,37,83]
    return dict(exe_sha256='93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a',
        pvf_sha256=digest,scope='action/event全导入终端与原6DC730站立/跑动允许位；条件成立、完整KEY、真实发招另行验证。',
        apcs=rows,ground_availability=availability())


if __name__=='__main__':
    output=ROOT/'docs/pvf-script/evidence/fighter-noirpera-ai.json'
    output.write_text(json.dumps(collect(),indent=2,ensure_ascii=False)+'\n')
    print(output)
