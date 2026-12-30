"""逐槽反查四档根、入边及发令者，结合本地客户端的测试记录生成可重跑的清单。"""
import csv
import hashlib
import json
import os
import posixpath
import re
import subprocess
from collections import defaultdict, Counter
from pathlib import Path
from audit_monster_ai_slots import (ROOT, DOC, table, registry, pack, Archive,
                                    verify_native, verify_script, actions, paths)

WORK = ROOT / "artifacts/monster-ai-300"
REPORT = DOC / "monster-ai-300.tsv"
RECIPIENTS = DOC / "monster-ai-300-recipients.tsv"


def remaining():
    """冻结上轮结果。逐项使用原始行号和未压缩槽，不能由本轮结果反推输入。"""
    previous = DOC / "monster-ai-899.tsv"
    assert hashlib.sha256(previous.read_bytes()).hexdigest() == "52110e9077eaa642787ce240af40167e5ab3132d8ca87f8b5658a131f31c8d65"
    gaps = {"未确认外部入口", "ACT声明待触发", "初始概率全零待查", "原生开关关闭待查", "初始仅物件概率待查",
            "原生候选未选取", "原生派生入口待验证", "返回路径受限"}
    result = {(int(r[0]), int(r[2])): (line, r) for line, r in enumerate(table(previous), 2) if r[-1] in gaps}
    assert len(result) == 300
    return result


def source_map(pvf):
    """从两张 LST 出发解析相对路径。保留对象编号、声明行及中间 ACT，区分未挂载文件。"""
    roots, refs = defaultdict(list), defaultdict(list)
    local = Archive.open(ROOT / "dnf-client/Script.pvf")
    for folder in ("monster", "passiveobject"):
        path = f"{folder}/{folder}.lst"
        for n, file in re.findall(r"(\d+)\s*`([^`]+)`", pvf.read(path).decode("cp949", "replace")):
            roots[folder + "/" + file.lower().replace("\\", "/")].append(int(n))
    counts = Counter()
    for path in sorted(pvf.by_path):
        if not path.startswith(("monster/", "passiveobject/")) or not path.endswith((".act", ".obj", ".mob", ".ai")):
            continue
        raw = pvf.read(path)
        if path.endswith((".act", ".ai")):
            assert raw == local.read(path), path
            counts[Path(path).suffix] += 1
        tag = ""
        for line, text in enumerate(raw.decode("cp949", "replace").replace("\\", "/").lower().splitlines(), 1):
            if text.lstrip().startswith("["):
                tag = text.strip()
            if ".act" not in text:
                continue
            for rel in re.findall(r"`([^`]+\.act)`", text):
                dest = posixpath.normpath(posixpath.join(posixpath.dirname(path), rel)).lstrip("/")
                if dest not in pvf.by_path:
                    dest = posixpath.normpath(rel).lstrip("/")
                refs[dest].append([path, line, tag])
    print("原包逐文件核对", counts, "LST", len(roots), flush=True)
    return roots, refs


def owners(path, roots, refs, visited=()):
    """只沿实际路径向上找发令源，递归到 MOB 或 OBJ 后还要检查登记号。"""
    if path in visited:
        return
    for src, line, tag in refs[path]:
        if src.endswith(".act"):
            for chain in owners(src, roots, refs, (*visited, path)):
                yield [*chain, [src, line, tag]]
        else:
            yield [[src, line, tag, roots.get(src, [])]]


