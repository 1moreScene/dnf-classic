"""899 个原槽的四档输入、原虚表、ACT 发令者、选取与动作消费分栏。"""
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import csv
import hashlib
import json
import re
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from test_monster_ai_slots import (OUT, DOC, baseline, load_trace, registry, run_trace,
                                   selected, table, verify_native, verify_script)
from audit_monster_ai import replay
from reference_pvf import Archive


def pack(value):
    """紧凑保存完整输入，保留零和空数组的区别。"""
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def batches(slots, cached):
    """按上轮场地重跑所有涉及的实际出生和隔离模板，各自保留不同类型。"""
    wanted = {n for n,_ in slots}
    groups = defaultdict(list)
    for r in table(DOC/"monster-ai-replay.tsv"):
        if int(r[0]) in wanted:
            groups[int(r[2]=="隔离")].append([int(r[k]) for k in (3,4,5,0,6,7)])
    assert [len(groups[i]) for i in (0,1)]==[205,153]

    def one(pair):
        """不同进程分别持有输出文件，部分完成的批次不可参与统计。"""
        isolated,part = pair
        folder = OUT/f"replay{isolated}-{part}"
        cases = groups[isolated][part::2]
        opts = dict(MONSTER_SLOT_PROBES="1", UNDERFOOT_PROBES="1", CHARNAK_REACTIONS="1")
        if isolated:
            opts["MONSTER_ISOLATED"]="1"
        return replay(folder,cases,cached,**opts)

    if cached:
        for i in (0,1):
            prior = [json.loads((OUT/f"replay{i}-{j}"/"cases.json").read_text()) for j in (0,1)]
            assert sorted(sum(prior,[]))==sorted(groups[i])
            for j in (0,1):
                groups[i][j::2]=prior[j]
    with ThreadPoolExecutor(4) as pool:
        return sum(pool.map(one,[(i,j) for i in (0,1) for j in (0,1)]),[])


def followups(slots,cached):
    """复核嵌套状态切换。只读初始原生分类，不依赖第一批的回放命中集合。"""
    wanted = {n for (n,_),r in slots.items() if r[-1].startswith("原生")}
    groups = defaultdict(list)
    for r in table(DOC/"monster-ai-replay.tsv"):
        if int(r[0]) in wanted:
            groups[int(r[2]=="隔离")].append([int(r[k]) for k in (3,4,5,0,6,7)])

    def one(isolated):
        """保存同帧先攻击后跳跃、换 ETC 等情况，不使用强制起手。"""
        opts=dict(MONSTER_SLOT_FOLLOWUP="1",UNDERFOOT_PROBES="1")
        if isolated:
            opts["MONSTER_ISOLATED"]="1"
        return replay(OUT/f"follow{isolated}",groups[isolated],cached,**opts)

    with ThreadPoolExecutor(2) as pool:
        plays=sum(pool.map(one,[0,1]),[])
    assert {r["case"][3] for r in plays}==wanted
    assert all(isinstance(r["natural"].get("entries"),dict) for r in plays)
    result=defaultdict(list)
    for r in plays:
        for sample in [r["natural"],*r["probes"]]:
            for slot,(ms,state) in sample.get("mapped",{}).items():
                key=r["case"][3],int(slot)
                if key in slots and not result[key]:
                    result[key]=[r["case"],ms,{k:sample[k] for k in ("distance","dy","seed","states") if k in sample},state]
            for slot,ms in sample["entries"].items():
                key=r["case"][3],int(slot)
                if key in slots and not result[key]:
                    result[key]=[r["case"],ms,{k:sample[k] for k in ("distance","dy","seed","states") if k in sample}]
    print("补测场景",len(plays),"涉及原槽",len(result))
    return result


def observations(plays):
    """只记录非强制场景自行进入的原槽。另存左右强制动作结果和实际产生的子项。"""
    seen,forced = defaultdict(list),defaultdict(list)
    for r in plays:
        n=r["case"][3]
        for name,samples in (("满血",[r["natural"]]),("距离",r["probes"]),("降血",r["reactions"])):
            for sample in samples:
                for i in sample["states"]:
                    if not seen[n,i]:
                        seen[n,i]=[name,r["case"],{k:sample[k] for k in ("distance","dy","seed","states") if k in sample}]
        for line in r["counters"]:
            if not seen[n,line[-1]]:
                seen[n,line[-1]]=["受击",r["case"],line]
        for s in r["slots"]:
            assert len(s["plays"])==2
            forced[n,s["slot"]].append([r["case"],[{k:p[k] for k in ("exited","ms","attack_boxes","throw_slots",
                "emitted","summoned","states","player_hp_loss") if k in p} for p in s["plays"]]])
    return seen,forced


