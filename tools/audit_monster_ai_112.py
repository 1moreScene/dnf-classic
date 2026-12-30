"""以原版输入重新追踪 112 个脚本槽，同时复查上轮的全部原生槽。"""
import argparse
import csv
import hashlib
import io
import json
import posixpath
import re
import struct
from collections import Counter, defaultdict
from functools import cache

import audit_monster_ai_300 as audit
from audit_monster_ai_300 import ROOT, DOC, pack, table, registry
from monster_reaction_evidence import Constructors
from test_monster_slot_evidence import dispatch
from test_fortress_ai import request_machine, submitted

OUT = ROOT / "artifacts/monster-ai-112"
REPORT = DOC / "monster-ai-112.tsv"
SITES = DOC / "monster-ai-112-calls.tsv"


def population():
    """从上轮已有表冻结原始编号与槽号，包括已经观察到的原生对照。"""
    assert hashlib.sha256(audit.REPORT.read_bytes()).hexdigest() == "216193242c20b5c421fb6610332ef7cd2681d89c8954e8c74e3084ede69bb552"
    rows = {(int(r[0]),int(r[2])):(i,r) for i,r in enumerate(table(audit.REPORT),2)
            if r[4] == "原生" or r[5] == "四档本体闭包外"}
    assert Counter(r[4] for _,r in rows.values()) == {"原生":120,"脚本":112}
    return rows


def samples(cached):
    """用独立目录重建四难度和指定回放。前一轮记录不作为本轮的实测结果。"""
    audit.WORK = OUT
    OUT.mkdir(parents=True, exist_ok=True)
    source = registry.original_monster_archive()
    slots = audit.remaining()
    sources, recipients = audit.source_plan(source, slots)
    assert recipients == [[r[0],r[1],int(r[2]),*r[3:]] for r in table(audit.RECIPIENTS)]
    audit.plan(slots, sources)
    if not cached:
        audit.run_probes()
        audit.rust_probe("monster_slot_300", "underfoot_marve", "summoner_contract", "monster_slot_piper",
                         "noirpera_ador_counter_peer", "--nocapture")
        audit.rust_probe("monster_slot_112", "--nocapture")
    rooms = audit.isolate(slots, cached)
    rows = audit.build_report(slots,source,sources,rooms)
    return source, audit.read_rows()[:2], {(r[0],r[2]):r for r in rows}


def raw_roots(pvf, roots, ids):
    """独立从原包递归读取所有导入和 return，保留不可满足分支，避免使用项目解释器反证自己。"""
    files = {}
    def visit(path, stack=()):
        """本包的导入以所在脚本为基准。缺文件、循环导入和动态返回均停止判定。"""
        if path in files:
            return files[path]
        assert path not in stack and path in pvf.by_path, (path, stack)
        body = re.sub(r"//[^\r\n]*", "", pvf.read(path).decode("cp949","replace").lower().replace("\\","/"))
        imports = re.findall(r"\[import ai\]\s*`([^`]+)`", body)
        results = re.findall(r"\[return\]\s*(-?\d+)\b", body)
        assert len(imports)==body.count("[import ai]") and len(results)==body.count("[return]"), path
        returns = set(map(int,results))
        dependencies = {path}
        for link in imports:
            child = posixpath.normpath(posixpath.join(posixpath.dirname(path), link))
            values, names = visit(child, (*stack, path))
            returns.update(values)
            dependencies.update(names)
        files[path] = returns, dependencies
        return files[path]

    data = {}
    for n in sorted(ids):
        ranks = defaultdict(list)
        for rank in range(4):
            for role in (0,2):
                root = roots[n,rank]["roots"][role]
                assert not root["missing"]
                path = root["path"]
                values, paths = visit(path)
                assert sorted(values) == sorted(root["returns"]), (n,rank,role,values,root["returns"])
                ranks[role,path,tuple(sorted(values)),tuple(sorted(paths))].append(rank)
        data[n] = [[rank,*key] for key,rank in ranks.items()]
    print("原包事件、周期及导入文件",len(files),"登记号",len(data))
    return data