def recipient_audit(pvf, roots, refs, slots):
    """逐条反查行为组和实际写入对象。END 写来源，不能把筛选者的同号槽当作被调用。"""
    scalar = r"(?:-?\d+|\[RANDOM SELECT\].*?\[/RANDOM SELECT\]|\[RANDOM\].*?\[/RANDOM\])"
    operation = re.compile(r"(\[SET ACTION\] \[ATTACK\]|\[ATTACK_COMMAND\]) (" + scalar + r")")
    dispatch = re.compile(r"\[((?:DIRECT )?DO (?:PROC )?BEHAVIOR)\] \[([^\]]+)\] (" + scalar + r")")
    groups = re.compile(r"\[BEHAVIOR\](.*?)(?:\[/BEHAVIOR\]|$)")
    rows, counts, same_slot = [], Counter(), set()
    unknown = {key for key, (_, row) in slots.items() if row[-1] == "未确认外部入口"}
    for path in sorted(pvf.by_path):
        if not path.endswith(".act"):
            continue
        raw = pvf.read(path)
        if b"[ATTACK_COMMAND]" not in raw and b"[ATTACK]" not in raw:
            continue
        text = " ".join(raw.decode("cp949", "replace").split())
        if not operation.search(text):
            continue
        blocks = groups.findall(text)
        # 行为内部的 TRIGGER 是改开关的指令，不能跨到下一个触发器当作查询条件。
        triggers = re.findall(r"\[TRIGGER\](.*?)\[/TRIGGER\]", groups.sub("", text))
        registrations = sorted({n for chain in owners(path, roots, refs) for n in chain[0][3]})
        for j, block in enumerate(blocks):
            for match in operation.finditer(block):
                verb, operand = match.groups()
                counts[verb] += 1
                numbers = list(map(int, re.findall(r"-?\d+", operand)))
                tail = block[match.end():].strip()
                timing = "34h" if verb == "[ATTACK_COMMAND]" else re.search(r"\[(NOW|END)\]", tail)[1]
                routes = []
                for k, trigger in enumerate(triggers):
                    for command in dispatch.finditer(trigger):
                        mode, actor, expr = command.groups()
                        if j not in map(int, re.findall(r"-?\d+", expr)):
                            continue
                        # 同一触发器可多次 WHICH。只取下令前最后一次选择之后的条件。
                        before = trigger[:command.start()]
                        selection = before[before.rfind("[WHICH]"):] if "[WHICH]" in before else ""
                        which = re.match(r"\[WHICH\] \[([^\]]+)\]", selection)
                        dst = (which[1] if which else "初始集合") if actor == "CHECKUP OBJECT" else actor
                        ids = sorted({int(i) for part in re.findall(r"\[IS INDEX\](.*?)\[/IS INDEX\]", selection)
                                      for i in re.findall(r"\d+", part)})
                        if timing == "END" or dst in ("ME", "初始集合"):
                            effect = "来源"
                        elif ids:
                            effect = "按编号选择"
                            assert not any((n, i) in unknown for n in ids for i in numbers), (path, ids, numbers)
                        elif dst == "LOAD TARGET":
                            # 只接受本包有唯一写入、同一目标号且明示登记号的保存链。
                            saved = re.search(r"\[LOAD TARGET\] (\d+)", selection)[1]
                            writers = [t for t in triggers if re.search(r"\[SAVE TARGET OBJECT\] "+saved+r"(?!\d)", t)]
                            assert len(writers) == 1 and "[WHICH] [MONSTER]" in writers[0]
                            ids = [int(re.search(r"\[IS INDEX\] (\d+) \[/IS INDEX\]", writers[0])[1])]
                            assert ids == [56117] and numbers == [0] and (56117, 0) not in unknown
                            effect = "已保存目标"
                        elif dst == "SUMMON MASTER":
                            assert not registrations and path.endswith("/berias/action/berias_shield100.act")
                            effect = "召唤者，未见来源登记"
                        else:
                            raise AssertionError((path, trigger, dst))
                        routes.append([k, mode, actor, dst, ids, expr, effect, trigger.strip()])
                for src, body in enumerate(blocks):
                    if re.search(r"\[CASTING\] \d+ " + str(j) + r"(?!\d)", body):
                        routes.append([src, "CASTING", "", "施放完成", [], "", "完成回调", body.strip()])
                result = sorted({r[6] for r in routes}) or ["未找到选择该组的指令"]
                if "来源" in result or "完成回调" in result:
                    same_slot.update((n, i, result[0]) for n in registrations for i in numbers if (n, i) in unknown)
                rows.append([path, pack(registrations), j, verb, operand, timing, "、".join(result), pack(routes)])
    assert counts == {"[SET ACTION] [ATTACK]": 480, "[ATTACK_COMMAND]": 28}
    assert same_slot == {(61348, 4, "完成回调")}, same_slot
    print("原包行为写入对象", Counter(row[6] for row in rows))
    return rows


def source_plan(pvf, slots):
    """对外部发令者选取登记的原文件。列出其余文件便于复核，不让同名文件冒充已挂载动作。"""
    roots, refs = source_map(pvf)
    sources = {}
    for _, row in slots.values():
        for path, *_ in json.loads(row[21]):
            sources[path] = list(owners(path, roots, refs))
    (WORK / "sources.json").write_text(pack(sources))
    for path, chains in sources.items():
        print(Path(path).name, [(Path(chain[0][0]).name, chain[0][3], chain[0][2]) for chain in chains][:5])
    return sources, recipient_audit(pvf, roots, refs, slots)


