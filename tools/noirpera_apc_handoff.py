"""为职业后端交接保留 AIC、AI 返回点、KEY 原输入和当前隔离回放；不把声明候选称作自然 AI 已执行。"""
import json
import re
from noirpera_apc_audit import ROOT,Archive,collect,section
from item_script_research import registry


def build():
    """复用既有完整闭包，只补职业技能消费者所需的原始调用点和技能表路径。"""
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    report=collect(pvf)
    playback=json.loads((ROOT/'artifacts/noirpera/apc-playback.json').read_text())
    jobs=('swordman','fighter','gunner','mage','priest','atgunner')
    groups={}
    for index,apc in report['apcs'].items():
        job=jobs[apc['job']]
        table={row['id']:row['path'] for row in registry(pvf,'skill/'+job+'skill.lst')}
        skills={i:level for i,level in apc['skills']+apc['quick_skills']}
        declarations=[]
        for skill,level in sorted(skills.items()):
            path=table[skill]
            text=pvf.read(path).decode('cp949')
            declarations.append(dict(skill=skill,level=level,path=path,
                command=section(text,'command').strip(),type=re.search(r'\[type\]\s*`([^`]+)`',text)[1]))
        keys=[]
        for ordinal,key in enumerate(apc['key_stream']):
            if key['name'] not in apc['selected_keys']:continue
            callers=[]
            for ai in apc['ai_files']:
                body=pvf.read(ai).decode('cp949')
                for match in re.finditer(r'\[return(?: str)?\]\s*(?:`([^`]*)`|(-?\d+))',body,re.I):
                    if match[1]==key['name'] or match[2] is not None and int(match[2])==ordinal:
                        callers.append(dict(path=ai,line=body[:match.start()].count('\n')+1,
                            instruction=match[0]))
            inputs=[]
            text=pvf.read(key['file']).decode('cp949')
            for match in re.finditer(r'\[input\]\s*(?:\[state check2?\]\s*)?`([^`]*)`\s*(-?\d+)',text,re.I):
                event=dict(line=text[:match.start()].count('\n')+1,key=match[1],hold=int(match[2]))
                if match[1] in 'asdfgh' and len(match[1])==1:
                    slot='asdfgh'.index(match[1])
                    if slot<len(apc['quick_skills']):event['shortcut_skill']=apc['quick_skills'][slot][0]
                if match[1].startswith('skill:'):event['direct_skill']=int(match[1].split(':')[1])
                inputs.append(event)
            observed=next((row for row in playback if row['index']==index and row['key']==key['name']),None)
            keys.append(dict(name=key['name'],path=key['file'],callers=callers,inputs=inputs,
                imports=re.findall(r'\[import key\]\s*`([^`]+)`',text,re.I),
                shortcut_candidates=sorted({e['shortcut_skill'] for e in inputs if 'shortcut_skill' in e}),
                isolated_playback=observed))
        groups.setdefault(job,[]).append(dict(index=int(index),aic=apc['path'],level=apc['level'],growth=apc['growth'],
            skills=declarations,keys=keys,all_key_inputs=apc['inputs'],creation_requests=apc['creations']))
    return dict(pvf_sha256=report['pvf_sha256'],
        scope='AI return/import 声明闭包；隔离 KEY 从站立回放仅证明该上下文结果。shortcut_candidates 对照实际 ASDFGH 默认映射；指令组合须继续读原SKL command，不能据空 used 自动判定全状态未实现。',
        shortcut_sources=['crates/pvf/src/monster/ai/key.rs::code','crates/game/src/skill/slots.rs::SHORTCUT_KEYS',
            'crates/game/src/dungeon/battle/apc.rs::from_scripts'],jobs=groups)


def main():
    """生成可重复读取的按职业交接文件，正文仍留在唯一原 PVF。"""
    report=build()
    path=ROOT/'artifacts/noirpera/apc-backend-handoff.json'
    path.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print({name:len(rows) for name,rows in report['jobs'].items()})


if __name__=='__main__':
    main()