def raw_routes(pvf, slots, raw):
    """逐组查调用来源，在不裁掉触发条件的情况下枚举可能写给该编号的全部即时、结束和消息参数。"""
    targets = defaultdict(lambda:defaultdict(list))
    for line, row in enumerate(table(audit.RECIPIENTS),2):
        path, owners, group, verb, operand, timing, effect, links = row
        numbers = list(map(int,re.findall(r"-?\d+",operand)))
        if operand.startswith("[RANDOM]"):
            numbers = list(range(min(numbers),max(numbers)+1))
        for trigger, op, actor, which, selected, expr, destination, body in json.loads(links):
            if destination in ("来源", "完成回调"):
                consumers = json.loads(owners) if path.startswith("monster/") else []
            elif destination in ("按编号选择","已保存目标"):
                consumers = selected
            else:
                assert destination == "召唤者，未见来源登记" and owners == "[]"
                continue
            for n in set(consumers):
                if n in raw:
                    for slot in numbers:
                        if line not in targets[n][slot]:
                            targets[n][slot].append(line)
    for (n,i), (_,r) in slots.items():
        if n not in raw:
            continue
        assert all(i not in values for _,_,_,values,_ in raw[n]),(n,i)
        assert i not in targets[n],(n,i,targets[n][i])
        assert all(r[col]=="[]" for col in (16,17,19,20,22,24)), (n,i)
        assert json.loads(r[21])==[None]*4
        assert pvf.read(r[11])
    return targets


def image_calls(machine):
    """从完整映像反查相对分支，额外检查直接函数指针和发送 34h 的双参数指令。"""
    from exe_disasm import load_pe
    raw, base, sections, _ = load_pe(ROOT/"raw-exe/DNF.exe")
    # 各节按 RVA 换算地址，直接引用和相对分支分别统计，避免只搜到虚表中的函数体。
    for address, expected in {
        0x7AC3F0: [], 0x7ABBC0: [], 0x7ACB10: [], 0x7AB880: [], 0x800A00: [],
        0x7AC510: [0xDF4A60], 0x7EAA10: [0xE620D0],
        0x86C660: [0xE426C8], 0x86CFF0: [0xE42DC0],
    }.items():
        needle = re.escape(struct.pack("<I", address))
        found = [base + rva + m.start() for _, _, rva, size, offset in sections if size
                 for m in re.finditer(needle, raw[offset:offset+size])]
        assert found == expected, (address, found)
    branches = defaultdict(list)
    writers = []
    for name, _, rva, size, offset in sections:
        block = raw[offset:offset+size]
        if name.rstrip(b"\x00") != b".text":
            continue
        for ins in re.finditer(rb"[\xe8\xe9]",block):
            pos = ins.start()
            if pos+5 > len(block):
                continue
            pc = base+rva+pos
            target = pc+5+struct.unpack_from("<i",block,pos+1)[0]
            if target in (0x7AC3F0,0x7ABBC0,0x7ACB10,0x7AB880,0x800A00,0x86C660,0x86CFF0):
                branches[target].append(pc)
        writers += [base+rva+m.start()+2 for m in re.finditer(rb"\x6a\x02\x6a\x34",block)]
    assert branches[0x7AC3F0] == [0x7ACA1E,0x7ACB6F,0x7ACBE6,0x7ACC5B,0x7ACCD3,0x7ACDC7,0x7AD2B0,0x7AD466], branches
    assert branches[0x7ABBC0]==[0x7AC45B] and branches[0x7AB880]==[0xAEDE43]
    assert not branches[0x7ACB10] and not branches[0x800A00]
    assert not branches[0x86C660] and not branches[0x86CFF0]
    assert writers==[0x4D04A7,0x7AB89D,0x7AC170,0xAEDBE8,0xAEDCC0,0xAEDE84,0xAEDF35], writers
    # 每个调用点分别回溯取值函数。7ACB10 只有调用指令，暂未证明其有外部调用者。
    inputs = {
        0x7AC9F0:0x546140,0x7ACB37:0x545F40,0x7ACBC0:0x546030,0x7ACC23:0x545E30,
        0x7ACC9B:0x5462A0,0x7ACD8B:0x545BC0,0x7AD27A:0x546180,0x7AD430:0x545FC0,
    }
    for a,target in inputs.items():
        if a == 0x7AD430:
            assert bytes(machine.cpu.mem_read(a-7,7)) == bytes.fromhex("33ff85c9740a57")
        else:
            assert bytes(machine.cpu.mem_read(a-2,2)) == bytes((0x6A, 2 if a==0x7AC9F0 else 0))
        assert machine.code(a)[0] == (a,"call",hex(target)), machine.code(a)[0]
    print("7AC3F0 的直接调用点",*[f"{a:X}" for a in branches[0x7AC3F0]])
    return branches