def plan(slots, sources):
    """按登记编号分别从动作初态进入，未挂载的 ACT 用编号零作孤立程序对照。"""
    cases = set()
    for (n, i), (_, row) in slots.items():
        if row[-1] != "ACT声明待触发":
            continue
        for _, label, _ in json.loads(row[19]):
            cases.add((n, label, None))
        for path, *_ in json.loads(row[21]):
            registered = [index for chain in sources[path] for index in chain[0][3]]
            for index in registered or [0]:
                cases.add((n, path, index))
    (WORK / "sources-plan.json").write_text(pack(sorted(cases)))
    print("独立发令源", len(cases))


def rust_probe(*names, **extra):
    """优先用调用者指定的同一份测试二进制，实际执行测试数须大于零。"""
    binary = os.getenv("DNF_MONSTER_AI_TEST_PROGRAM")
    command = [binary] if binary else ["cargo", "test", "--offline", "--locked", "-p", "dnf-game", "--lib", "--"]
    process = subprocess.run([*command, *names], cwd=ROOT/"crates/game",
                             env=dict(os.environ, **extra), text=True, stdout=subprocess.PIPE)
    print(process.stdout, flush=True)
    process.check_returncode()
    assert re.search(r"test result: ok\. [1-9]\d* passed", process.stdout)
    if "monster_slot_300" in names:
        # 旧的测试程序也可能命中部分同名筛选。必须跑齐列入表中的专项，不能据此复用新的结论。
        for case in ("overgrowth_update", "downed", "thief", "fire_lugaru", "thief_chase",
                     "huntress_scream", "huntress_jobs", "huntress_contact", "huntress_remote",
                     "proc_damage", "backstep_peer", "tispone_cast"):
            assert f"::monster_slot_300_{case} ... ok" in process.stdout, case


def run_probes():
    """重新装入四档根与实际动作表。本次输出另存，不修改之前的结果。"""
    WORK.mkdir(parents=True, exist_ok=True)
    registry.oracle()
    for f in ("trace.jsonl", "registry.jsonl", "commands.jsonl"):
        (WORK/f).unlink(missing_ok=True)
    rust_probe("--ignored", "monster_ai_registry", MONSTER_SLOT_TRACE=str(WORK/"trace.jsonl"),
               MONSTER_AI_REGISTRY=str(WORK/"registry.jsonl"), MONSTER_AI_ORACLE=str(registry.OUT/"oracle.json"))
    rust_probe("--ignored", "monster_slot_300_sources", MONSTER_AI_300=str(WORK))


def read_rows():
    """漏档、重复登记、旧模板及短输出都要中止生成。"""
    def load(path, key):
        """同一登记号在四个难度下的每一项只接受一次。"""
        with (WORK/path).open() as source:
            records = list(map(json.loads, source))
        result = {(r["id"], r[key]): r for r in records}
        assert len(result) == len(records) == 2624
        return result

    trace, roots = load("trace.jsonl", "rank"), load("registry.jsonl", "difficulty")
    assert trace.keys() == roots.keys()
    commands = list(map(json.loads, (WORK/"commands.jsonl").read_text().splitlines()))
    assert [(n, label) for n, label, _ in commands] == [(n, label) for n, label, _ in
                                                         json.loads((WORK/"sources-plan.json").read_text())]
    return trace, roots, commands


def requests(commands, sources):
    """区分发令、忙碌拒绝、未挂载对照、END 计划及状态 8 原槽。只留每种结果的首个样本。"""
    hits = defaultdict(dict)
    for n, label, rows in commands:
        for events, states in rows:
            for event, (state, arg, before) in zip(events, states, strict=True):
                slot, kind = event[:2]
                if kind == "END":
                    outcome = "结束时计划"
                elif label in sources and not sources[label]:
                    outcome = "未挂载对照"
                elif kind == "34" and before != 0:
                    outcome = "受体忙碌"
                elif state == 8 and arg == slot:
                    outcome = "状态8"
                else:
                    outcome = "未转入"
                hits[n, slot].setdefault((label, outcome), [label, outcome, event, [state, arg]])
    return {k:list(v.values()) for k, v in hits.items()}