def commands(archive,slots):
    """按 BEHAVIOR 下标反查检查组的即时换招和 34h 消息，记录未登记脚本与 ACT 原始文件。"""
    out=defaultdict(list)
    client=Archive.open(ROOT/"dnf-client/Script.pvf")
    counts=Counter()
    for name in sorted(archive.by_path):
        if name.endswith((".ai",".act")) and name.startswith(("monster/","passiveobject/")):
            assert archive.read(name)==client.read(name),name
            counts[Path(name).suffix]+=1
        if not name.endswith(".act"):
            continue
        data=archive.read(name)
        if b"[ATTACK_COMMAND]" not in data and b"[ATTACK]" not in data:
            continue
        data=data.decode("cp949","replace").replace("\r","")
        for op in ("SET ACTION","CHANGE ACTION FILE","TRIGGER","TRIGGER CHECK"):
            counts[op]+=data.count(f"[{op}]\n[ATTACK]")
        counts["ATTACK_COMMAND"]+=data.count("[ATTACK_COMMAND]")
        for j,block in enumerate(re.findall(r"\[BEHAVIOR\](.*?)(?:\[/BEHAVIOR\]|\Z)",data,re.S)):
            for op,slot in re.findall(r"(\[ATTACK_COMMAND\]|\[SET ACTION\]\s*\[ATTACK\])\s*(-?\d+)",block):
                for trigger in re.findall(r"\[TRIGGER\](.*?)\[/TRIGGER\]",data,re.S):
                    if not re.search(r"\[DO BEHAVIOR\]\s*\[CHECKUP OBJECT\]\s*"+str(j)+r"(?!\d)",trigger):
                        continue
                    for ids in re.findall(r"\[IS INDEX\]([^\[]*)",trigger):
                        for n in set(map(int,re.findall(r"\d+",ids))):
                            key=n,int(slot)
                            if key in slots:
                                item=[name,j," ".join(trigger.split())," ".join(block.split())]
                                if item not in out[key]:
                                    out[key].append(item)
    print("原始文件核对及 ACT 语句",counts)
    return out


def named_references(archive,rows,slots):
    """在怪物与物件脚本中反查精确动作路径，不把同名文件、动作替换或等待动作推断成选槽。"""
    import posixpath
    wanted=set()
    for n,i in slots:
        for rank in range(4):
            skill=next(s for s in rows[n,rank]["skills"] if s["slot"]==i)
            if skill["act"] or skill["body"]:
                wanted.add(skill["act"] or skill["body"])
    result=defaultdict(list)
    for owner in sorted(archive.by_path):
        if not owner.startswith(("monster/","passiveobject/")) or not owner.endswith((".act",".mob",".obj",".ai")):
            continue
        source=archive.read(owner).decode("cp949","replace").replace("\\","/").lower()
        tag=""
        for line_no,line in enumerate(source.splitlines(),1):
            line=line.strip()
            if line.startswith("["):
                tag=line
            if ".act" not in line and ".ani" not in line:
                continue
            for raw in re.findall(r"`([^`]+\.(?:ani|act))`",line):
                path=posixpath.normpath(posixpath.join(posixpath.dirname(owner),raw)).lstrip("/")
                if path not in archive.by_path:
                    path=posixpath.normpath(raw).lstrip("/")
                if path in wanted:
                    result[path].append([owner,line_no,tag])
    return result


def original_blocks(archive, sheet, slots):
    """附上原文件中明确引用该槽的攻击参数。攻击后续、命中回调和选槽条件分开记录。"""
    out=defaultdict(list)
    for n in sorted({k[0] for k in slots}):
        data=archive.read(sheet[n][2]).decode("cp949","replace").replace("\r","")
        for tag,body in re.findall(r"\[(jump attack|hold attack|warp attack|counter attack|dash attack)\](.*?)\[/\1\]",data,re.S):
            for field,number in re.findall(r"`\[(attack index|after attack)\]`\s*(-?\d+)",body):
                out[n,int(number)].append([tag,field," ".join(body.split())])
    return out