def run_admission(n, count, excluded, sources):
    """真实 7AC3F0 先以树中所有不同返回值为输入，再用指定原槽做正反对照，复核提交和同次锁存。"""
    machine = request_machine(count)
    emitted = {}
    trials = 0
    for i in sorted(set(sources) | excluded | {-1,count}):
        machine.write(machine.obj+0x300C,0)
        machine.log.clear()
        result = machine.call(0x7AC3F0,machine.obj,i) & 255
        expected = (8,i) if 0<=i<count else None
        assert bool(result)==bool(expected) and submitted(machine)==expected,(n,i,result)
        trials += 1
        if i in sources and expected:
            emitted[i] = expected[1]
        if i in excluded:
            machine.log.clear()
            assert not machine.call(0x7AC3F0,machine.obj,i)&255 and submitted(machine) is None
            trials += 1
    assert not excluded.intersection(emitted.values())
    return sorted(emitted.values()),trials


def class_sites(machine, tables):
    """沿当前虚表中怪物方法和直接调用记录候选点。跳表只扩展邻近目标，保留地址供复查。"""
    @cache
    def block(start):
        """沿基本块保留条件的两支。到寄存器间接跳转停止，不能据此排除外部指令。"""
        reached = {}
        todo = [start]
        while todo:
            pc = todo.pop()
            if pc in reached or not 0x401000 <= pc < 0xC50000:
                continue
            buf = bytes(machine.cpu.mem_read(pc, 0x2800))
            for x, _, op, arg in machine.decoder.disasm_lite(buf, pc):
                if x in reached or op == "int3":
                    break
                reached[x] = (x, op, arg)
                if op.startswith("j"):
                    if arg.startswith("0x"):
                        todo.append(int(arg, 16))
                    elif jump := re.search(r"\*4 \+ (0x[0-9a-f]+)\]", arg):
                        for i in range(110):
                            dest = machine.read(int(jump[1], 16) + i * 4)
                            if abs(dest - x) >= 0x4000:
                                break
                            todo.append(dest)
                if op in ("jmp", "ret", "retf", "ud2"):
                    break
        return sorted(reached.values())

    match = re.compile(r"\+ 0x(2610|2a0|2a4|6ac|62c|2bc8|5fc|618|6ec|704)\]|"
                       r"^0x(50b660|505800|50ef20|4fc5b0|4fd040|7ac3f0|7abbc0|501050)$")
    result = []
    for vt, (name, owners) in sorted(tables.items()):
        todo = []
        for k in range(0, 0x7A0, 4):
            fn = machine.read(vt+k)
            if not 0x401000 <= fn < 0xC50000:
                break
            if 0x7AAC00 <= fn < 0x880000:
                todo.append((fn, f"+{k:X}"))
        seen = set()
        for fn, via in todo:
            if fn in seen:
                continue
            seen.add(fn)
            code = block(fn)
            for i, (x, op, arg) in enumerate(code):
                if op == "call" and arg.startswith("0x"):
                    dest = int(arg, 16)
                    if 0x7AAC00 <= dest < 0x880000 and dest not in seen:
                        todo.append((dest, f"{via}→{fn:X}"))
                if not match.search(arg) or x < 0x7AAC00:
                    continue
                # 相邻立即数仅辅助定位，须另核对分支和寄存器，不能用来直接认定槽号。
                before = [f"{a:X} {b} {c}" for a,b,c in code[max(i-18,0):i]
                          if b == "push" or (b == "mov" and re.search(r", (?:0x[0-9a-f]+|\d+)$", c))]
                result.append([name, f"{vt:X}", pack(owners), f"{via}→{fn:X}",
                               f"{x:X}", f"{op} {arg}", pack(before)])
    return result