def isolate(slots, cached=False):
    """读取每个登记号上一轮使用的第一处地图和放置。本轮清空房内其他怪物，重建实例并双向播放。"""
    from audit_monster_ai import replay
    from concurrent.futures import ThreadPoolExecutor
    cases = {}
    for (n, _), (_, row) in slots.items():
        case = json.loads(row[24])[0][0]
        assert case[3] == n
        cases.setdefault(n, case)
    assert len(cases) == 176

    def batch(i):
        """每个批次单独校验输入、控制权及结果数量。"""
        return replay(WORK/f"isolated{i}", list(cases.values())[i::2], cached,
                      MONSTER_ISOLATED="1", UNDERFOOT_PROBES="1", CHARNAK_REACTIONS="1")

    with ThreadPoolExecutor(2) as executor:
        records = [record for part in executor.map(batch, range(2)) for record in part]
    assert len(records) == len(cases)
    assert all("error" not in r for r in records)
    return {r["case"][3]: r for r in records}


def script_graph(trace, roots, n, rank):
    """建立可达上界。保留两棵树的全部声明返回，普通状态和换入文件都作为可能来源，闭包只沿本体发令推进。"""
    row = trace[n, rank]
    if not row["tag"]:
        return {}
    result = {}
    for branch, root in (("tree", 2), ("event", 0)):
        path = roots[n, rank]["roots"][root]
        for i, tests in row[branch]:
            assert i in path["returns"]
            if i >= 0:
                result.setdefault(i, [path["path"], i])
    predecessors = []
    for label, groups in row["edges"].items():
        for edge in groups:
            command = edge["command"]
            if not command.startswith(("AttackAction(", "Message(Attack(")):
                continue
            selector = re.findall(r"Which\(([^)]*)\)",edge["steps"])
            if not (command.endswith(", true)") or edge["selector"]=="Me" or
                    edge["selector"]=="Checked" and (not selector or selector[-1]=="Me")):
                continue
            indices = list(map(int, re.findall(r"-?\d+",command)))
            if "Range(" in command:
                indices = range(min(indices),max(indices)+1)
            for slot in indices:
                predecessors.append((label,slot))
    changed = True
    while changed:
        changed = False
        for label, slot in predecessors:
            source = re.fullmatch(r"攻击(\d+)", label)
            if source and int(source[1]) not in result:
                continue
            if slot not in result:
                result[slot] = [*(result[int(source[1])] if source else [label]),slot]
                changed = True
    return result


def compare_original(slots, trace, roots, source):
    """核对同一原槽的路径、边界、四档使能和触发器，缺少任意一项时禁止采用上轮结论。"""
    from audit_monster_ai_slots import commands, replacements, original_blocks, script_roots
    from version_manifest import load_sources
    for file, sha in [
        (ROOT/"raw-exe/DNF.exe", "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"),
        (load_sources()["client"]/"Script.pvf", "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230"),
    ]:
        with file.open("rb") as fh:
            assert hashlib.file_digest(fh,"sha256").hexdigest() == sha, file
    local=Archive.open(ROOT/"dnf-client/Script.pvf")
    ids={n for n,_ in slots}
    sheet={int(row[0]):row for row in table(DOC/"monster-ai-registry.tsv")}
    for n in ids:
        path=sheet[n][2]
        assert source.read(path)==local.read(path),path
    blocks=original_blocks(source,sheet,slots)
    native = verify_native(trace, slots)
    script = verify_script(trace, slots, source)
    external = commands(source,slots)
    assert len(native) == 120 and len(script) == 180 and not native.keys() & script.keys()
    graphs = {(n,d):script_graph(trace,roots,n,d) for n in {n for n,_ in script} for d in range(4)}
    for key, (_, row) in slots.items():
        n, i = key
        skills = [next(s for s in trace[n,d]["skills"] if s["slot"] == i) for d in range(4)]
        assert (skills[0]["act"] or skills[0]["body"]) == row[8], key
        assert "".join(str(int(s["enabled"])) for s in skills) == row[9], key
        assert blocks[key] == json.loads(row[11]), key
        assert pack(script_roots(roots,n)) == row[12], key
        assert pack(paths(trace,roots,n,i)) == row[17], key
        assert actions(trace,n,i)[0] == json.loads(row[19]), key
        assert external[key] == json.loads(row[21]), key
        assert pack(replacements(trace,n,i)) == row[13], key
        if row[-1] == "未确认外部入口":
            assert all(i not in graphs[n,d] for d in range(4)) and not external[key]
        if key in script:
            assert all(roots[n,d]["path"] == row[4] for d in range(4))
    print("原生槽",len(native),"边界、概率用例",tuple(map(sum,zip(*native.values()))),"脚本槽",len(script), flush=True)
    return native, script, graphs