def script_roots(roots, n):
    """展示原脚本两棵树的所有数值返回，未声明树不推断为无条件返回零。"""
    result=defaultdict(list)
    for rank in range(4):
        trees=roots[n,rank]["roots"]
        if trees:
            for k in (2,0):
                t=trees[k]
                result[k,t["path"],t["missing"],tuple(t["returns"])].append(rank)
    return [[ranks,*item] for item,ranks in result.items()]


def replacements(rows, n, i):
    """替换某槽和开闭某个触发器均不等同于选择该槽。"""
    out=defaultdict(list)
    for rank in range(4):
        for label,groups in rows[n,rank]["edges"].items():
            for e in groups:
                if any(needle in e["command"] for needle in (
                    f"ChangeActionFile(Attack({i}),",f"Trigger(TriggerSlot {{ action: Attack({i}),")):
                    out[label,pack(e)].append(rank)
    return [[ranks,label,json.loads(edge)] for (label,edge),ranks in out.items()]


def paths(rows,roots,n,i):
    """合并完全相同的返回路径，保留各档根文件及导入条件的短路次序。"""
    result=defaultdict(list)
    for rank in range(4):
        for branch,k in (("tree",2),("event",0)):
            for slot,tests in rows[n,rank][branch]:
                if slot==i:
                    root=roots[n,rank]["roots"][k]["path"]
                    result[branch,root,tuple(tests)].append(rank)
    return [[ranks,branch,root,tests] for (branch,root,tests),ranks in result.items()]


def actions(rows,n,i):
    """区别自身换招、检查组换招、发给自身的消息和实际执行产生的请求。"""
    edges=defaultdict(list)
    hits=[]
    for rank in range(4):
        r=rows[n,rank]
        for label,groups in r["edges"].items():
            for e in groups:
                cmd=e["command"]
                if not cmd.startswith(("AttackAction(","Message(Attack(")) or i not in map(int,re.findall(r"-?\d+",cmd)):
                    continue
                which=re.findall(r"Which\(([^)]*)\)",e["steps"])
                if not (cmd.endswith(", true)") or e["selector"]=="Me" or
                        e["selector"]=="Checked" and (not which or which[-1]=="Me")):
                    continue
                edges[label,pack(e)].append(rank)
        if not rank:
            hits=[[label,d[str(i)]] for label,d in r["emitted"].items() if str(i) in d]
    return [[ranks,label,json.loads(edge)] for (label,edge),ranks in edges.items()],hits


def previous():
    """沿用原登记编号和原槽的专项证据，避免把外形相同的另一只怪物当作调用者。"""
    out={(int(r[0]),int(r[1])):r[-1] for r in table(DOC/"monster-slots.tsv")}
    for r in table(DOC/"charnak-slots.tsv"):
        out[int(r[3]),int(r[7])]=" / ".join(r[18:22])
    return out


def reason(n,i):
    """只列经脚本的相反分支、状态门和变量写入位置证实的限制，不合成返回。"""
    if (n,i) in {(56701,1),(56702,1),(56702,2),(61410,1),(61432,1)}:
        return "546356 取 +22B4，普通状态 8 的 +20DC 不写此字段，尚未确认相应 MyAttack 值的写入者"
    return {
        61101:"7AC9C3→4BAB60 要求状态 0，路径要求 MyState=1",
        61347:"同次求值中同一范围敌人数先小于 3 又至少 3",
        61705:f"同次求值 HP 大于 80% 又不超过 {50 if i==3 else 30}%",
        61811:"同次求值无色数小于 1 又至少 7",
    }[n]