def factories(machine, keys):
    """逐编号执行原工厂分派，校验上次记录中的虚表和回调，补收目的地、伤害和模式切换入口。"""
    tables = {}
    callbacks = {}
    for (n, _), (_, row) in keys.items():
        if n in callbacks:
            continue
        name, ctor, vt, *_ = dispatch(machine, n)
        assert (name, vt.upper()) == (row[8], row[9]), (n, name, vt)
        address = int(vt, 16)
        offsets = {int(k,16):int(v,16) for k,v in re.findall(r"\+([0-9A-F]+)=([0-9A-F]+)", row[10])}
        assert offsets and all(machine.read(address+k)==v for k,v in offsets.items())
        assert machine.read(address+0x5FC) == (0x7EAA10 if n==50096 else 0x501570), n
        extra = (4,0x164,0x5FC,0x610,0x614,0x618,0x648,0x6B8)
        callbacks[n] = [ctor.upper(), " ".join(f"+{k:X}={machine.read(address+k):X}"
                                               for k in sorted(set(offsets).union(extra)))]
        tables.setdefault(address, (name, []))[1].append(n)
        if row[4]=="脚本":
            assert name=="CNAIMonster" and address==0xDF48A4
    return callbacks, class_sites(machine, tables)


def type_references(machine, keys):
    """从原版 MSVC 类层次反查怪物本类及所有 IRDMonster 以下父类的代码引用。"""
    from exe_disasm import load_pe
    data, base, sections, _ = load_pe(ROOT / "raw-exe/DNF.exe")
    _, _, rva, size, offset = next(s for s in sections if s[0].startswith(b".text"))
    code = data[offset:offset + size]

    @cache
    def addresses(value):
        """列出小端四字节常量所在位置，含非指令边界的重合，交给后续逐项判断。"""
        needle = re.escape(struct.pack("<I", value))
        return [f"{base + rva + m.start():X}" for m in re.finditer(needle, code)]

    result = {}
    for (n, _), (_, row) in keys.items():
        if n in result:
            continue
        vt = int(row[9], 16)
        tree = machine.read(machine.read(vt-4)+16)
        array = machine.read(tree+12)
        names = {}
        for i in range(machine.read(tree+8)):
            desc = machine.read(machine.read(array+4*i))
            name = bytes(machine.cpu.mem_read(desc+8, 96)).split(b"\0")[0].decode()[4:-2]
            if name == "IRDMonster":
                break
            names[name] = [f"{desc:X}", addresses(desc)]
        assert next(iter(names)) == row[8], n
        if n in (23,24,25,50,422,55027,750,751,752,1077,1078,1096,60030):
            assert all(not refs for name, (_,refs) in names.items() if name!="CNGoblinGoblin")
            assert len(addresses(vt))==2
        if n in (23,24,25):
            assert names["CNGoblinGoblin"][1]==["5E447B","84BB40","84C088","852330","8524B8"]
        result[n] = pack([addresses(vt), names])
    return result