def native_route(n, i):
    """逐个派生入口复核，原生状态、显式请求和对普通候选的改写分开记录。"""
    if n in (12,908):
        return "83EE94、83EF24 改动原槽 2。未见同样写入 1"
    if n == 17:
        return "843800→843CA4→8438EE→843958 从倒地离开时朝向目标，84470C→842CF0 生成十二组 30070。见 get_up.rs"
    if n in (23,24,25,63,60005):
        return "关闭行使用待机主体。未证实有独立请求 8(1)"
    if n == 50:
        return "5F0CD0 空回调。1Dh/0Fh→8020E0→8017D0 安装 ETC 0 与第二份 ATK，未找到 800A00 调用者"
    if n == 72:
        return "7FD270、7FD330 调整目标、好战性、发动率，未开启本行。见 palace-of-lord.md"
    if n == 251:
        return "82E4C0 非 STUCK 且抽取小于 7%，8310A9 控制端等待→8310ED 原槽 7 墨汁"
    if n in (253,60100):
        return "8303B0 生命不超过 30% 时取首个可见教徒→82E8C0 切同队目标→830BF0→82FF50 命中可抓取者→82F1AD 状态 9→82F44E，离场 830B80 恢复"
    if n in (422,55027):
        return "7F1776 提交状态 6，未证实请求 8(4)"
    if n in (500,501):
        return "81B000→81A010 未扎根、有目标且横距大于 280 时后续仍查概率" if (n,i) in ((500,2),(501,1)) else "81A730 扎根与恢复没有开启此行。见 spine-jungle.md"
    if n in (601,602,603,610,50098,55017,55019,55020,60007,60008,60009,60112,60113,60115):
        return "下级精灵 82C350、82C4B0、82C640 遍历 +2610 设置 +2BC8 冷却，未证实为开启本槽的写入"
    if n == 711:
        return "812B4D 窗口超过 D11 且累计受伤大于 D12→812BA5、812BAF 控制端请求。见 knights.rs"
    if n in (750,751,752):
        return "7FF841→7FF92B 进入状态 17→7FFBAD 生成 30301，未见开启原槽 1"
    if n == 902:
        return "505A30 仅第三列 1%，须有满足范围和阵营的 221h 对象"
    if n in (1006,1094):
        if i==2:
            return ("7DAD50→7DADD9 检查前状态 18 与 +300A。" if n==1006 else "")+"7D8A10→7D8C14 消费 8(2)，4CB76E 独立状态 7 未证实是入口"
        return "骷髅 7D8A10 的跳跃分支只查 8(2)。本行另见 monster-dispatch.md"
    if n in (1022,55018,60006,60103):
        return "82A4A0 计时请求原槽 3。82C1F0 设置冷却，未确认 8(2) 请求"
    if n in (1052,61427):
        return ("870A00→870A76 关闭时从 D2..D5 取首个严格跌破的生命阈值，消费该项" if i==2 else
                "872A45 首次生命严格低于一半") + "→写 +2610 使能→50B660→退出 8 时 870F5D…870FBF 撤回"
    if n in (1069,50084,50505,50092,50506):
        if i!=2:
            return "8794FF 保留动作消费，未见开启 5" if i==5 else "87AA30→87A5E0 原槽 1 的语音分支，未见开启 1"
        if n in (50092,50506):
            return "879E60→87C910→87B9E0 状态 0，超过 D1+随机余数，抽取小于 D2 且有目标→501050 模式 25→408580 小于 50→87BA71 控制端 8(2)→87AA30→87A5E0。" + ("有 [hold attack]，按命中进入 14/15" if n==50092 else "无 [hold attack]，只验动作")
        return "879E60→87B9E0→87BCC0 要求随机值小于 D2，本行 D2=0。879F30→507FA0 可消费指定的抓取"
    if n in (1071,50087):
        return ("50DEF7→50E00E→87C240 状态 0 且横向速度绝对值大于 5，严格超过 3000ms→控制端 05→87A680→87A857 后退" if i==4
                else "87C240 请求 4，87ABD0 开放反击表首行 2，87C5E0 另查 5。未确认本行独立入口")
    if n in (1072,55012):
        return "87D9A3 请求 6。未见请求 5，D2=0"
    if n in (1075,1076):
        return "8754E0→875B60→875CAD 倒地目标、横距小于 50、纵距小于 10、抽取小于 D0→875CFB、875D05 由控制端提交→874FF0→87517E"
    if n in (1077,1078,1096):
        return ("878022→876A50→877730 原生动作消费者，未见独立选择 1" if n==1077 else
                "与 1077 仅共享部分方法，未确认 1077 的阶段门在本派生类打开此行。核对本行 +194、+238 和 +6AC")
    if n in (1079,1101):
        return "声明抓取可由 507FA0 消费，未确认原槽 1 使能或独立提交"
    if n == 1081:
        return {3:"冲刺参数不能证明 8(3) 入口",5:"7E9780 飞射物含 STUCK、未反应、状态 0 且抽取小于 D4 直接申请 5。7E9110 另在低于 1/3 时开启 4、5",6:"7E9110 窗口大于 D5、伤害大于 D3 的独立反应"}[i]
    if n in (1087,55016):
        return "7E0380→7E0403 队友处于存活的倒地状态 17，延时至少 3000ms 后由控制端救援。见 crime_buffalo.rs"
    if n==1091:
        return {0:"505A30 第三列 10%，须有合格敌对 221h 对象",4:"62F25D 尖叫→7F5770 开 3→7F7490 非 STUCK 命中合格角色→17→7F67B8 记录职业→18 退出开 +303D→7F7374 职业非负，当前时钟大于 +3048 且不超过 +3044→7F740B→退出 4 时 7F8D11 按职业创建 20019、21002、60002、23008 或写回生命。38 级目标横距 50，尖叫后实测 8440ms 进入 4。参见 monster-ai-300.md"}.get(i,"7F7650 的 +304C 分支请求 3，未确认本行独立入口")
    if n==5003:
        return "860133 对跳跃目标的专门反应。见 jungle-lugaru.md"
    if n in (10000,60111):
        return "冰虎原行关闭。未证实关联召唤者会指令本体使用原槽 2"
    if n==50001:
        return "837D70 派生更新尚未确认请求 8(1)"
    if n in (50069,50507):
        return ("未见原槽 1 启用或独立提交" if i==1 else "8287F0 状态 0，根据范围内可驱散增益或 CNGhost 改写 2、3。见 underfoot.rs")
    if n==50071:
        return "840200 横距达到 D9 且伤害达到 D10→840385。见 get_up.rs"
    if n==50086:
        return {1:"86CEAD 起身抽取概率为零",2:"未见原槽 2 开启",3:"86CEAD 起身抽取概率为零",
                6:"飞射物或 86CAB0 累计伤害大于 15%，距上次受击大于 3 秒清除",
                7:"86CD90 近身受击置位→86C050 有存活的 1014 且抽取小于近身门→86C3C0 第 7 帧跳向驯兽师",
                8:"驯兽师 1014 发令→场景首个存活同队沙凡特→控制端 8(8)→86C3C0 跳向驯兽师→着地帧 10 转原槽 6"}[i]
    if n==50095:
        return "81D520 飞射物含 STUCK，100% 且超过冷却→81D5C0，区分空中变体。见 jungle-hunter.md"
    if n==50096:
        return "505A30 第三列 1%。7EAAB0→7EA880→7EA7D0 另有半血以下向 799 移动的分支"
    if n==55009:
        return "未确认独立提交 1" if i==1 else "867748 主目标倒地后仍需通过普通候选。另放站立角色实测 3001ms 提交 8(2)"
    if n==60010:
        return "7D4FE0 在状态 0 或 9 查来源、到期→7D4710 死亡。没有证明到期提交 8(0)"
    if n==60011:
        return "7C9820→7C9620→7C95B0 倒计时后状态 17 爆炸。未见依赖普通槽 0"
    if n==60030:
        return "860450 写冷却，未证实打开槽 0"
    raise AssertionError((n,i))


