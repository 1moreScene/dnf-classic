"""以原程序、原始 PVF 和实际战斗模板核对第二轮的 899 个原槽。"""
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import unittest
from collections import defaultdict, Counter
from itertools import product

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import test_ai_scripts
from test_monster_control import OriginalMaster
import test_monster_ai_registry as registry

OUT = ROOT / "artifacts/monster-ai-899"
DOC = ROOT / "docs/pvf-script/evidence"
BASE = DOC / "monster-ai-slots.tsv"


def table(path):
    """按照表头的原始顺序读取，拒绝把未记录的槽当作零。"""
    with path.open(encoding="utf-8") as f:
        return list(csv.reader(f, delimiter="\t"))[1:]


def baseline():
    """只从上轮已冻结的未观测列取样，新增的命中不改变分母。"""
    assert hashlib.sha256(BASE.read_bytes()).hexdigest() == "800a5e0d572f8e4e14f62598737a10afea2aa39449bcd156b30f4836ea1b5fb0"
    slots = {(int(r[0]), int(r[2])): r for r in table(BASE) if r[-1] != "-"}
    assert len(slots) == 899 and len({n for n, _ in slots}) == 351
    return slots


def numbers(expr):
    """取出条件携带的数值，保留负边界。"""
    return [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", expr)]


def compare(expr, value):
    """仅用于寻找整数样本。最终是否选中由正式求值器判定。"""
    a, *b = numbers(expr)
    test = expr.split(", ", 1)[1].split("(")[0]
    return {"Range": a <= value <= (b or [a])[0], "Equal": a == value,
            "Less": value < a, "AtMost": value <= a, "AtLeast": value >= a,
            "Greater": value > a}[test] == expr.startswith("+")


def choose(tests, values):
    """逐条件求交，找不到可行输入时不构造期望返回。"""
    return next((v for v in values if all(compare(t, v) for t in tests)), None)


def positions(areas):
    """从四条边及相邻点求出同时满足真分支和假分支的一组实际坐标。"""
    xs, ys = [20, 0], [0]
    for (f, b, u, d), _ in areas:
        xs.extend([f, f+1, -b, -b-1])
        ys.extend([d, d+1, -u, -u-1])
    for x, y in product(dict.fromkeys(xs), dict.fromkeys(ys)):
        if all((-b <= x <= f and -u <= y <= d) == yes for (f,b,u,d),yes in areas):
            yield [x,y]


def area(expr):
    """只解析面积四列，不混入队伍、类型和对象下标。"""
    return list(map(int,numbers(expr.split("Area([")[-1].split("]")[0])))


def inputs(row, slot, root, path):
    """按读取次序约束变量 7、目标、攻击时钟、指令、状态及场景计数。"""
    tests, reads, areas, switches, cool = defaultdict(list), [], [], [], set()
    status = command = -1
    damage = cube = 0
    event = "周期" if root == "tree" else "受击"
    for token in path:
        yes, text = token.startswith("+"), token[1:]
        if token == "Import":
            continue
        if text.startswith("InCooltime"):
            if yes:
                cool.add(int(numbers(text)[0]))
        elif text.startswith("InAttackArea"):
            areas.append((area(text),yes))
        elif text.startswith("Query(AttackEnabled"):
            switches.append([*map(int,numbers(text)),yes])
        elif text.startswith(("Read(", "Random(")):
            if not yes:
                return
            reads.append((text,[]))
        elif text.startswith("CheckRandom"):
            reads.append(("draw", [0 if yes else int(numbers(text)[0])]))
        elif text.startswith("Compare(LastResult"):
            reads[-1][1].append(token)
        elif text.startswith("Compare(External("):
            if yes and "AttackSuccess" in text:
                event = "命中"
            if yes and "CubeItemNumber" in text:
                cube = int(numbers(text)[0])
                event = "无色"
        elif text.startswith("Compare("):
            tests[text[8:].split(",")[0]].append(token)
        elif text.startswith("External("):
            if yes and "DamageCheck" in text:
                damage = max(damage,int(numbers(text)[0]))
            if yes and "TargetActiveStatus" in text:
                status = int(numbers(text)[0])
        else:
            raise AssertionError(token)
    level = choose(tests["Level"], [row["level"],*range(1,61)])
    percent = choose(tests["Health"],range(100,0,-1))
    state = choose(tests["MyState"], [0,3,4])
    target = choose(tests["TargetState"],range(15))
    command = choose(tests["Command"],range(-1,101))
    if None in (level, percent, state, target, command):
        return
    draws, groups = [0], []
    for op, conditions in reads:
        if op == "draw":
            draws.extend(conditions)
        elif op.startswith("Random"):
            low, high = map(int,numbers(op))
            value = choose(conditions,range(low,high))
            if value is None:
                return
            draws.append(value-low)
        else:
            groups.append((op,conditions))
    enemies = [(area(op), not all(compare(t,0) for t in conditions))
               for op, conditions in groups if "Enemies" in op]
    points = list(positions(areas+enemies))[:1] + list(positions(areas))[:1]
    for delta in dict.fromkeys(map(tuple,points)):
        actors = []
        for op, conditions in groups:
            f,b,u,d = area(op)
            if "Enemies" in op:
                kind, index = 4, 0
                present = int(-b <= delta[0] <= f and -u <= delta[1] <= d)
            else:
                _,kind,index = map(int,numbers(op)[-3:])
                present = int(kind == 2 and index in (-1,row["id"]) and -b<=0<=f and -u<=0<=d)
            total = choose(conditions,range(present,40))
            if total is None:
                break
            actors.extend([[kind,index,max(0,-b) if f>=0 else f,max(0,-u) if d>=0 else d]]*(total-present))
        else:
            yield dict(slot=slot,root=event,level=level,percent=percent,state=state,target=target,
                       delta=list(delta),draws=draws,cool=sorted(cool),command=command,damage=damage,
                       cube=cube,status=status,abnormal="+External(MyActiveStatus(18))" in path,actors=actors,switches=switches)


def load_trace():
    """每档各一条记录，不允许旧结果掩盖缺行。"""
    with (OUT/"trace.jsonl").open() as f:
        result = {(r["id"],r["rank"]):r for r in map(json.loads,f)}
    assert len(result) == 2624
    return result


def prepare(rows, slots):
    """只对有返回的路径生成条件，没有路径的原槽另查原生与 ACT 入口。"""
    cases = defaultdict(list)
    for (n,rank),r in rows.items():
        for root in ("tree","event"):
            for slot,path in r[root]:
                if (n,slot) in slots:
                    for sample in inputs(r,slot,root,path):
                        bucket = cases[f"{n}-{rank}"]
                        if sample not in bucket:
                            bucket.append(sample)
    (OUT/"inputs.json").write_text(json.dumps(cases))
    return cases


def verify_native(rows, slots):
    """保留原 504E30 的取向、内外边界和 505800 的随机分支。ATK 敌我关系另由正式模板检查。"""
    machine = OriginalMaster()
    row, target, random = test_ai_scripts.AiScripts.attack_area(machine)
    result = {}
    for n, slot in slots:
        monster = rows[n,0]
        skill = next(s for s in monster["skills"] if s["slot"]==slot)
        probe = skill["probe"]
        if probe is None:
            continue
        rates, ranges, enabled = skill["kind"]
        assert enabled == skill["enabled"]
        for i, (outer,inner) in enumerate(ranges):
            machine.write(row+32+16*i,inner)
            machine.write(row+40+16*i,outer)
        rates = [probe["odds"],*rates[1:]]
        for i, value in enumerate(rates):
            machine.cpu.mem_write(row+8+8*i, struct.pack("<f",value))
        machine.write(machine.obj+0x25fc,monster["keep"] if monster["keep"] is not None else -1)
        for right,dx,dy,actual in probe["points"]:
            machine.write(machine.obj+24,int(right))
            machine.write(target,machine.table,500+dx,100+dy,0x111)
            ref = machine.call(0x504E30,machine.obj,0,target)&255
            assert ref == actual, (n,slot,dx,dy,right,ref,actual)
        machine.write(machine.obj+24,int(probe["right"]))
        dx,dy = probe["delta"]
        count = 0
        for flags,roll,draws,actual in probe["samples"]:
            # 该夹具把 4FB700 固定为敌人。仅比较两边都视为敌人的受体。
            if flags==0x211 or flags==0x111 and skill["enemy"] is False:
                continue
            machine.write(random,roll)
            machine.write(target,machine.table,500+dx,100+dy,flags)
            ref = machine.call(0x505800,machine.obj,0)&255
            assert ref == actual, (n,slot,flags,roll,draws,actual,ref,rates,dx,dy)
            count+=1
        result[n,slot] = (len(probe["points"]),count)
    return result


def verify_script(rows, slots, archive):
    """原 MOB 中间的空项也占 96 字节。用实际 7ABBC0 判界，不用已压缩的技能数量。"""
    image = OriginalMaster()
    base = image.arr
    registry_rows = {int(r[0]):r for r in table(DOC/"monster-ai-registry.tsv")}
    sizes = {}
    for n,slot in slots:
        tag = rows[n,0]["tag"]
        if tag is None:
            continue
        if n not in sizes:
            path = registry_rows[n][2]
            data = archive.read(path).decode("cp949", "replace").replace("\r","")
            body = data.rsplit(tag,1)[-1].split("[/",1)[0]
            entries = re.findall(r"`([^`]*)`", body)
            sizes[n] = entries
        entries = sizes[n]
        image.write(image.obj+0x2610,base,base+96*len(entries))
        assert entries[slot], (n, slot)
        for i in (-1,slot,len(entries)):
            result = image.call(0x7ABBC0, image.obj, i)&255
            assert result == (i==slot), (n,slot,i,result)
        for rank in range(4):
            s = next(s for s in rows[n,rank]["skills"] if s["slot"]==slot)
            assert s["act"].endswith(entries[slot].lower().replace("\\","/").lstrip("./")), (n,slot,s["act"],entries[slot])
    return {k:len(sizes[k[0]]) for k in slots if k[0] in sizes}


def run_trace():
    """先装入四档模板，再将从树中解出的输入逐一交给原项目求值器。"""
    OUT.mkdir(exist_ok=True, parents=True)
    registry.oracle()
    program = os.getenv("DNF_MONSTER_AI_TEST_PROGRAM")
    cmd = [program] if program else ["cargo","test","--offline","--locked","-p","dnf-game","--lib","--"]
    env = dict(os.environ, MONSTER_SLOT_TRACE=str(OUT/"trace.jsonl"),
               MONSTER_AI_REGISTRY=str(OUT/"registry.jsonl"),
               MONSTER_AI_ORACLE=str(registry.OUT/"oracle.json"))
    env.pop("MONSTER_SLOT_INPUTS",None)
    slots = baseline()
    for i in range(2):
        for name in ("trace.jsonl", "registry.jsonl"):
            (OUT/name).unlink(missing_ok=True)
        subprocess.run([*cmd, "--ignored", "monster_ai_registry"],cwd=ROOT,env=env,check=True)
        rows = load_trace()
        if i==0:
            prepare(rows,slots)
            env["MONSTER_SLOT_INPUTS"] = str(OUT/"inputs.json")
    return rows


def selected(rows):
    """同一原槽可以有多个输入，优先保留未修改使能开关的路径。"""
    cases = json.loads((OUT/"inputs.json").read_text())
    results = {}
    for (n,rank), row in rows.items():
        for (expected,actual,override),sample in zip(row["selected"],cases.get(f"{n}-{rank}",()),strict=True):
            assert sample["slot"]==expected
            if expected==actual and ((n,expected) not in results or results[n,expected][2] and not override):
                results[n,expected]=(rank,sample,override)
    return results


class MonsterSlots(unittest.TestCase):
    """检查冻结原槽、分支求值及独立的原 EXE 入口，不使用强制播放充当 AI 选择。"""

    def test_original_slots(self):
        """每项只使用自己所属的判定函数，另列无候选行的 1020.3。"""
        slots = baseline()
        rows = run_trace()
        native = verify_native(rows,slots)
        script = verify_script(rows,slots,registry.original_monster_archive())
        self.assertEqual(len(native),377)
        self.assertEqual(len(script),521)
        self.assertEqual(slots.keys() - native.keys() - script.keys(),{(1020,3)})
        self.assertEqual(sum(i for i,j in native.values()),8294)
        self.assertEqual(sum(j for i,j in native.values()),3000)
        matches = selected(rows)
        self.assertEqual(len(matches),173)
        self.assertEqual(sum(not value[2] for value in matches.values()),158)
        returns = {k for k,r in slots.items() if "有返回" in r[-1]}
        self.assertEqual(returns-matches.keys(),{(56701,1),(56702,1),(56702,2),(61410,1),(61432,1),
            (61101,1),(61101,2),(61347,3),(61705,3),(61705,4),(61811,3)})

    def test_piper_health(self):
        """执行 8784E0，保留生命整除、闩锁和两档的返回次序，替换 HP 读取和启用位写入。"""
        exe = OriginalMaster()
        exe.write(exe.obj+0x3104, 1)
        exe.write(exe.obj+0x2610, exe.arr)
        exe.write(exe.table+0x240, exe.module+0x700, exe.module+0x710)
        exe.cpu.mem_write(exe.module+0x700, bytes.fromhex("8b4104 c3"))
        exe.cpu.mem_write(exe.module+0x710, bytes.fromhex("8b4108 c3"))
        exe.cpu.mem_write(0x404540, bytes.fromhex("8b542404 8b12 8911 c20400"))
        exe.cpu.mem_write(0x877950, b"\xc3")
        for maximum in (1000, 1004, 1009, 12453):
            exe.write(exe.obj+0x310c, 0)
            for i in range(10):
                exe.write(exe.arr+96*i, int(i == 4))
            for hp, enabled in [(maximum//5*4, {4}), (maximum//2-1, {3,4,7}),
                                (maximum//2, {3,4,7}), (maximum//2-1, {2,3,6,7,8})]:
                exe.write(exe.obj+4, hp, maximum)
                exe.call(0x8784E0, exe.obj)
                self.assertEqual({i for i in range(10) if exe.read(exe.arr+96*i)},enabled)

    def test_piper_window(self):
        """877A44 到 877A84 执行真实比较和清零。替换时钟读取和重启，核对等值及已经挂起的情况。"""
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_EIP, UC_X86_REG_ESP
        exe = OriginalMaster()
        exe.cpu.mem_write(0xbc3c70, b"\xc3")
        exe.cpu.mem_write(0xbc3bf0, bytes.fromhex("c20800"))
        exe.write(exe.obj+0x30f0, 90000, 10000)
        for elapsed, damage, latch in product((10000,10001), (89999,90000,90001), (0,1)):
            exe.write(exe.obj+0x30c0, elapsed)
            exe.write(exe.obj+0x3010, damage, latch)
            exe.cpu.reg_write(UC_X86_REG_ESI,exe.obj)
            exe.cpu.reg_write(UC_X86_REG_EBX,0)
            exe.cpu.reg_write(UC_X86_REG_ESP,exe.stack)
            exe.cpu.emu_start(0x877a44,0x877a84,count=60)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP),0x877a84)
            self.assertEqual(exe.read(exe.obj+0x3010),damage if elapsed==10000 else 0)
            self.assertEqual(exe.read(exe.obj+0x3014),int(latch or (elapsed>10000 and damage>90000)))

    def test_event_state(self):
        """7AC9C3 调用的 4BAB60 只接受状态零，验证受击时脚本查询的状态门。"""
        image = OriginalMaster()
        image.write(image.table+0x23c,image.module+0x700)
        image.cpu.mem_write(image.module+0x700, bytes.fromhex("8B4120 C3"))
        for state in range(24):
            image.write(image.obj+0x20,state)
            self.assertEqual(image.call(0x4BAB60,image.obj)&255, int(state==0))


if __name__=="__main__":
    unittest.main()