def native_result(n, i, row):
    """按真实的选招来源分栏。保留原槽判定、动作消费者和场景可达性之间的差异。"""
    old = row[6]
    if n == 5003:
        old = ("85FF70 模式 4，有目标，第一次抽取未进 50% 治疗。860044 控制席、状态 0、目标有 11h，"
               "Z>60、横距<100、目标状态 6/7。+2620 为零时第二次余数小于 30，否则小于 15。86011A→860133 申请 8(4)")
    elif n == 711:
        old += "。D11=5000ms，D12=6000"
    elif n == 1081 and i == 5:
        old += "。D4=25，生命阶段按 2/3、1/2、1/3 顺序推进"
    elif n == 1081 and i == 6:
        old += "。D5=2500ms，D3=10000。7E93D2 提交 8(6)"
    elif n == 50071:
        old += "。D9=220，D10=1000"
    elif n == 50507 and i in (2,3):
        old = ("8287F0 由控制席在状态 0 查询" + ("敌方可驱散增益" if i==2 else "包含本体的 CNGhost 范围")
               + f"→写 +2610 原槽 {i}，保留原冷却→50B660→505800。见 underfoot.md")
    if row[5] in ("隔离房间自行进入", "专项场景自行进入"):
        if n == 55009:
            old += "。另查 866080→867A08→867A52→867A6B，追摔要求随机余数小于 +3038，写入的也是 2"
        return "已选中", old
    if n == 50096:
        return "补接并选中", ("满血可按 505A30 第三列 1% 选取。另有 7EAAB0→7EA880，严格低于半血，"
                             "控制席取首个可见 799→17(x,y)→7EA85A→501050→25。50195D→5086C0→509027，"
                             "接令原点与目的地两轴差均不超过 10→7EAA10→7EAA66 提交 8(3)→501570 回 13。"
                             "61CCE5 接触消费暗花，见 underfoot.md")
    if n == 610 and i == 2:
        return "已选中", ("825080→501AA0→7E52C0→827940 收 0Dh，模式 20。500ms 后 0Fh 要求狂暴值为零且非首领、精英。"
                       "先转 7，关闭 0/1 开 2，501050→25 离开 7 时 8278A0 重开 0。50B660 原槽 2 的四侧各 50，"
                       "第一列 100%，仍与 0 竞争。进入 82BA60，爆炸另见 noirpera-ador.md")
    if n == 902:
        return "已选中", (f"83B980→83BB17/83BB60 按 M{i+11} 检查召唤技能 46 等级达到 {10 if i==4 else 15}。"
                       "50B660→505800→505A30 只对敌对 221h，水平 300、纵深 200，抽取值小于 100/10000。"
                       f"83C2E0→83BD40，控制端 Cast 第 3 帧产生属性 {1 if i==4 else 29} 光环，半径 250，持续 20000ms")
    if n == 1091 and i == 0:
        return "已选中", "7F7650→505800→505A30 仅第三列，敌对 221h、前向 120、纵深 30，抽取值小于 1000/10000。7F7796 的尖叫门只过滤 3。7F8BF0→7F7310"
    if (n,i) in {(17,5),(251,7),(253,2),(60100,2),(711,4),(1081,5),(1081,6),(1087,2),
                 (55016,2),(5003,4),(50071,1),(50086,6),(50086,7),(50086,8),(50095,5),(50507,2),(50507,3)}:
        return "特殊入口", old
    if n in (10000,60111):
        return "函数体存在，未找到调用方", ("+6EC=86C660，状态 0、+2430 有目标、横距至少 200，控制端 86C722→86C72C 请求 2。"
                                 "两个编号共用 E426C8，E42DC0 是沙凡特的 86CFF0，60 处 +6EC 调用中未见虎类接收者。见 charnak-native-slots.md")
    if n in (23,24,25):
        notify = {23:"848A80",24:"848AB0",25:"848AE0"}[n]
        return "本版未见开启来源", (f"+4={notify}→505B80，"
                              "不经 848CF0 的 0Dh/0Fh。构造清 +3060，849A20 条件抽取上限零。"
                              "849130 进入模式 7 才开 1，8491D0 离开时关。第一列 100%，主体为 Stay，未见发送该模式的上游")
    if n in (1078,1096):
        detail = {
            1:"878022 之后有吹笛附层处理，1077 的两次生命阶段也不开 1",
            2:"+168 为 876670，不经 877320 的移除计数。8779B0 仅在队伍已改后关闭 2",
            4:"1096 初始关闭，878603 的低血量处理属于 1077，且只关闭 4",
            5:"1096 初始关闭，1077 的两次生命阶段也不开 5",
            6:"没有 878603…878739 的第二次生命阶段开关",
            7:"没有 878603…878739 的第一次生命阶段开关。877B56 的延时追击在进入 7 以后",
            8:"877A51 的 5000ms 窗口要求 +3010 大于 15000，未置 +3014 时不能到 877B21",
            9:"877EBC→877F18 要求 8782A0 已由 8 锁存 +300C。8782E3 对鼠塔的查询不产生首个 8",
        }[i]
        return "本版未见开启来源", (f"+194={'8783F0' if n==1078 else '878400'}→877950，+238=878870→877DE0。"
                              "+314=876690→5074E0 不累加 +3010，+678=509FB0 不走 8787A0。"+detail)
    if n in (1006,1094):
        head = ("7BD4E0→7BD070→7D9240 清 +300A，+688=7D7F80 写阶段 100。"
                if n==1006 else "7D96A0→7D96AA 清 +300A，7D9A78 和 7D9B24 只写 4 或 0。")
        return "本版选招条件不成立", head+("7DAD50→7DADD9 要从 18 离开且 +300A 非零才提交 2，7D8C14 只消费已进入的 2"
                                        if i==2 else "7DAC70、7D8A10 按现有攻击执行。钻地 17、18 依赖已进入的 3，未见独立发令")
    if n in (63,60005):
        old = "848CF0 的 0Dh→20→500ms 后 0Fh→模式 7，849130 开 1 但概率仍全零。849B90 收 8(1) 后才安排 400ms 通知 14"
    elif n in (500,501):
        old = ("81B000→81A010 未扎根、目标横距大于 280 可开 1/2，本行三列仍全零" if i in (1,2) else
               "81B650→81B540 严格低于半血、距离小于 200、控制席等条件只送 19(2)。81A7DB→81A8B0 仅种类 1 开 3、4。见 spine-jungle.md")
    elif n in (601,610,55020,60007,60112,50069,50507):
        old = "827800/8278A0 按模式 7 交换 0/1。827940 的 0Fh 关闭 1，切到模式 25。1 的范围和概率均为零。82C350 只处理冷却"
    elif n in (602,603,55017,55019,60008,60009,60113,60115):
        old = "+4=505B80，无 827940 通知。82C4B0/82C640 向 +2BC8 写冷却，未给本行增加概率或范围"
    elif n == 50098:
        old = "82A570→82A5BF 动态提交，828564、82861D、82C092、82C0A0 分别给 6、4、5、3，均未给 1"
    elif n in (1022,55018,60006,60103):
        old = "82A4A0→82A510→82A529 定时提交 3，82C1F0 只写冷却。本行四侧为零，原程序范围测试未通过"
    elif n in (1079,1101):
        old = "873DE0→873E6D 无色事件请求状态 17。507FA0 在已攻击后消费 hold attack，未见 8(1) 请求"
    elif n==1081:
        old = "7E9110 的生命门只开 4、5。7E93D2 和 7E9825 分别提交 6、5。dash attack 只在 8(3) 之后消费"
    elif n == 50001:
        old = "83878F/838837 出血修改首列倍率，初始零乘 1.3 仍为零。839136 直接请求状态 17，未提交 8(1)"
    elif n==55009:
        old = "867748 对选出的 2 另查倒地目标，867A52→867A6B 追摔也仅提交 2。866B6E 和 866C8F 请求状态 17、19"
    elif n==50086 and i==2:
        old = "86CFF0 覆盖 86C660，方法内请求的是 5。驯兽师 865732 提交 8(8)，不是 8(2)"
    elif n==60030:
        old = "8604D0 令 EBX 从 0 起，860538 非负跳过槽 0 的清零，写入 1 至 3 也只做关闭。860450 按技能 80 跳过槽 0 的冷却，未见打开"
    elif n==1091:
        old = "7F7650 的 +304C 分支只影响 3，7F7374 则要求已盗取职业后才请求 4。本行三列全零"
    elif n == 72:
        old = "7FD270、7FD330 依目标改变好战性及首列倍率，本行的零乘后仍为零。见 palace-of-lord.md"
    elif n in (422,55027):
        old = "7F1776 进入状态 6，后续独立状态 17…22 均不等于 8(4)。未见打开本行"
    elif n not in (12,908,50,750,751,752,1069,1071,1072,1077,50084,50086,50087,50505,50506,55012,60010,60011):
        raise AssertionError((n,i))
    if n in (422,55027,50,750,751,752,1077,60030):
        return "本版未见开启来源", old
    kind = json.loads(row[13])["kind"]
    assert (n,i)==(501,4) or not any(kind[0]) or not any(map(any,kind[1])), (n,i,kind)
    return "本版选招条件不成立",old