def act_route(n,i):
    """补足单条跳转看不到的启动门、消息顺序与前一槽条件。"""
    if n==56113:
        return "comein_attackside.act 未挂载，原文 CHCKUP 对照无发令。7AD0C0 入场不能计作 8(6)"
    if n==56412:
        return f"无主体处理动作在受击事件检查召唤者 HP≤{70 if i==3 else 35}%，LIMIT 1 开触发器 {i-1}，再向自己发 34h。忙碌时不能覆盖前一招"
    if n==61116:
        return "四档普通树只返回 0。指定前置 1 后第 6 帧从 1、2 抽取 END，两向均另验 ANI 结束转 2"
    if 61129<=n<=61133:
        return {0:"61128 的 StoneMove 同帧先发 4 再发 0，第二次忙碌。_StoneMove 未挂载" + ("。Command 另可派发 0，但还需 61128 进入 2" if n==61129 else ""),
                1:"依赖前置 0 与角色 Z≤100、距离≤90。受体 0 的启动限制仍然存在",
                4:"61128 的 StoneMove 第 1 帧，检查组按编号同时下发，第一条为 4"}[i]
    if n in (61147,61149):
        return "换入文件先激活初始关闭的触发器，AttackSuccess 命中同编号者后自身请求 3"
    if (n,i)==(61456,22):
        return "16 写触发器 3，原文件仅有 0..2，未发出 22。23 第 0 帧计时 16000ms 后可发 22，仍依赖 21→23"
    if n==61528:
        return "进入当下目标 Z≥50 选 3。进入后再升至 130 可选 2，达到 170 同一轮依次请求 2 和 1。单条申请不保证播放整段"
    if n in (61001,61002):
        return "前置 8 第 2 帧本体 Z≥200 才能申请 9"
    if n==61128:
        return "前置 4 的计时与触发器共同控制，单测由 4 进入 14"
    return "沿本行 ACT 筛选、触发器与有序行为测试，发令源由本体动作路径或外部登记链给出"


