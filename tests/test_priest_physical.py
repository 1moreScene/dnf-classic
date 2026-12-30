"""执行同版原 EXE 计算，逐行核实共享近战的武器倍率与两类 15h 追加区。"""
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from mage_evidence import Archive, decode, registry
from priest_physical_resources import resources


class PriestPhysical(unittest.TestCase):
    """保留客户端 x86 原始字段、整数除法、x87 精度及串行化调用。"""

    @classmethod
    def setUpClass(cls):
        """原技能表、动作表和对象表来自本机 Script.pvf。"""
        cls.pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        cls.skills = {r['id']:r['path'] for r in registry(cls.pvf,'skill/priestskill.lst')}

    def levels(self, skill):
        """按每个模式自带的列数提取全部等级，不固定样例等级。"""
        raw = ' '.join(decode(self.pvf.read(self.skills[skill]))[1].split())
        tables = re.findall(r'\[level info\] (.*?) \[/level info\]', raw)
        self.assertGreaterEqual(len(tables),1)
        for table in tables:
            width,*nums = map(int,table.split())
            self.assertEqual(len(nums)%width,0)
            for i in range(0,len(nums),width):
                yield nums[i:i+width]

    def test_antiair_weapon(self):
        """7621E8 的 +644 原子类型依次索引五个单精度倍率。"""
        m = OriginalGameWindows()
        actor,vt = m.manager,m.manager+0x1000
        m.write(actor,vt)
        m.write(vt+0x644,m.stop+0x100)
        m.cpu.mem_write(m.stop+0x100,b'\x8b\x41\x04\xc3')
        for kind,scale in enumerate([.84,.74,.85,.89,.86]):
            m.write(actor+4,kind)
            m.cpu.reg_write(UC_X86_REG_ESI,actor)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-128)
            m.cpu.emu_start(0x7621c1,0x7621fb,count=30)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x7621fb)
            self.assertEqual(bytes(m.cpu.mem_read(m.stack-0x14,4)),struct.pack('<f',scale))

    def test_payload(self):
        """75DD21 与 762759 保留实际数据写入器，仅替换角色属性和有效等级查询。"""
        m=OriginalGameWindows()
        actor,vt,skill,data=[m.manager+0x1000*i for i in range(4)]
        m.write(actor,vt)
        m.write(vt+0x1dc,m.stop+0x100)
        m.write(0xfc5cac,128,data,0)
        columns=[]
        calls=[]

        def query(cpu,addr,size,user):
            """记录列下标、伤害类别与技能等级，并代入实际 SKL 表的对应值。"""
            if addr==m.stop+0x100:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),actor)
                cpu.reg_write(UC_X86_REG_EAX,0)
                return
            sp=cpu.reg_read(UC_X86_REG_ESP)
            i=m.read(sp+4)
            self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),skill)
            self.assertEqual(m.read(sp+8),level)
            self.assertEqual(m.read(sp+12),actor)
            calls.append((i,m.read(sp+16 if addr==0x4d9b00 else sp+24)))
            cpu.reg_write(UC_X86_REG_EAX,columns[i])

        for addr,n in [(m.stop+0x100,4),(0x4d9b00,16),(0x562690,32),(0x562760,24)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',n))
            m.cpu.hook_add(UC_HOOK_CODE,query,begin=addr,end=addr)
        for key,start,end in [(8,0x75dd21,0x75dde0),(11,0x762759,0x7627cb)]:
            rows=list(self.levels(key))
            self.assertGreaterEqual(len(rows),20)
            for level,values in enumerate(rows,1):
                columns[:]=values
                calls.clear()
                m.write(m.stack-0x10,level)
                for reg,value in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,skill),(UC_X86_REG_EAX,level),
                                  (UC_X86_REG_EDI,0 if key==8 else level),(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-256)]:
                    m.cpu.reg_write(reg,value)
                m.cpu.emu_start(start,end,count=900)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),end)
                if key==8:
                    self.assertEqual(calls,[(5,13),(4,0)])
                    payload=struct.pack('<ihhhiiiBh',values[4]*100//values[5],0,0,-1,0,0,100000,5,values[5]-100)
                else:
                    self.assertEqual(calls,[(2,13),(1,0)])
                    payload=struct.pack('<H',values[2])
                    sp=m.cpu.reg_read(UC_X86_REG_ESP)
                    self.assertEqual([m.read(sp+i*4) for i in range(13)],
                                     [24001,values[1],0,0,38,0,0,4,0,len(payload),data,0,0])
                self.assertEqual(m.read(0xfc5cb4),len(payload))
                self.assertEqual(bytes(m.cpu.mem_read(data,len(payload))),payload)

    def test_straight_and_upper(self):
        """原版 762DF6、76E6A0 分别写入直拳末击和勾拳，读取各模式的所有等级行。"""
        m=OriginalGameWindows()
        actor,vt,skill=[m.manager+0x1000*i for i in range(3)]
        m.write(actor,vt)
        m.write(vt+0x1dc,m.stop+0x100)
        m.write(vt+0x1a8,m.stop+0x110)
        m.write(vt+0x4b0,m.stop+0x120)
        updates={}
        calls=[]
        def boundary(cpu,addr,size,user):
            """只替换角色、技能查询、目标字段写入及运动参数入口，保留调用点整数除法与浮点运算。"""
            sp=cpu.reg_read(UC_X86_REG_ESP)
            ecx=cpu.reg_read(UC_X86_REG_ECX)
            arg=m.read(sp+4)
            if addr==m.stop+0x100:
                self.assertEqual(ecx,actor)
                cpu.reg_write(UC_X86_REG_EAX,arg)
            elif addr==m.stop+0x110:
                self.assertEqual(ecx,actor)
                cpu.reg_write(UC_X86_REG_EAX,actor+0x234)
            elif addr==m.stop+0x120:
                self.assertEqual(ecx,actor)
                updates['movement']=[m.read(sp+i*4) for i in range(1,7)]
            elif addr==0x402180:
                cpu.reg_write(UC_X86_REG_EAX,updates[ecx-actor])
            elif addr in (0x404540,0x46f2f0):
                updates[ecx-actor]=m.read(arg)
                if addr==0x46f2f0:
                    self.assertEqual(ecx,actor+0x334)
            else:
                self.assertEqual(ecx,skill)
                if addr==0x562570:
                    self.assertEqual(m.read(sp+8),actor)
                    value=static[arg]
                else:
                    self.assertEqual(m.read(sp+8),level)
                    self.assertEqual(m.read(sp+12),actor)
                    calls.append((arg,m.read(sp+(24 if addr==0x562690 else 16))))
                    value=row[arg]
                cpu.reg_write(UC_X86_REG_EAX,value & 0xffffffff)
        for addr,n in [(m.stop+0x100,4),(m.stop+0x110,0),(m.stop+0x120,24),(0x404540,4),
                       (0x46f2f0,4),(0x402180,0),(0x562570,8),(0x4d9b00,16),(0x562690,32)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',n))
            m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=addr,end=addr)
        for key,start,end in [(61,0x762df6,0x762ee0),(63,0x76e6a0,0x76e782)]:
            text=' '.join(decode(self.pvf.read(self.skills[key]))[1].split())
            static=list(map(int,re.search(r'\[static data\] (.*?) \[/static data\]',text)[1].split()))
            for level,row in enumerate(self.levels(key),1):
                calls.clear()
                updates.clear()
                m.write(m.stack-0x2c,level)
                for reg,value in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,skill),(UC_X86_REG_EAX,level),
                                  (UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-256)]:
                    m.cpu.reg_write(reg,value)
                m.cpu.emu_start(start,end,count=400)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),end)
                rate,fixed=(row[1],row[5]) if key==61 else (row[0],row[2])
                self.assertEqual(updates[0x244],(rate-100)&0xffffffff)
                self.assertEqual(struct.pack('<I',updates[0x234]),struct.pack('<f',fixed*100//rate))
                if key==61:
                    self.assertEqual(calls,[(1,13),(5,0),(3,13)])
                    self.assertEqual([updates[0x324],updates[0x32c]],static[2:4])
                    f32=struct.unpack('<f',struct.pack('<f',0.1))[0]
                    self.assertEqual(struct.pack('<I',updates[0x334]),struct.pack('<f',row[3]*f32))
                else:
                    self.assertEqual(calls,[(0,13),(2,0),(1,13)])
                    self.assertEqual(updates[0x32c],row[1])
                    self.assertEqual(updates['movement'],[0,static[0],static[0],0,static[1]&0xffffffff,1])

    def test_wave_and_resources(self):
        """确认 24001 的原虚表、单精度缩放常数与实际打包输入。"""
        m=OriginalGameWindows()
        self.assertEqual(m.read(0xd6aa34+0x374),0x5f81b0)
        self.assertEqual(bytes(m.cpu.mem_read(0xd6adc4,4)),struct.pack('<f',1/280))
        paths,tags=resources(self.pvf)
        by_id={r['id']:r['path'] for r in registry(self.pvf,'passiveobject/passiveobject.lst')}
        self.assertTrue({by_id[24001],by_id[24031]} <= paths)
        self.assertTrue({'PR_DATK','SUPPER_01','SAJAHU_SPREAD','PR_SCATCH','LSTRAIGHT','DUPPER'} <= tags)
        self.assertIn('character/priest/attackinfo/dashattacksmash.atk',paths)
        for path in paths:
            self.assertTrue(self.pvf.read(path),path)


if __name__=='__main__':
    unittest.main()