def build(cached):
    """同时保留 EXE 接受的输入和原版会产生的输入。两者不可互相替代。"""
    keys = population()
    source, (traces, roots), fresh = samples(cached)
    raw = raw_roots(source, roots, {n for (n,_),(_,r) in keys.items() if r[4]=="脚本"})
    targets = raw_routes(source, keys, raw)
    image = Constructors()
    image_calls(image)
    callbacks, sites = factories(image,keys)
    refs = type_references(image,keys)
    assert {r[4] for r in sites if r[0]=="CNAIMonster" and "0x2a0]" in r[5]} == {
        "7ADC22","7AC5BB","7AC4C5","7AB703"}
    checks = {}
    for n, branches in raw.items():
        excluded = {i for j,i in keys if n==j}
        values = {v for _,_,_,returns,_ in branches for v in returns}
        count = int(keys[n,min(excluded)][1][15])
        checks[n] = run_admission(n,count,excluded,values)
    print("编号、脚本、提交及对照执行次数",len(callbacks),len(raw),sum(c for _,c in checks.values()))
    result = []
    for (n,i),(line,old) in keys.items():
        r = fresh[n,i]
        assert all(str(r[j]) == old[j] for j in (0,1,2,4,7,8,9,10,11,12,13,15,16,17,19,22,24)), (n,i)
        if n in raw:
            assert r[27]=="null" and r[5]=="四档本体闭包外", (n,i)
            verdict = "本版脚本未使用"
            reason = ("四档事件 0、周期 2 及导入无此返回，未被本体或外部 ACT 选中。"
                      "7AC4C5、7AC5BB 无此输入，单独指定可提交")
            emitted, trials = checks[n]
            assert i not in emitted
            other = sorted({s["slot"] for s in traces[n,0]["skills"] if s["act"] == r[11] and s["slot"] != i})
            if other:
                reason += f"。同一文件另有原槽 {other}"
            if n==61146 and i==13:
                reason += "。同文件亦为 waiting action"
            # 其它根可由树导入。把单独登记的文件和选招根分开列出，不将移动方式当作攻击号。
            extra = [[k,root["path"],root["returns"]] for k,root in enumerate(roots[n,0]["roots"]) if k>=4]
            details = [pack(raw[n]), pack(extra), pack(emitted), trials, pack(dict(sorted(targets[n].items())))]
        else:
            verdict,reason = native_result(n,i,r)
            details = ["-"]*5
        result.append([n,r[1],i,line,r[4],verdict,reason,r[7],r[8],r[9],*callbacks[n],
                       r[11],r[12],r[13],r[16],r[17],*details,r[14],r[15],r[27],r[28],r[29],r[30],refs[n]])
    print("本次复核",Counter(row[5] for row in result),"候选指令",len(sites))
    return result,sites