def condition(key,row,skill,results,seen):
    """用不同的证据层级描述命令、控制端提交和自然观察，未知条件不推断为关闭设计。"""
    n,i=key
    if row[-1] in {"未确认外部入口","返回路径受限","ACT声明待触发"}:
        if row[-1]=="未确认外部入口":
            if key == (61348, 4):
                return "当前动作跳过施放完成组", "1 第零帧 CASTING 1000 1。AE7AB2→AE7AB8→AE7ABA 当前 ACT 相等时跳至 AE7ADD，跳过行为 1 的 NOW 4。两向自行选 1 并结束读条，未进 4。指定 4 才测得 8086"
            return "四档本体闭包外","四档本体树及 ACT 传递未达，编号筛选未命中。"+(row[26] if row[26]!="-" else "")
        if row[-1]=="返回路径受限":
            if "+22B4" in row[26]:
                return "普通动作不写技能号","53C3CE→53C79F 变量 39→546354 读取 +22B4，4C1523 初始化为 −1。普通 8 的 +20DC 不写技能号。"
            return "同轮条件互斥",row[26]
        assert row[-1]=="ACT声明待触发"
        values={r[1] for r in results}
        if "状态8" in values:
            status="隔离发令进入状态8"
        elif key==(61116,2) and "结束时计划" in values:
            status="指定前置后实际转入"
        elif "受体忙碌" in values:
            status="已发令但受体忙碌"
        else:
            assert key==(56113,6) and not results
            status="未挂载且无发令"
        return status,act_route(n,i)
    route=native_route(n,i)
    odds,ranges,_=skill["kind"]
    if key in seen:
        status="隔离房间自行进入"
    elif key in {(1091,4),(1052,2),(1052,3),(61427,2),(61427,3),(1071,4),(50087,4),(1075,1),(1076,1),(55009,2),(50092,2),(50506,2)}:
        status="专项场景自行进入"
    elif not skill["enabled"]:
        status="初始关闭"
    elif not any(odds):
        status="普通三列全零"
    elif not any(any(r) for r in ranges):
        status="普通范围全零"
    elif not any(odds[:2]):
        status="普通仅第三列"
    else:
        status="普通未观测"
    return status,route