SPECIAL={
    (60016,0):"7CC69C 取 L13 HP→7CCBCE、7CCC9D 查同队未满比例最低者→原槽 0→7CDC60 状态 19→7CD305 ETC4→7CD3E8 交付 500ms，实际空投夹具验证",
    (60017,0):"7CC704 取 L14 MP→7CCBCE、7CCC9D 查同队未满比例最低者→原槽 0→7CDC60 状态 19→7CD305 ETC4→7CD426 交付 500ms，实际空投夹具验证",
    (904,3):"7F3DFE→7F3940 同队同控制者有 CNSpirit、已用次数小于 M19。也接受 7F47DD 从 4 改入。summoner-monsters.md",
    (904,4):"7F3DFE→7F3940 同队同控制者有 CNSpirit、已用次数小于 M20、自身 HP 不高于 15%。7F3840 查同队最近精灵，7F47DD 无目标或距离大于100时改成3。summoner-monsters.md",
    (1077,2):"878683 当前HP低于最大HP右移一位，第二档开启。878073 锁存→876C10(0)按席位分组，8779A6 撤销开关，超过60秒或死亡恢复",
    (1077,3):"878603 当前HP低于最大HP整除5乘4，首档开启 3/7。8780EB 附加动画 2/3 及 MOB 投掷表",
    (1077,6):"878683 低于半血且首档已执行后开启。878200→87828D→7B1700 召 1080，持续 D5",
    (1077,7):"878603 首档开启。8781E0→877BE0 严格超过3000ms，控制端重查角色目标、+308及高度小于5，877CF5→4FAF50，877D7C→30529",
    (1077,8):"8787A0 二次转职无色或 8765F0 累积伤害→877950 无塔检查→8(8)→30534→620150",
    (1077,9):"8782A0 锁存。877EBC 在非 8(9) 切换中重入 9，8782E3 无塔解除。877F53 严格超过 D0 经 7B1700 召 1080",
    (1080,0):"873F90 超过1000ms→873EA0→4FC970(80,10)，非状态8且+3041为0，控制端经873F39提交原槽0。结束计数达到+3038触发+67C",
    (61128,10):"last.act→恢复100%→待机→AED88D 提交状态8。原包 last.obj 未查到 LST 登记，只验证原 ACT 独立派发",
    (1020,3):"511947 非空表只复制三行，50B78B 不枚举 3。仅验证显式原槽 3 可以播出",
    (60006,3):"82A4A0→82BA20→827450。控制端出生时钟严格超过上次治疗截止且未挂起，下一次更新结算",
    (1090,4):"7D8100 到期才查 505800。7D9869 退出状态 8 后 5E4E90(3) 仅选 1086",
    (1086,2):"7E0A00→7E0B90 存为下次颜色，7E0630 在退出原槽 2 时放 51326。1067→62F2D3→6CDCF0 查凯恩再发 16h",
    (1089,0):"501F32 零视野通过。7E0DF0 有效命中自毁→7E0880 注销→7E0975 受体+2CC→51327→6CE240→75D295",
    (56412,1):"Move.act 检查召唤者和角色距离≤100，AEDBE8→943177→7AC579，待机时提交 8",
    (56412,2):"Move.act 检查召唤者和角色距离≥101，AEDBE8→943177→7AC579，待机时提交 8",
}


def lineage(n,i,skill,groups,prior):
    """把同版本已核实的调用者、未登记文件和普通候选失败条件分开。"""
    note=[]
    if (n,i) in SPECIAL:
        note.append(SPECIAL[n,i])
    if (n,i) in prior and prior[n,i] not in note:
        note.append(prior[n,i])
    if i==1 and n in (201,202,3015,10004,42003,43003):
        note.append("81C620 横距严格小于150且允许跳跃，状态8(1)→81D6E8→81D430 嵌套状态6，05仍为8(1)。spine-jungle.md")
    if (n,i) in ((500,1),(500,2),(501,1)):
        note.append("81B000→81A010 未扎根、有效目标且横距严格大于280，仍查攻击概率。spine-jungle.md")
    if n==501 and i in (3,4):
        note.append("扎根恢复路径未开此行。spine-jungle.md")
    if n==1085 and i in (1,2):
        note.append("7EAD90 地下阻止候选。"+("7EC904→19→20→21 以D0计时" if i==1 else "7EDD57→23→24→21 以D5计时、D6/D7追踪")+"。monster-motion-scale.md")
    if n in (751,752) and i==1:
        note.append("7FF841 第3帧起创建48029，7FF92B 第8帧起转状态17，7FFBAD→30301。尚未据此确认启用条件。monster-attacks.md")
    if n==61708 and 4<=i<=8:
        note.append("三份HP导入及七条自跳转闭包不含该槽。fortress-ai.md")
    if n==56034 and i==8:
        note.append("仅发现8→0的出边。fortress-ai.md")
    if n in (61129,61130,61131,61132,61133) and i==0:
        note.append("_stonemove.act 与登记的 StoneMove.act 不同。未查到前者的装入者")
    if n==60010 and i==0:
        note.append("7D4A30 来源技能43→7D4FE0 状态0或9的到期/来源门→死亡回调7D4710。已复测召唤与到期，未证实此链使用状态8(0)")
    if n==60011 and i==0:
        note.append("7C9820 原生倒计时→7C9620 爆炸→7C95B0 状态17。vilmark_robot 复测通过，未证实召唤或自爆依赖普通槽0")
    if n==61146 and i==13:
        note.append("与等待动作引用同一文件，等待时播放不能作为 8(13) 证据")
    if n in (61412,61413) and i in (3,7):
        note.append("同一 MOB 内两次引用此路径。保留原槽，不能按文件名合并"+("。change_move.act 第78行仅替换槽6" if (n,i)==(61412,7) else ""))
    if n in (1077,1078,1096) and i==1:
        note.append("878022→876A50→877730 仅确认原生动作消费者，未确认独立选择入口")
    if n in (1078,1096) and i==2:
        note.append("878073→876C10 使用共用状态回调。没有 1077 的 878603 两档开关")
    if n in (1078,1096) and i==6:
        note.append("878200→87828D→7B1700 召 1080，持续 D5。仅确认消费，不能据此认定选取")
    if n in (1078,1096) and i in (8,9):
        note.append("共用 877DE0。+678 为 509FB0，+314 为 876690，未确认独立的原槽 8 入口和后续转 9 的触发")
    if groups:
        note.append("检查组原文见发令列，仍需区分索引条件、来源是否登记及其他过滤")
    if skill["kind"]:
        rates=skill["kind"][0]
        if rates==[0,0,0]:
            note.append("三列初值全零，普通505800在初值及非负抽样下不选，另查运行时改写与显式请求")
        elif rates[:2]==[0,0]:
            note.append("初值仅第三列非零，普通505800须有合格敌对221h物件")
        elif skill["friend"] and not skill["enemy"]:
            note.append("ATK允许友方而不允许敌方，单个敌对角色不能验证友方效果")
    return " / ".join(note) or "-"


