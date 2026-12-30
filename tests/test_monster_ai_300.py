"""剩余攻击槽的原程序边界、动作发令和战斗更新回归。"""
import json
import os
import re
import sys
import unittest
from pathlib import Path
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine
import test_ridge_slots

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from audit_monster_ai_300 import WORK, registry, remaining, table, DOC


class AttackSlots(unittest.TestCase):
    """用原虚表、原参数及真实选招器区分状态入口与普通攻击概率。"""

    def test_dog(self):
        """执行 CNDog 初始化的 D0 和两个距离写入，再从 +194 运行至追咬后的下一个分支。"""
        source = registry.original_monster_archive()
        dogs = [r for r in table(DOC / "monster-behavior.tsv") if r[2] == "CNDog"]
        self.assertEqual({int(r[0]) for r in dogs}, {1073, 1074, 1075, 1076, 55006})
        for row in dogs:
            doc = source.read(row[1]).decode("cp949", "replace")
            values = list(map(int, doc.split("[int data]")[1].split("[")[0].split()))
            chance = values[0]
            for draw, frame, state, x, y, local, accepted in [
                (chance-1, 3, 4, 49, 9, True, True), (chance, 3, 4, 49, 9, True, False),
                (0, 3, 4, 50, 9, True, False), (0, 3, 4, 49, 10, True, False),
                (0, 2, 4, 49, 9, True, False), (0, 3, 3, 49, 9, True, False),
                (0, 3, 4, 49, 9, False, False)
            ]:
                m = PassiveActionMachine()
                vt = int(row[4], 16)
                m.write(m.obj, vt)
                m.write(m.obj+0x208, m.slots, m.slots+len(values)*4)
                m.write(m.slots, *values)
                m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.run(0x8754E0, 0x87550D)
                self.assertEqual([m.read(m.obj+k) for k in (0x3008,0x3010,0x300C)], [chance,50,10])
                test_ridge_slots.RidgeSlots.target(self, m, 0, frame, state, x, y)
                for address, count, record, result in [
                    (0x50D200,0,0,0), (0x402180,0,0,0), (0x92B830,0,0,draw),
                    (0x4A8E70,0,0,int(local)), (0x407070,1,1,0),
                    (m.read(vt+0x56C),2,2,0), (m.read(vt+0x2A0),5,5,0),
                    (m.read(vt+0x2A4),0,0,0), (0xC5ABE3,0,0,0)
                ]:
                    m.stub(address,count,record,result=result)
                m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.run(m.read(vt+0x194),0x875D22)
                test_ridge_slots.RidgeSlots.requests(self, m, [1] if accepted else [])
                self.assertEqual([a for pc, _, a in m.log if pc == m.read(vt+0x56C)],
                                 [[24,1]] if accepted or not local else [])

    def test_thief(self):
        """直接运行共享的 87C240，验证 4A69C0 返回 4 时不后退，严格大于三秒才申请状态。"""
        entries = {int(r[0]):int(r[4],16) for r in table(DOC/"monster-behavior.tsv") if r[2] in
                   ("CNThiefFemale", "CNThiefGhostRunner")}
        self.assertEqual(entries.keys(), {1071,50087})
        for vt in entries.values():
            for state, direction, ms, local, yes in [
                (0,0,3000,1,False),(0,1,3001,1,True),(0,4,3001,1,False),
                (8,0,3001,1,False),(0,0,3001,0,False),(0,0,3001,1,True)
            ]:
                m=PassiveActionMachine()
                m.write(m.obj,vt)
                self.assertEqual(m.read(vt+0x6C8),0x87C240)
                self.assertEqual(m.read(vt+0x678),0x87ABD0)
                self.assertEqual(m.read(vt+0xE8),0x4A69C0)
                for pc, count, record, result in [
                    (0x4A69C0,0,0,direction), (0x402180,0,0,state), (0xBC3B90,0,0,ms),
                    (0x4A8E70,0,0,local), (0x407070,1,1,0), (m.read(vt+0x2A0),5,5,0),
                    (m.read(vt+0x2A4),0,0,0), (0x557BF0,0,0,0), (0xBC3C70,0,0,0),
                    (0xBC3BF0,2,0,0), (0x5017A0,0,0,0)
                ]:
                    m.stub(pc,count,record,result=result)
                m.call(0x87C240,m.obj)
                test_ridge_slots.RidgeSlots.requests(self,m,[4] if yes else [])
                self.assertEqual(sum(pc==0xBC3BF0 for pc,_,_ in m.log),
                                 int(state==0 and direction!=4 and ms>3000))

    def test_counter_gate(self):
        """在原对象上验证 +0D 与生命门 +0C 独立，重复无色不重复说话。"""
        for row in table(DOC/"monster-behavior.tsv"):
            if row[2] not in ("CNThiefFemale", "CNThiefGhostRunner"):
                continue
            m=PassiveActionMachine()
            vt=int(row[4],16)
            m.write(m.obj,vt)
            m.write(m.obj+0x2ACC, m.slots, m.slots+20)
            m.write(m.slots+12, 0x101)
            m.cpu.reg_write(UC_X86_REG_ECX,m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
            for pc,count in [(0xC5ABCD,0),(0x403410,2),(0x509FB0,3)]:
                m.stub(pc,count)
            m.stub(m.read(vt+0x56C),2,2)
            m.run(0x87AFF0,0x87B08C)
            self.assertEqual(m.read(m.slots+12),1)
            for _ in range(2):
                m.call(0x87ABD0,m.obj,0,0,0)
            self.assertEqual(m.read(m.slots+12),0x101)
            self.assertEqual([a for pc,_,a in m.log if pc==m.read(vt+0x56C)], [[24,2]])

    def test_chase(self):
        """直接跑 879E60、87BC60 与 87B9E0，检查独立随机偏移、严格时钟、距离和控制端。"""
        source = registry.original_monster_archive()
        count = 0
        for row in table(DOC / "monster-behavior.tsv"):
            if int(row[0]) not in (1069,1070,1072,50084,50092,50093,50505,50506,55012):
                continue
            count += 1
            vt = int(row[4],16)
            doc = source.read(row[1]).decode("cp949","replace")
            data = list(map(int,doc.split("[int data]")[1].split("[")[0].split()))
            self.assertEqual(data[2], 10 if int(row[0]) in (1070,50092,50093,50506) else 0)
            m = PassiveActionMachine()
            m.write(m.obj,vt)
            m.write(m.obj+0x208,m.slots,m.slots+4*len(data))
            m.write(m.slots,*data)
            m.stub(0xBC3C70,0)
            m.stub(0xBC3BF0,2)
            m.stub(0x92B830,0,result=1999)
            m.call(0x879E60,m.obj)
            self.assertEqual([m.read(m.obj+x) for x in (0x3038,0x3070,0x3074)],
                             [data[0]+999,data[1]+999,data[2]])
            self.assertEqual(sum(pc==0x92B830 for pc,_,_ in m.log),2)
            for distance,control,yes in [(50,1,False),(49,0,False),(49,1,True)]:
                m=PassiveActionMachine()
                m.write(m.obj,vt)
                m.write(m.obj+0x2430,m.custom)
                m.write(m.obj+0x303C,1)
                self.assertEqual(m.read(vt+8),0x408580)
                for pc,count_args,record,result in [
                    (0x408580,2,2,distance),(0x4A8E70,0,0,control),
                    (m.read(vt+0x618),1,1,0),(0x407070,1,1,0),
                    (m.read(vt+0x2A0),5,5,0),(m.read(vt+0x2A4),0,0,0),(0x557BF0,0,0,0)
                ]:
                    m.stub(pc,count_args,record,result=result)
                m.cpu.reg_write(UC_X86_REG_ECX,m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
                m.run(0x87B9E0,0x87BB25 if distance==50 else 0x87BA90)
                test_ridge_slots.RidgeSlots.requests(self,m,[2] if yes else [])
                self.assertEqual([a for pc,_,a in m.log if pc==m.read(vt+0x618)],[[4]] if yes else [])
            if not data[2]:
                continue
            from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBX
            for delay,draw,state,target,end in [(0,0,0,1,0x87BE2F),(1,9,0,1,0x87BCD2),
                    (1,10,0,1,0x87BE1F),(1,0,8,1,0x87BE2F),(1,0,0,0,0x87BE19)]:
                m=PassiveActionMachine()
                m.write(m.obj,vt)
                m.write(m.obj+0x2430,target)
                m.write(m.obj+0x3070,data[1],data[2])
                m.stub(m.read(vt+0x23C),0,result=state)
                m.stub(0xBC3B90,0,result=data[1]+delay)
                m.stub(0x92B830,0,result=draw)
                for reg,value in [(UC_X86_REG_ESI,m.obj),(UC_X86_REG_EBX,0),(UC_X86_REG_ESP,m.stack)]:
                    m.cpu.reg_write(reg,value)
                m.run(0x87BC60,end)
        self.assertEqual(count,9)

    def test_huntress(self):
        """7F5770 只打开原槽三，校验职业零合法，过期和两个时钟的等号方向不同。"""
        vt=next(int(r[4],16) for r in table(DOC/"monster-behavior.tsv") if r[0]=="1091")
        m=PassiveActionMachine()
        m.write(m.obj,vt)
        self.assertEqual([m.read(vt+x) for x in (0x194,0x238,0x688,0x6AC,0x6EC,0x6F4)],
                         [0x7F7310,0x7F8BF0,0x7F56D0,0x7F7650,0x7F7490,0x7F6660])
        m.call(0x7F56D0,m.obj)
        self.assertEqual(m.read(m.obj+0x3040),0xffffffff)
        self.assertEqual(m.read(m.obj+0x304C)&255,0)
        m.call(0x7F5770,m.obj)
        self.assertEqual(m.read(m.obj+0x304C)&255,1)
        for active,job,now,control,yes in [(1,0,300,1,False),(1,0,301,1,True),
                (1,5,3000,1,True),(1,5,3001,1,False),(1,-1,301,1,False),
                (0,0,301,1,False),(1,0,301,0,False)]:
            m=PassiveActionMachine()
            m.write(m.obj,vt)
            m.write(m.obj+0x303C,active<<8,job&0xffffffff,3000,300)
            m.write(m.obj+0x208,m.slots,m.slots+12)
            m.write(m.slots,3000,300,700)
            for pc,count_args,record,result in [
                (0x7F5CF0,0,0,0),(0x4A8E70,0,0,control),(0xBC3B90,0,0,now),
                (0x92B830,0,0,333),(0x407070,1,1,0),(m.read(vt+0x2A0),5,5,0),
                (m.read(vt+0x2A4),0,0,0),(0x557BF0,0,0,0)
            ]:
                m.stub(pc,count_args,record,result=result)
            m.cpu.reg_write(UC_X86_REG_ECX,m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
            m.run(0x7F7310,0x7F742A)
            test_ridge_slots.RidgeSlots.requests(self,m,[4] if yes else [])
            if yes:
                self.assertEqual(m.read(m.obj+0x3048),now+300+(700-300)%333)

    def test_huntress_hit(self):
        """从 +268 实际调用 +6EC，检查成功后清标志和状态 17 参数，失败时不能把槽 3 直接改成 4。"""
        vt=next(int(r[4],16) for r in table(DOC/"monster-behavior.tsv") if r[0]=="1091")
        # 角色接口分别提供 111h 匹配、可抓、当前状态和职业。其余参数由 7F7490 自己组装。
        inputs=[(0,1,1,1,0,0,j) for j in range(6)]
        inputs.extend([(1,1,1,1,0,0,2),(0,0,1,1,0,0,2),(0,1,0,1,0,0,2),
                       (0,1,1,0,0,0,2),(0,1,1,1,5,0,2),(0,1,1,1,0,17,2)])
        for stuck,local,character,eligible,state,pending,job in inputs:
            m=PassiveActionMachine()
            m.write(m.obj,vt)
            m.call(0x7F5770,m.obj)
            target=m.obj+0x11000
            m.write(target,target+0x100,job)
            for offset,count,result in [(0x2C,1,character),(0x30C,2,eligible),(0x23C,0,state),
                                        (0x5D4,0,target+4),(0x40,0,0x111),(0x44,0,11),(0xC4,1,0)]:
                address=m.stop+0x900+offset
                m.write(target+0x100+offset,address)
                m.stub(address,count,count,result=result)
            from unicorn import UC_HOOK_CODE
            args=[]
            def capture(cpu,pc,size,context):
                """407070 的源是重复使用的栈变量，必须在调用当下读出值。"""
                args.append(m.read(m.read(cpu.reg_read(UC_X86_REG_ESP)+4)))
            m.cpu.hook_add(UC_HOOK_CODE,capture,begin=0x407070,end=0x407070)
            for pc,n,result in [(m.read(vt+0x23C),0,8),(0x402180,0,3),(0x4A8E70,0,local),
                   (0xC5BA03,0,target),(m.read(vt+0x2A8),0,pending),(m.read(vt+0xCC),0,1),
                   (0x449870,0,0),(0x407070,1,0),(m.read(vt+0x2A0),5,0),
                   (0x557BF0,0,0),(0x507FA0,3,0)]:
                m.stub(pc,n,n,result=result)
            m.call(m.read(vt+0x268),m.obj,target,0,stuck)
            self.assertEqual(m.read(m.obj+0x304C)&255,stuck)
            expected=not stuck and local and character and eligible and state==0 and pending!=17
            self.assertEqual(args,[0x111,11,job] if expected else [])
            self.assertEqual([a[0] for pc,_,a in m.log if pc==m.read(vt+0x2A0)],[17] if expected else [])
            self.assertEqual([a for pc,_,a in m.log if pc==0x507FA0],[[target,0,stuck]])

    def test_huntress_binding(self):
        """7F6660 在绑定目标和保存职业之间另查对象类型与高度。执行六组真实的 +6F0 职业偏移。"""
        from unicorn import UC_HOOK_CODE
        import struct
        vt=next(int(r[4],16) for r in table(DOC/"monster-behavior.tsv") if r[0]=="1091")
        for job,(dx,dz) in enumerate([(34,12),(52,5),(44,32),(40,2),(40,17),(44,20)]):
            for direction,z,valid in [(0,0,1),(1,0,1),(1,1,1),(0,0,0)]:
                m=PassiveActionMachine()
                m.write(m.obj,vt)
                m.write(m.slots,0x111,11,job)
                m.write(m.custom,0,m.slots,m.slots+12)
                t=m.obj+0x11000
                m.write(t,t+0x100,job)
                for offset,n,value in [(0x2C,1,valid),(0x98,0,100),(0x9C,0,200),(0xA0,0,z),(0x5D4,0,t+4)]:
                    pc=m.stop+0x900+offset
                    m.write(t+0x100+offset,pc)
                    m.stub(pc,n,n,result=value)
                for pc,n,value in [(0xC5B4EB,0,0),(0x51CC50,2,t),(0xC5BA03,0,t),
                                   (m.read(vt+0xCC),0,direction),(0x404540,1,0),
                                   (0x438B60,0,0),(0xC5C294,0,0),(m.read(vt+0x8C),3,0)]:
                    if pc!=0x404540:
                        m.stub(pc,n,n,result=value)
                values=[]
                def capture(cpu,pc,size,context):
                    """浮点写入接口按地址传值，保留原指令产生的三个坐标。"""
                    p=m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
                    values.append(struct.unpack("<f",cpu.mem_read(p,4))[0])
                m.cpu.hook_add(UC_HOOK_CODE,capture,begin=0x404540,end=0x404540)
                m.stub(0x404540,1,1)
                m.write(m.stack,m.stop,17,m.custom)
                m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
                m.cpu.reg_write(UC_X86_REG_ECX,m.obj)
                m.run(0x7F6660,0x7F67BE)
                self.assertEqual([a for pc,_,a in m.log if pc==0x51CC50],[[0x111,11]])
                self.assertEqual(m.read(m.obj+0x3040),job)
                self.assertEqual(m.read(m.obj+0x3024),t if valid and z==0 else 0)
                if not valid or z>0:
                    self.assertEqual(values,[])
                    continue
                self.assertEqual([m.read(m.obj+x) for x in (0x302C,0x3030,0x3034)],[100,200,0])
                self.assertEqual(values,[100-dx if direction else 100+dx,201,dz])

    def test_huntress_release(self):
        """7F5CF0 在受体所控端提交状态 9，动作结束或目标死亡后本体转 18，释放动作播完回 0。"""
        vt=next(int(r[4],16) for r in table(DOC/"monster-behavior.tsv") if r[0]=="1091")
        for state,actor,local,done,hp,requests in [
                (17,0,1,0,1,[9]),(17,0,0,0,1,[]),(17,5,1,0,1,[]),
                (17,5,1,1,1,[18]),(17,5,1,0,0,[18]),(17,9,1,0,1,[]),
                (17,9,0,1,1,[18]),(18,0,1,0,1,[]),(18,0,1,1,1,[0])]:
            m=PassiveActionMachine()
            t=m.obj+0x11000
            m.write(m.obj,vt)
            m.write(m.obj+0x3024,t)
            m.write(m.obj+0xD8,m.custom)
            m.write(m.custom+0x168,done*32)
            m.write(t,t+0x100)
            for offset,n,v in [(0x23C,0,actor),(0xC4,1,0),(0x2A0,5,0),(0x2A4,0,0),
                               (0x384,0,t+4),(0x2F4,1,0),(0x2FC,2,0),(0xA0,0,0),
                               (0x98,0,100),(0x8C,3,0),(0xC8,1,0)]:
                pc=m.stop+0x900+offset
                m.write(t+0x100+offset,pc)
                m.stub(pc,n,n,result=v)
            for pc,n,v in [(0x50D200,0,0),(m.read(vt+0x23C),0,state),(m.read(vt+0x2A0),5,0),
                           (0x402180,0,hp),(0x4A8E70,0,local),(0x449870,0,0),
                           (m.read(vt+0xCC),0,1),(m.read(vt+0x9C),0,201),(m.read(vt+0x118),4,0)]:
                m.stub(pc,n,n,result=v)
            m.call(0x7F5CF0,m.obj)
            self.assertEqual([a[0] for pc,_,a in m.log if pc in (m.read(vt+0x2A0),m.read(t+0x3A0))],requests)
            if 9 in requests:
                self.assertIn((m.read(t+0x3A0),t,[9,0,3,0,0]),m.log)
            if state==17 and actor==9:
                self.assertIn((m.read(t+0x18C),t,[100,200,0]),m.log)

    def test_huntress_exit(self):
        """运行状态 18 和原槽 4 的退出分派，拦截创建接口核对职业、参数、控制权和生命写回。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI
        row=next(r for r in table(DOC/"monster-behavior.tsv") if r[0]=="1091")
        vt=int(row[4],16)
        src=registry.original_monster_archive()
        doc=src.read(row[1]).decode("cp949","replace")
        d=list(map(int,doc.split("[int data]")[1].split("[")[0].split()))
        self.assertEqual(len(d),18)
        for previous,slot,job,control in [(18,0,0,1),(8,3,0,1),(8,4,1,0)]+[(8,4,j,1) for j in range(-1,7)]:
            m=PassiveActionMachine()
            m.write(m.obj,vt)
            m.write(m.obj+0x208,m.slots,m.slots+len(d)*4)
            m.write(m.slots,*d)
            m.write(m.obj+0x3040,job)
            for offset,n,result in [(0x2D4,1,m.custom),(0x2CC,13,0),(0x2DC,16,0),(0x40C,3,0),
                                    (0x240,0,700),(0xCC,0,1),(0xA0,0,7),(0x9C,0,220),
                                    (0x98,0,360),(0x1D0,0,100)]:
                m.stub(m.read(vt+offset),n,n,result=result)
            m.stub(0x402180,0,result=previous if previous==18 else slot)
            m.stub(0x4A8E70,0,result=control)
            m.stub(0xBC3B90,0,result=4000)
            m.stub(0x4FC970,3,3,result=0)
            m.stub(0x92B830,0,result=17)
            m.stub(0x4F2E70,1,1)
            m.cpu.reg_write(UC_X86_REG_ECX,m.obj)
            m.cpu.reg_write(UC_X86_REG_ESI,m.obj)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
            m.run(0x7F8BF0 if previous==18 else 0x7F8CA8,0x7F9038)
            effects=[args for pc,_,args in m.log if pc in [m.read(vt+x) for x in (0x2CC,0x2DC,0x40C)]]
            words=[args[0] for pc,_,args in m.log if pc==0x4F2E70]
            if previous==18:
                self.assertEqual((m.read(m.obj+0x303D)&255,m.read(m.obj+0x3044),m.read(m.obj+0x3048)),
                                 (1,4000+d[0],4000+d[1]))
            if previous!=8 or slot!=4 or not control or job not in range(6):
                self.assertEqual(effects,[])
                continue
            self.assertEqual(len(effects),1)
            args=effects[0]
            if job in (0,1,3):
                self.assertEqual(args[0],{0:20019,1:21002,3:23008}[job])
                self.assertEqual(args[1],d[{0:5,1:8,3:11}[job]])
                self.assertEqual(args[3:8],{0:[0,80,0,0,4],1:[0,70,0,63,4],3:[0,68,0,30,4]}[job])
                self.assertEqual(words,{0:d[6:8],1:[],3:d[12:17]}[job])
                if job!=3:
                    self.assertEqual(m.read(m.custom+0x59),d[4 if job==0 else 9])
                    ref=next(a[0] for pc,_,a in m.log if pc==m.read(vt+0x2D4))
                    path=bytes(m.cpu.mem_read(ref,64)).decode('utf-16-le','replace').split(chr(0))[0]
                    self.assertTrue(src.read("monster/wraith/"+path.lower()))
            elif job in (2,5):
                self.assertEqual(args[:8],[60002,100,d[10],360,220,7,1,1])
                self.assertEqual(args[9:],[8,65535,0,1,0,0,0])
                self.assertEqual(bytes(m.cpu.mem_read(args[8],8)),bytes([42,0,42,0,57,0,0,2]))
            else:
                self.assertEqual(args,[700-d[17],1,0])
                self.assertEqual(m.read(m.obj+0x3044),4000)

    def test_hall_team(self):
        """87475C 构造、4954EE 地图登记、8742C0 模式零的三次写入，区分在此之前已经被击毁的市政厅。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI
        vt = next(int(r[4],16) for r in table(DOC/"monster-behavior.tsv") if r[0]=="1093")
        for elapsed,mode,state,expected in [(333,0,0,100),(334,0,0,101),(334,0,8,100),(334,25,0,100)]:
            m = PassiveActionMachine()
            m.write(m.obj,vt)
            self.assertEqual(m.read(vt+0x60C),0x8742B0)
            m.write(m.obj+0x22DC,mode)
            m.write(m.obj+0x2668,0)
            m.cpu.reg_write(UC_X86_REG_ESI,m.obj)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
            m.run(0x874756,0x874762)
            self.assertEqual(m.call(m.read(vt+0x1D0),m.obj),101)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
            m.run(0x4954EC,0x4954FB)
            self.assertEqual(m.call(m.read(vt+0x1D0),m.obj),100)
            m.stub(0xBC3B90,0,result=elapsed)
            m.stub(0x402180,0,result=state)
            m.stub(0xBC3C70,0)
            m.stub(0xBC3BF0,2)
            m.stub(0x50B180,0)
            m.stub(m.read(vt+0x6DC),0)
            m.stub(m.read(vt+0x618),1)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
            m.run(0x5018D5,0x501948)
            self.assertEqual(m.call(m.read(vt+0x1D0),m.obj),expected)
            self.assertEqual([this for pc,this,_ in m.log if pc==0xBC3BF0],
                             [m.obj+0x3060] if expected==101 else [])

    def test_map_commands(self):
        """原 MAP 的布置参数不能直接充当攻击号。出现新的发令标签或 ACT 引用时重新追查。"""
        from collections import Counter
        archive = registry.original_monster_archive()
        files, modes = Counter(), Counter()
        for path in archive.by_path:
            if not path.endswith((".map", ".dgn")):
                continue
            files[Path(path).suffix] += 1
            text = archive.read(path).lower()
            self.assertIsNone(re.search(
                rb"\[(?:attack_command|set action|change action file|send message|do behavior|"
                rb"trigger|attack action)\]|`[^`\r\n]+\.act`", text), path)
            for part in re.findall(rb"\[monster specific ai\](.*?)\[/monster specific ai\]", text, re.S):
                modes.update(re.findall(rb"`(\[.*?\])`", part))
        self.assertEqual(files, {".map":1908, ".dgn":78})
        self.assertEqual(modes, {b"[normal]":10815, b"[zone defence]":19, b"[roaming]":4})

    def test_recipients(self):
        """逐条检查写入对象，END 写来源。保存目标、召唤者和完成回调不能按同号外推。"""
        from collections import Counter
        from audit_monster_ai_300 import RECIPIENTS
        rows = table(RECIPIENTS)
        self.assertEqual(Counter(r[3] for r in rows), {"[SET ACTION] [ATTACK]":480, "[ATTACK_COMMAND]":28})
        self.assertEqual(Counter(r[6] for r in rows), {
            "来源":450, "按编号选择":48, "完成回调":4, "未找到选择该组的指令":4,
            "召唤者，未见来源登记":1, "已保存目标":1,
        })
        for row in rows:
            routes = json.loads(row[7])
            if row[5] == "END":
                self.assertTrue(all(r[6] == "来源" for r in routes if r[1] != "CASTING"))
            if row[6] == "已保存目标":
                self.assertEqual((json.loads(row[1]), row[4], routes[0][4]), ([8664], "0", [56117]))
            if row[6] == "召唤者，未见来源登记":
                self.assertEqual(json.loads(row[1]), [])
        cast = next(r for r in rows if r[0].endswith("/tispone/action/castoverkill.act"))
        self.assertEqual(cast[1:7],["[61348]", "1", "[SET ACTION] [ATTACK]", "4", "NOW", "完成回调"])

    def test_evidence(self):
        """复核表的主键、四档、双向回放、同帧销毁和证据分类。不能由指定播放推断开放。"""
        from audit_monster_ai_300 import REPORT, HEADER
        from collections import Counter
        expected=remaining()
        data=table(REPORT)
        self.assertEqual(len(data),300)
        self.assertEqual(Counter(r[4] for r in data),{"脚本":180,"原生":120})
        self.assertEqual([(int(r[0]),int(r[2])) for r in data],list(expected))
        self.assertEqual({(int(r[0]),int(r[2])) for r in data if r[5]=="专项场景自行进入"},
                         {(1075,1),(1091,4),(55009,2)})
        self.assertEqual(sum(r[5]=="隔离发令进入状态8" for r in data),50)
        self.assertEqual(sum(r[5]=="四档本体闭包外" for r in data),112)
        self.assertEqual([(r[0],r[2]) for r in data if r[5]=="当前动作跳过施放完成组"], [("61348","4")])
        repeats=[]
        for r in data:
            self.assertEqual(len(r),len(HEADER))
            key=int(r[0]),int(r[2])
            line,old=expected[key]
            self.assertEqual(int(r[3]),line)
            self.assertEqual(r[7:13],old[4:10])
            self.assertEqual(len(r[12]),4)
            case,plays=json.loads(r[29])
            self.assertEqual(case[3],key[0])
            self.assertEqual(len(plays),2)
            if key == (61348,4):
                self.assertTrue(all(8086 in v["objects"] for v in plays))
            if r[5] in ("四档本体闭包外","当前动作跳过施放完成组"):
                self.assertEqual(json.loads(r[21]),[None]*4)
                self.assertEqual(json.loads(r[24]),[])
            if r[5]=="隔离发令进入状态8":
                self.assertTrue(any(v[1]=="状态8" and v[3]==[8,key[1]] for v in json.loads(r[26])))
            if not all(v["exited"] for v in plays):
                self.assertTrue(json.loads(r[28]))
                repeats.append(key)
            if 61129<=key[0]<=61133 and key[1]==1:
                self.assertTrue(all(8603 in v["objects"] and v["ms"]==0 for v in plays))
        self.assertEqual(len(repeats),10)


if __name__=="__main__":
    unittest.main()