def build_report(slots,source,sources,rooms):
    """一行一个原槽。双向指定播放和未指定槽的首个样本分别记录。"""
    from audit_monster_ai_slots import observations
    trace,roots,commands=read_rows()
    hits=requests(commands,sources)
    native,script,graphs=compare_original(slots,trace,roots,source)
    seen,forced=observations(rooms.values())
    stats=Counter()
    rows=[]
    for key,(line,row) in slots.items():
        n,i=key
        t=trace[n,0]
        s=next(k for k in t["skills"] if k["slot"]==i)
        record=next(k for k in rooms[n]["slots"] if k["slot"]==i)
        assert record["body"]==s["body"] and len(forced[key])==1,key
        results=hits.get(key,[])
        mode,note=condition(key,row,s,results,seen)
        stats[mode]+=1
        graph=[graphs[n,r].get(i) for r in range(4)] if key in script else []
        controls={label:[e for e in t["edges"][label] if e["command"].startswith(("Trigger(","Variable("))]
                  for _,label,_ in json.loads(row[19])}
        external={path:sources[path] for path,*_ in json.loads(row[21])}
        plays=record["plays"]
        assert len(plays)==2 and all(p["ms"]>=0 for p in plays),key
        if n==56412:
            assert mode=="隔离发令进入状态8" and all(v[2][4]=="Damage" for v in results),key
            if i==4:
                assert any(v[1]=="受体忙碌" for v in results),key
        for play,output in zip(plays,forced[key][0][1],strict=True):
            output["objects"]=sorted({obj[0] for obj in play["objects"]})
            if i not in play["states"]:
                # 进入帧先转 1 或立即生成 8603 并销毁，更新后的采样已经看不到前态。
                assert 61129<=n<=61133 and play["ms"]==0 and play["exited"],key
                assert (i==0 and play["states"]==[1]) or (i==1 and 8603 in output["objects"]),key
            if not play["exited"]:
                assert record["looping"],key
        rows.append([n,row[1],i,line,"脚本" if key in script else "原生",mode,note,*row[4:10],
                     pack({k:s[k] for k in ("kind","cool","friend","enemy","body")}),
                     pack(s["probe"]) if key in native else "-",pack(native.get(key)) if key in native else script[key],
                     row[10],row[11],row[12],row[13],row[17],pack(graph),row[19],pack(controls),row[21],
                     pack(external),pack(results),pack(seen.get(key)),pack(record["looping"]),pack(forced[key][0]),row[25]])
    print("本轮分项",stats,flush=True)
    return rows


HEADER="编号 名称 原槽 899表行号 来源 验证范围 判定与证据 MOB RTTI 虚表 回调 ACT或ANI 四档使能 目标及原行参数 原程序边界输入输出 范围与概率次数或原表长度 反击与无色 入口声明 四档根 换入或开关 返回路径 四档本体可能路径 自身发令 关联触发器 其他ACT发令 外部登记和行号 发令与受体 非指定槽首例 主体循环 左右指定播放 同文件引用".split()


def render(rows):
    """用固定列和顺序输出，失败不截断上次已经生成的表。"""
    from io import StringIO
    assert len(rows)==len({(v[0],v[2]) for v in rows})==300
    assert all(len(r)==len(HEADER) for r in rows)
    data=StringIO()
    out=csv.writer(data,delimiter="\t",lineterminator="\n")
    out.writerows([HEADER,*rows])
    return data.getvalue()


def main():
    """默认重新执行原程序、Rust 选槽、独立发令与双向回放。缓存仅用于分析已采集的样本。"""
    import argparse
    args=argparse.ArgumentParser(description=__doc__)
    args.add_argument("--cached",action="store_true",help="复用本次 Rust 记录，仍检查原始文件并运行 EXE 判界")
    args.add_argument("--check",action="store_true",help="与已保存的逐槽表比较")
    opt=args.parse_args()
    WORK.mkdir(parents=True,exist_ok=True)
    slots=remaining()
    source=registry.original_monster_archive()
    sources, recipients = source_plan(source,slots)
    plan(slots,sources)
    if not opt.cached:
        run_probes()
        rust_probe("monster_slot_300","noirpera_overgrowth","native_behavior_hold","--nocapture")
    rows=build_report(slots,source,sources,isolate(slots,opt.cached))
    data=render(rows)
    from io import StringIO
    recipient_table = StringIO()
    writer = csv.writer(recipient_table, delimiter="\t", lineterminator="\n")
    writer.writerow("ACT 登记号 行为组 指令 原槽参数 时机 写入对象 触发器和选择".split())
    writer.writerows(recipients)
    if opt.check:
        assert RECIPIENTS.read_text() == recipient_table.getvalue(), "ACT 写入对象发生变化"
        assert REPORT.read_text()==data, "逐槽结果发生变化"
    else:
        RECIPIENTS.write_text(recipient_table.getvalue())
        REPORT.write_text(data)
    print(REPORT)


if __name__=="__main__":
    main()