def report(rows,plays,extra):
    """每个原槽只写一行。候选、求值、动作请求和实际更新没有包含关系。"""
    slots=baseline()
    sheet={int(r[0]):r for r in table(DOC/"monster-ai-registry.tsv")}
    roots={(r["id"],r["difficulty"]):r for r in map(json.loads,(OUT/"registry.jsonl").read_text().splitlines())}
    archive=registry.original_monster_archive()
    raw,_,_,offset=registry.load_pe(ROOT/"raw-exe/DNF.exe")
    print("EXE",hashlib.sha256(raw).hexdigest(),"PVF",hashlib.sha256(archive.data).hexdigest())
    native=verify_native(rows,slots)
    script=verify_script(rows,slots,archive)
    found=selected(rows)
    sent=commands(archive,slots)
    blocks=original_blocks(archive,sheet,slots)
    refs=named_references(archive,rows,slots)
    seen,forced=observations(plays)
    prior=previous()
    counts=Counter()
    output=OUT/"monster-ai-899.tsv"
    with output.open("w",encoding="utf8") as f:
        writer=csv.writer(f,delimiter="\t",lineterminator="\n")
        writer.writerow(["编号","名称","原槽","上轮分类","MOB","RTTI","虚表","原程序分派偏移及地址","ACT或ANI",
                         "四档使能","条件回调及反击或无色选中","原始攻击段","四档根与返回全集","动作替换及开关引用","AI输入和原生攻击种类","原生范围和概率对照次数","脚本原槽总数","返回路径","求值选中输入",
                         "自身动作触发及行为","ACT执行发出的请求","其他ACT检查组发令","非强制回放样本","原生补测状态入口","左右强制动作结果",
                         "同路径脚本引用及行号","本轮专项或前次独立证据","本轮验证范围"])
        for key,r in sorted(slots.items()):
            n,i=key
            name,path,rtti,address=sheet[n][1:5]
            vt=int(address,16)
            callbacks=" ".join(f"+{pos:X}={struct.unpack_from('<I',raw,offset(vt+pos))[0]:X}" for pos in
                               (0x168,0x194,0x238,0x268,0x274,0x314,0x60c,0x62c,0x678,0x688,0x6ac,0x6bc,0x6e0,0x6e4))
            skills=[next(s for s in rows[n,j]["skills"] if s["slot"]==i) for j in range(4)]
            s=skills[0]
            trace=paths(rows,roots,n,i)
            edges,emitted=actions(rows,n,i)
            assert key in forced
            assert bool(trace)==("有返回" in r[-1])
            detail=lineage(n,i,s,sent[key],prior)
            if trace and key not in found:
                detail=reason(n,i)+(" / "+detail if detail!="-" else "")
            events=[d for d in rows[n,0]["transitions"] if d[0]==i]
            if key in seen:
                status="受击反击" if seen[key][0]=="受击" else "战斗更新选取"
            elif extra[key]:
                status="补测状态入口"
            elif key in ((60016,0),(60017,0)):
                status="空投恢复选取"
            elif key in SPECIAL:
                status="隔离专项"
            elif any(d[1]=="4EA05B" for d in events):
                status="无色事件选中"
            elif any(d[1]=="50A2A6" for d in events):
                status="受击反击"
            elif key in found:
                status="提供开关后选取" if found[key][2] else "AI独立选取"
            elif trace:
                status="返回路径受限"
            elif emitted:
                status="ACT独立执行"
            elif edges or sent[key]:
                status="ACT声明待触发"
            elif not s["enabled"] and any(d[1]=="500DD0" and d[4] for d in events):
                status="条件回调开启"
            elif key in prior:
                status="已有专项记录"
            elif (n==1080 and i==0) or (n in (1077,1078,1096) and i in (8,9)):
                status="原生派生入口待验证"
            elif key in native and s["kind"][0]==[0,0,0]:
                status="初始概率全零待查"
            elif key in native and s["kind"][0][:2]==[0,0]:
                status="初始仅物件概率待查"
            elif key in native:
                status="原生候选未选取" if s["enabled"] else "原生开关关闭待查"
            else:
                status="未确认外部入口"
            counts[status]+=1
            params={k:rows[n,0][k] for k in ("sight","keep","delay","probability")}
            params.update({k:s[k] for k in ("kind","cool","enemy","friend")})
            if s["probe"]: params["odds"]=s["probe"]["odds"]
            if s["probe"]:
                probe=s["probe"]
                params["sample_position"]=[probe["right"],*probe["delta"]]
                params["samples"]=probe["samples"]
                if all(pair==[0,0] for pair in s["kind"][1]):
                    detail=(detail+" / " if detail!="-" else "")+"原行四组范围都为零。边界对照不证明原生独立入口可用"
            references={p:refs.get(p,[]) for v in skills if (p:=v["act"] or v["body"])}
            writer.writerow([n,name,i,r[-1],path,rtti,address,callbacks,s["act"] or s["body"] or "-",
                "".join(str(int(x["enabled"])) for x in skills),pack(events),pack(blocks[key]),pack(script_roots(roots,n)),pack(replacements(rows,n,i)),pack(params),pack(native.get(key)),script.get(key,"-"),
                pack(trace),pack(found.get(key)),pack(edges),pack(emitted),pack(sent[key]),pack(seen[key]),pack(extra[key]),pack(forced[key]),pack(references),detail,status])
    assert len(table(output))==sum(counts.values())==899
    print(counts)
    print("非强制",sum(bool(seen[k]) for k in slots),"求值",len(found),"检查组发令",sum(bool(sent[k])for k in slots))
    print("双树无返回",Counter((bool(actions(rows,*k)[0]),bool(actions(rows,*k)[1]),bool(sent[k])) for k,r in slots.items()if r[-1]=="两树都无返回"))
    return output