def render(header, rows):
    """按表头核对列数，制表符文件内的复合参数采用 JSON，与上轮证据表一致。"""
    buf = io.StringIO()
    writer = csv.writer(buf,delimiter="\t",lineterminator="\n")
    names = header.split()
    assert rows and all(len(r)==len(names) for r in rows)
    writer.writerows([names,*rows])
    return buf.getvalue()


def main():
    """默认重跑实测。缓存只跳过 Rust 采集，原文件解析、机器指令和交叉检查始终执行。"""
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--cached",action="store_true",help="复用本轮隔离日志")
    args.add_argument("--check",action="store_true",help="只比较入库证据")
    options = args.parse_args()
    rows, sites = build(options.cached)
    files = {
        REPORT:render("编号 名称 原槽 300表行号 来源 复核结果 触发条件及排除依据 MOB RTTI 虚表 构造 入口 "
                      "ACT或ANI 四档使能 目标及原行参数 反击与无色 后续消费者 四档根返回及导入 附加根登记 "
                      "脚本返回可提交原槽 每编号指令试验数 ACT可能输入及发令表行号 原生边界输入输出 "
                      "范围与概率次数或原表长度 基础房间非指定首例 主体循环 左右指定播放 同文件引用 虚表及派生类型的代码常量引用",rows),
        SITES:render("RTTI 虚表 复查编号 虚表偏移及首条直接路径 指令地址 指令 邻近入栈与立即数",sites),
    }
    for path, data in files.items():
        if options.check:
            assert data == path.read_text(),path
        else:
            path.write_text(data)
        print(path.name,hashlib.sha256(data.encode()).hexdigest())


if __name__ == "__main__":
    main()
