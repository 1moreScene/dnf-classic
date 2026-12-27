"""执行本地 Citris-60 千莲怒放的施放、开花和引爆指令，对照离屏回归的采样时刻。"""
import hashlib
import json
import re
import struct
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_ani import parse
from reference_animation_exe import OriginalAnimation
from reference_fighter_skills_exe import dungeon_data
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "artifacts/nen-master/flower-audit"
RENDER = OUT.parent / "render"
MOB = "monster/fighter/animation/nenflower/"
OBJ = "passiveobject/character/fighter/animation/nenflower/"


class FlowerMachine(OriginalGameWindows):
    """复用固定哈希的原始映像，只替代资源接口、外部状态和虚表副作用。"""

    def __init__(self, term):
        """给五个实例安装彼此独立的动作、阶段和召唤者，沿用原状态收集代码。"""
        super().__init__()
        self.tab, self.owner, self.map = self.manager, self.manager+0x1000, self.manager+0x6000
        self.flowers = [self.manager+0x10000+i*0x4000 for i in range(5)]
        self.flower = self.flowers[0]
        self.ani = self.map+0x400
        self.bp = self.stack+0x800
        self.events, self.handlers = [], {}
        self.write(self.owner, self.tab)
        self.write(self.owner+0xD4, self.map)
        self.write(self.map+0x90, self.map+0x100, self.map+0x114)
        self.write(self.map+0x100, *self.flowers)
        for i, ptr in enumerate(self.flowers):
            self.write(ptr, self.tab)
            self.write(ptr+0xD8, self.ani)
            self.write(ptr+0x3008, i)
        for i, (slot, argc) in enumerate([(0x37C, 0), (0x23C, 0), (0x2A0, 5), (0x40, 0),
                (0x44, 0), (0xFC, 1), (0x104, 10), (0x118, 4), (0x170, 1), (0x80, 1),
                (0x1A8, 0), (0x314, 6), (0x108, 1), (0x3B0, 1)]):
            stub = self.stop + 0x100 + i*0x10
            self.write(self.tab + slot, stub)
            self.handlers[stub] = slot
            self.cpu.mem_write(stub, b"\xc2"+struct.pack("<H", argc*4))
        for addr, code in [
            (0x4A8E70, "b001c3"), (0xC5BA03, "8b442404c3"), (0x4F8E50, "c3"),
            (0x402180, "8b01c3"), (0xBC3B90, "8b01c3"), (0xADB2A0, "c20400"),
            (0x401E80,"c3"), (0xADE330,"8bc1c21000"), (0x92B830,"c3"),
            (0x93F9D0,"31c0c20800"), (0xADDAC0,"c20400"), (0x7D5A40, "c3"), (0x7D5AF0, "c3"), (0xADABE0, "c3"),
            (0xAD79D0, "c20800"), (0xC5C294, "83ec04db0c2458c3"),
        ]:
            self.cpu.mem_write(addr, bytes.fromhex(code))
        self.cpu.mem_write(0x9292F0, b"\xb8"+struct.pack("<I", term)+b"\xc2\x04\x00")
        self.cpu.hook_add(UC_HOOK_CODE, self.observe)
        self.stop_at = ()

    def observe(self, cpu, at, size, user):
        """捕获原 +2A0 的状态向量、附层、颜色掩码、声音和动作定位，避免调用真实设备。"""
        if at in self.stop_at:
            cpu.emu_stop()
            return
        slot = self.handlers.get(at)
        if slot is None and at not in (0xADB2A0, 0xAD79D0, 0x4F8E50, 0x401E80, 0x92B830, 0xADDAC0):
            return
        obj, sp = cpu.reg_read(UC_X86_REG_ECX), cpu.reg_read(UC_X86_REG_ESP)
        a = self.read(sp+4)
        if slot == 0x37C:
            cpu.reg_write(UC_X86_REG_EAX, self.owner)
        elif slot == 0x23C:
            cpu.reg_write(UC_X86_REG_EAX, self.read(obj + 0x1E20))
        elif slot == 0x2A0:
            self.events.append(("state", self.flowers.index(obj), a, self.read(self.read(self.read(sp+8)+4))))
        elif slot == 0x1A8:
            cpu.reg_write(UC_X86_REG_EAX,self.map+0x2400)
        elif slot == 0x314:
            self.events.append(("damage_percent",self.read(sp+12)))
            cpu.reg_write(UC_X86_REG_EAX,self.attack_damage)
        elif slot == 0x3B0 or at==0x401E80:
            cpu.reg_write(UC_X86_REG_EAX,self.ani)
        elif at==0x92B830:
            cpu.reg_write(UC_X86_REG_EAX,next(self.random))
        elif at==0xADDAC0:
            self.events.append(("scale",a))
        elif slot == 0x80:
            cpu.reg_write(UC_X86_REG_EAX, self.ani + 0x200*(a+1))
        elif slot == 0x104:
            self.events.append(("attach", a, self.read(sp+8)))
        elif slot == 0x118:
            self.events.append(("sound", a))
        elif slot == 0x170:
            self.events.append(("destroy", a))
        elif at == 0xAD79D0:
            self.events.append(("alpha", (obj-self.ani)//0x200, a, self.read(sp+8)>>24))
        elif at == 0xADB2A0:
            self.events.append(("seek", obj, a))
        elif at == 0x4F8E50:
            self.events.append(("announce", self.read(sp+16)))

    def run(self, start, *ends, **inputs):
        """在指明的原始基本块边界执行，任何未覆盖退出或超限都令验证失败。"""
        self.events.clear()
        self.stop_at = ends
        values = dict(esi=self.flower, ebx=self.owner, esp=self.stack, ebp=self.bp)
        for name, value in (values | inputs).items():
            self.cpu.reg_write(globals()["UC_X86_REG_"+name.upper()], value)
        try:
            self.cpu.emu_start(start, self.stop, count=20000)
        finally:
            self.stop_at = ()
        end = self.cpu.reg_read(UC_X86_REG_EIP)
        assert end in ends, hex(end)
        return end

    def order(self, stages, timeout=False):
        """6DEB00 枚举持有者的 MOB，原分组循环决定是否发通知、进入死亡或第几批引爆。"""
        self.events.clear()
        self.write(self.owner+0x3578, 1)
        for ptr, stage in zip(self.flowers, stages, strict=True):
            self.write(ptr+0x304C, stage)
            self.write(ptr+0x1E20, 18)
        try:
            ok = self.call(0x6DEB00, self.owner, int(timeout))
        except Exception:
            print("停于", hex(self.cpu.reg_read(UC_X86_REG_EIP)))
            raise
        assert self.cpu.reg_read(UC_X86_REG_EIP)==self.stop
        return bool(ok & 255), list(self.events)


    def charge(self, state, stage, element, stuck, amount):
        """用一个真实 ATK 属性节点执行 472480、936650 和受体逻辑，+314 伤害由输入提供。"""
        attack, root, node = self.map+0x2400, self.map+0x2600, self.map+0x2700
        self.write(attack+0x40,root)
        self.write(root,node,node,node,0,0x100)
        self.write(node,root,root,root,element,0)
        self.write(self.flower+0x1E20,state)
        self.write(self.flower+0x304C,stage)
        self.write(self.bp+8,self.owner,0,int(stuck))
        self.attack_damage=amount
        end=self.run(0x7D605E,0x7D62A4,0x7D62A5,0x7D60E6)
        return self.read(self.bp-0x1C) if end==0x7D60E6 else None

    def rapid(self, previous, age, grade, samples):
        """按真实 8Ch 帧布局取回 HitRapid 的首帧延迟、叠色、弧度、缩放和附层。"""
        first=self.map+0x3000
        self.cpu.mem_write(first,bytes(0x8C*6))
        self.write(self.ani+0x60,first,first+0x8C*6)
        for i in range(6):
            self.write(first+i*0x8C+0x1C,0xffffffff)
        self.write(self.flower+0x305C,previous)
        self.write(self.flower+0x80,age)
        self.write(0x114F90C,grade)
        self.write(0x1164310,0)
        self.random=iter(samples)
        self.run(0x7D60EB,0x7D62A3,ebx=0)
        return dict(layers=[e[1] for e in self.events if e[0]=="attach"],
            delay=self.read(first+0x2C)-first-0x2C if grade else None,
            rotation=[self.read(first+i*0x8C+0x18) for i in range(6)],
            color=[list(self.cpu.mem_read(first+i*0x8C+0x1C,4)) for i in range(6)],
            scale=[e[1] for e in self.events if e[0]=="scale"])

    def stage(self, level, value, thresholds, finished):
        """7D6498 先测本档动作结束位再比较阈值，状态 18 的新档位由原码写入。"""
        self.write(self.flower+0x304C, level, value)
        for i, n in enumerate(thresholds):
            self.write(self.flower+0x301C+i*8, n)
        self.write(self.ani+0x168, 32 if finished else 0)
        self.run(0x7D6498, 0x7D651D)
        return self.events[0][-1] if self.events else level

    def delay(self, batch):
        """7D6986 读取批次号，调用 SD 标量接口并让原指令乘出开始延迟。"""
        self.write(self.bp+12, self.map+0x180)
        self.write(self.map+0x184, self.map+0x190)
        self.write(self.map+0x190, batch)
        self.run(0x7D6986, 0x7D69B6)
        return self.read(self.flower+0x3014)

    def start_blast(self, age, grade):
        """检查 7D633E 的跨帧超时量、实际定位调用及质量分支。"""
        self.write(self.flower+0x1E28, age)
        self.write(self.flower+0x3060, self.ani+512, self.ani+1024, self.ani+1536)
        self.write(0x114F90C, grade)
        self.run(0x7D6317, 0x7D63E9, 0x7D6736)
        return list(self.events)

    def alpha(self, age, duration):
        """6516F0 执行原 BC7400 插值，捕获 AD79D0 的实例编号、颜色掩码和透明度。"""
        self.cpu.mem_write(0xAD8720, b"\xb8"+struct.pack("<I", duration)+b"\xc2\x04\x00")
        self.write(self.ani+0x54, age)
        self.run(0x6516F0, 0x6517FD, edi=self.ani)
        return list(self.events)


class FlowerFrames(unittest.TestCase):
    """逐级核对原技能时钟及离屏样本，不用图像差异猜测敌我和伤害。"""

    @classmethod
    def setUpClass(cls):
        """技能参数、ANI、PTL 直接取本版 PVF，渲染输入由已有 Rust 测试给出。"""
        cls.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.term = int(re.search(rb"nf blast term.\s+(\d+)", cls.pvf.read("data/skill/fighter.sd"))[1])
        cls.machine = FlowerMachine(cls.term)
        cls.clock = OriginalAnimation()
        width, table, cls.static = dungeon_data(cls.pvf, "skill/fighter/nenflower.skl")
        cls.thresholds = [[v*cls.static[3]//100, v*cls.static[4]//100, v] for v in table[1::width]]
        OUT.mkdir(parents=True, exist_ok=True)

    def dump(self, name, data):
        """保留可复核的每帧和各分支采样，不能让复现依赖手工抄表。"""
        (OUT / (name+".json")).write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf8")

    def timeline(self, path):
        """原始 8Ch 帧布局下调用 ADA970，20 毫秒离屏步长外另测结束前后一毫秒。"""
        d = parse(self.pvf.read(path))
        self.assertFalse(any(p["code"] == 0 and p["value"]["value"] for p in d["global_parameters"]))
        frames = []
        for f in d["frames"]:
            values = {p["code"]:p["value"].get("value") for p in f["parameters"]}
            self.assertFalse(25 in values or 26 in values)
            frames.append(dict(delay_ms=values.get(12, 0), loop_target=None, loop_repetitions=0))
        end = sum(f["delay_ms"] for f in frames)
        times = sorted(set(range(0, end+1, 20))|{end-1, end, end+1})
        states = self.clock.replay(dict(speed=100, clip=dict(frames=frames, looping=False), times=times))
        result = dict(zip(times, states, strict=True))
        self.assertFalse(result[end-1]["finished"])
        self.assertTrue(result[end]["finished"])
        return end, result

    def test_contact(self):
        """原 ATK 节点检查光属性，受体不在 18 或已满时不接收，命中间隔与画质只控制特效。"""
        m=self.machine
        for phase in [17,18,19]:
            for stage in range(4):
                for element in range(5):
                    for stuck in [False,True]:
                        enabled=phase==18 and stage<3 and element==3
                        value=m.charge(phase,stage,element,stuck,self.thresholds[0][0])
                        self.assertEqual(value,self.thresholds[0][0] if enabled else None)
                        self.assertEqual(m.events,[("damage_percent",100)] if enabled else [])
        effects=[]
        for grade in range(3):
            for elapsed in [349,350]:
                first=elapsed>=350
                result=m.rapid(100,100+elapsed,grade,[99,50,99,99] if first else [0]*4)
                self.assertEqual(result["layers"],([10] if first else [])+([11] if grade else []))
                if grade:
                    self.assertEqual(result["delay"],70 if first else 0)
                    self.assertEqual(result["rotation"],[0x40C8F5C3 if first else 0]*6)
                    self.assertEqual(result["color"],[[255,255,128,255] if first else [255,0,0,255]]*6)
                    self.assertEqual(result["scale"],[0x3F99999A if first else 0x3F4CCCCD])
                effects.append(dict(grade=grade, elapsed=elapsed, result=result))
        self.dump("contact",effects)

    def test_stage(self):
        """逐级验证阈值前、达到、超出和动作未结束四种状态，单轮最多升一档。"""
        m = self.machine
        evidence = []
        for stage in range(4):
            end, states = self.timeline(MOB+f"{stage}-flower.ani")
            for thresholds in self.thresholds:
                target = thresholds[min(stage, 2)]
                for energy in [target-1, target, thresholds[-1]+1]:
                    for t in [end-1, end]:
                        found = m.stage(stage, energy, thresholds, states[t]["finished"])
                        self.assertEqual(found, min(3, stage + int(t==end and energy>=target)))
            m.write(m.flower+0x304C, stage)
            m.run(0x7D6BAE, 0x7D6BD4)
            first = m.cpu.reg_read(UC_X86_REG_EBX)
            self.assertEqual(first, [14,10,5,0][stage])
            fade = [self.timeline(MOB+f"disappear{i}.ani") for i in (1,2)]
            self.assertEqual(*fade)
            offset = next(t for t, f in fade[0][1].items() if f["frame"]==first)
            self.assertEqual(m.run(0x7D6CA9, 0x7D6CB7, 0x7D6DB4), 0x7D6CB7 if stage else 0x7D6DB4)
            evidence.append(dict(stage=stage, end=end, frame=first, fade_ms=fade[0][0]-offset))
        self.dump("thresholds", dict(values=self.thresholds, stages=evidence))

    def test_orders(self):
        """完整执行 6DEB00 的 32 种一档位置组合，核对无充能手动失败和超时死亡。"""
        m = self.machine
        rows = []
        for mask in range(32):
            stages = [(mask >> i) & 1 for i in range(5)]
            ok, events = m.order(stages)
            self.assertEqual(ok, bool(mask))
            self.assertEqual([e for e in events if e[0]=="announce"], [("announce",67)] if mask else [])
            if not mask:
                self.assertFalse(events)
                ok, events = m.order(stages, timeout=True)
                self.assertTrue(ok)
            actual = {i:(state, batch) for _,i,state,batch in (e for e in events if e[0]=="state")}
            self.assertEqual(len(actual),5)
            batch=0
            for indices in [[3],[2,4],[0,1]]:
                for i in indices:
                    self.assertEqual(actual[i], (19,batch) if stages[i] else (5,0))
                batch += int(any(stages[i] for i in indices))
            rows.append(dict(stages=stages, timeout=not mask, calls=events))
        self.dump("orders",rows)

    def test_blast(self):
        """对照 7D633E、7D6404、65172A、651B8B、651C69 的动作门与真实时钟。"""
        m = self.machine
        blast = []
        for stage in range(1,4):
            duration, ani = self.timeline(MOB+f"{stage}-blast1.ani")
            self.assertEqual(self.timeline(MOB+f"{stage}-blast2.ani"), (duration,ani))
            self.assertEqual(self.timeline(MOB+f"{stage}-blast3.ani")[0], duration)
            for age, frame in ani.items():
                m.write(m.ani+0xF8, frame["frame"])
                m.write(m.ani+0x168, int(frame["finished"]) << 5)
                m.write(m.flower+0x3059, 1)
                end=m.run(0x7D63FA, 0x7D6437, 0x7D6736, eax=m.ani)
                self.assertEqual(end==0x7D6437, age>=duration)
                self.assertEqual(m.read(m.flower+0x3059)&1, int(age<600))
            blast.append(dict(stage=stage, clock=ani))
        for batch in range(3):
            delay = m.delay(batch)
            self.assertEqual(delay, batch*self.term)
            if delay:
                self.assertFalse(m.start_blast(delay-1,2))
            for grade in range(3):
                for late in (0,20,119):
                    calls=m.start_blast(delay+late,grade)
                    self.assertEqual([c[-1] for c in calls if c[0]=="seek"], [late,late])
                    self.assertEqual(sum(c[0]=="attach" for c in calls), 1+int(grade>1))
                    m.write(m.flower+0x880,0)
                    branch=m.run(0x651C5B, 0x651C76, 0x651DE5)
                    self.assertEqual(branch==0x651C76, grade>1)
                    m.write(m.flower+0x880,1)
                    self.assertEqual(m.run(0x651C5B,0x651C76,0x651DE5),0x651DE5)
        duration, ani = self.timeline(OBJ+"blast.ani")
        for age, frame in ani.items():
            m.write(m.ani+0x168, int(frame["finished"])<<5)
            m.run(0x651B85,0x651BA0)
            self.assertEqual(m.events,[("destroy",0)] if age>=duration else [])
            colors=m.alpha(age,duration)
            alpha=255-205 * min(1,max(0,(age-200)/(duration-200)))
            self.assertEqual(colors,[] if age<=200 else [("alpha",i,0xff000000,int(alpha)) for i in [0,1,4]])
            frame["alpha"]=255 if not colors else colors[0][-1]
        self.dump("blast",dict(stages=blast, object=ani))

    def seed_times(self):
        """把 ADA970 选出的原格斗家帧号传回 6E6917，取五次真正越过播种门的时刻。"""
        m = self.machine
        m.write(m.owner+0xD8,m.ani)
        count = self.static[1]
        born = []
        end, clock = self.timeline("character/fighter/animation/nenflower.ani")
        for tick, state in clock.items():
            if tick>=end:
                break
            m.write(m.ani+0xF8, state["frame"])
            m.write(m.owner+0x35A8, len(born), count)
            if m.run(0x6E6917, 0x6E694D, 0x6E8DF0)==0x6E694D:
                born.append(20+tick)
        self.assertEqual(len(born),count)
        return born

    def test_seed(self):
        """逐毫秒定位着地、预警和超时的边界，正式施法采样以 20 毫秒起手。"""
        m = self.machine
        born=self.seed_times()
        self.assertEqual(born,[220,320,420,520,620])
        for age in [0,499,500,501]:
            m.write(m.flower+0x1E28,age)
            m.run(0x7D65BB,0x7D65D9,0x7D6736)
            self.assertEqual(m.events, [("state",0,18,0)] if age>=500 else [])
        duration=self.static[2]
        for age in [duration-3001,duration-3000,duration-1,duration]:
            m.write(m.flower+0x3018,duration)
            m.write(m.flower+0x3059,0)
            m.write(m.flower+0x1E28,age)
            end=m.run(0x7D651D,0x7D657A,0x7D6736,edi=0)
            self.assertEqual(bool(m.events), age>=duration-3000)
            self.assertEqual(end==0x7D657A, age>=duration)

    def test_render(self):
        """逐张解码两组左右向离屏 PNG，按原状态和动画时钟独立核对生命期，不推断未采样的花档。"""
        from test_ui_runtime import png
        files = [RENDER/"frames.json", RENDER/"charged.json"]
        if not any(path.exists() for path in files):
            self.skipTest("需要 fighter_nen_render_stages、fighter_nen_flower_blast_canvas 的离屏输出")
        rows = []
        for path in files:
            selected=[r for r in json.loads(path.read_text(encoding="utf8")) if r["skill"]==67]
            self.assertEqual({r["right"] for r in selected}, {True,False})
            for row in selected:
                row["source"]=path.name
                image = RENDER/row["file"]
                width,height,pixels=png(image)
                self.assertEqual((width,height),(854,480))
                self.assertLessEqual(row["pixels"],width*height)
                row["rgb_sha256"]=hashlib.sha256(b"".join(pixels)).hexdigest()
                rows.append(row)

        born = self.seed_times()
        landing=born[0]+500
        duration=self.static[2]
        trigger=6200
        life=self.timeline(OBJ+"blast.ani")[0]
        warning=self.timeline(MOB+"1-blast1.ani")[0]
        matched = {}
        for right in [False,True]:
            normal={r["ms"]:r for r in rows if r["source"]=="frames.json" and r["right"]==right}
            self.assertTrue({120,220,560,3300,3640,19000,24000}<=normal.keys())
            for t,r in normal.items():
                live=sum(b<=t for b in born) if t<landing+duration else 0
                self.assertEqual(r["objects"],[0,0,live],r)
                self.assertEqual(bool(r["pixels"]),bool(live),r)
            self.assertNotEqual(normal[4180]["rgb_sha256"],normal[19000]["rgb_sha256"])
            charged={r["ms"]:r for r in rows if r["source"]=="charged.json" and r["right"]==right}
            self.assertTrue({2500,4480,5400,6220,6340,10400}<=charged.keys())
            self.assertEqual(charged[4480]["objects"][0],1)
            self.assertEqual(charged[5400]["objects"],[0,0,len(born)])
            masks=[]
            for mask in range(1,1<<len(born)):
                stages=[(mask>>i)&1 for i in range(len(born))]
                if sum(stages)!=charged[6220]["objects"][2]:
                    continue
                ok,events=self.machine.order(stages)
                self.assertTrue(ok)
                launches=sorted(trigger+self.machine.delay(event[3])+warning
                                 for event in events if event[0]=="state" and event[2]==19)
                if all(r["objects"][2]==sum(t<start for start in launches)
                       and r["objects"][0]==sum(start<=t<start+life for start in launches)
                       for t,r in charged.items() if t>=trigger):
                    masks.append(dict(stages=stages, launches=launches))
            self.assertTrue(masks)
            candidates={tuple(m["launches"]) for m in masks}
            self.assertEqual(len(candidates),1)
            launches = list(candidates.pop())
            self.assertEqual(launches,[7000,7500,8000])
            matched[str(right)] = masks
            for t,r in charged.items():
                self.assertEqual(r["blast_age"],None if t<launches[0] else t-launches[0])
                if t<launches[0]:
                    self.assertEqual(r["objects"][1],0)
            self.assertTrue(any(r["objects"][1] for r in charged.values()))
            self.assertEqual(charged[10400]["objects"],[0,0,0])
            self.assertEqual(charged[10400]["pixels"],0)
            self.assertGreater(charged[7300]["pixels"],charged[7000]["pixels"])
            self.assertGreater(charged[7820]["pixels"],charged[7500]["pixels"])
        self.dump("frames",dict(exe_sha256=hashlib.sha256((ROOT/"raw-exe/DNF.exe").read_bytes()).hexdigest(),
            pvf_sha256=hashlib.sha256((ROOT/"dnf-client/Script.pvf").read_bytes()).hexdigest(),
            starts=born, first_landing=landing, timeout=landing+duration, candidate_occupancies=matched, samples=rows))


if __name__=="__main__":
    unittest.main()