def unresolved(report_path):
    """仅列需要进一步确认的原槽。保留完整表的行号，方便查找返回条件、派生回调与测试输入。"""
    gaps={"未确认外部入口","ACT声明待触发","初始概率全零待查","原生开关关闭待查","初始仅物件概率待查",
          "原生候选未选取","原生派生入口待验证","返回路径受限"}
    rows=[(line,r) for line,r in enumerate(table(report_path),2) if r[-1] in gaps]
    with (report_path.parent/"pending.tsv").open("w",encoding="utf8") as f:
        writer=csv.writer(f,delimiter="\t",lineterminator="\n")
        writer.writerow(["完整表行号","编号","名称","原槽","本轮验证范围","原生类","MOB","ACT或ANI","四档使能","专项记录"])
        for line,r in sorted(rows,key=lambda item:(item[1][-1],item[0])):
            writer.writerow([line,*r[:3],r[-1],r[5],r[4],r[8],r[9],r[-2]])
    print("待进一步确认",len(rows))


def main():
    """默认从零执行。只读复核时仍逐项运行原 EXE，核对旧批次完整性。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report-only",action="store_true")
    args=parser.parse_args()
    rows=load_trace() if args.report_only else run_trace()
    output=report(rows,batches(baseline(),args.report_only),followups(baseline(),args.report_only))
    unresolved(output)


if __name__=="__main__":
    main()
