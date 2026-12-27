"""23062 的受体附加状态，原六次装入、绘制、重播与销毁指令。"""
from pathlib import Path
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EAX
from reference_skill_exe import OriginalSkills
from reference_pvf import Archive
from reference_ani import parse

ROOT = Path(__file__).resolve().parents[1]


class WitchRasaRender(unittest.TestCase):
    """只注入外部时间、受体、空白动画容器和显示接口，保留原异步时钟与分支。"""

    def test_six_layers(self):
        """前后批的绘制坐标、方向、六次重启和 100 毫秒乘法淡出。"""
        m = OriginalSkills()
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        obj, actor, table = m.actor + 0x1000, m.actor, m.actor_table
        frame, first = m.actor + 0x5000, m.actor + 0x1800
        entries = m.actor + 0x3100
        nodes = [first + 0x200*i for i in range(6)]
        fmt = bytes(m.cpu.mem_read(0xd48e00, 180)).decode('utf-16-le').split('\0')[0]
        self.assertEqual(fmt, 'PassiveObject/Character/Mage/Animation/FluoreRasa/Hold%d-%d.ani')
        m.write_i(table+0xf0, m.code+0x4000)
        m.write_i(table+0x23c, m.code+0x4010)
        for adr, code in ((m.code+0x4000, '8b4140c3'), (m.code+0x4010, '8b4144c3'),
                          (0x401e80,'c3'), (0xb305f0,'c3'),
                          (0xade260,'8bc1c20c00'), (0xadabe0,'c3'), (0xad9230,'c21000'),
                          (0x578ea0,'c3'), (0xc5ba03,'8b442404c3'), (0x4a8e70,'31c0c3'),
                          (0xad9bc0,'c20400'), (0xad79d0,'c20800')):
            m.cpu.mem_write(adr,bytes.fromhex(code))
        built, draw, reset, alpha, removed = [], [], [], [], []

        def record(cpu, address, size, user):
            """拦截分配、字符串格式化以及显示末端，记录原指令提交的实参。"""
            sp, this = cpu.reg_read(UC_X86_REG_ESP), cpu.reg_read(UC_X86_REG_ECX)
            if address == 0x401e80:
                cpu.reg_write(UC_X86_REG_EAX,nodes[len(built)])
            elif address == 0xb305f0:
                self.assertEqual(m.read_i(sp+8),0xd48e00)
                built.append((m.read_i(sp+12),m.read_i(sp+16)))
            elif address == 0xad9230:
                draw.append((this,m.read_i(sp+8),m.read_i(sp+12),m.read_i(sp+16)))
            elif address == 0xad9bc0:
                reset.append((this,m.read_i(sp+4)))
            elif address == 0xad79d0:
                alpha.append((this,(m.read_i(sp+8)>>24)&255))
            elif address == 0x4712a0:
                removed.append(m.read_i(sp+4))

        m.cpu.hook_add(UC_HOOK_CODE,record)
        for height,group in [(100,1),(101,2),(200,2),(201,3)]:
            m.reset()
            built.clear()
            removed.clear()
            for offset, value in [(0,0xdc5344),(4,actor),(0x38,actor),(0x50,1),(0x9c,-1)]:
                m.write_i(obj+offset,value)
            m.write_i(entries+4,entries+16)
            m.write_i(entries+8,entries+20)
            m.write_i(entries+16,obj)
            m.write_i(actor+0x40,height)
            m.write_i(actor+0x44,3)
            for node in nodes:
                m.write_i(node+0x60,frame)
                m.write_i(node+0x64,frame+0x8c)
            m.write_i(frame+0x1c,0xff000000)
            for index in range(1,7):
                frames = parse(pvf.read((fmt % (group,index)).lower()))['frames']
                timing = [next((v['value']['value'] for v in f['parameters'] if v['code']==12),0)
                          for f in frames]
                self.assertEqual(timing,[70,70,0 if index==1 else 70])
            m.write_i(0x1164310,0)
            m.write_i(frame+0x2c,frame+0x2c+timing[0])
            m.call(0x5d74f0,[500],receiver=obj)
            m.call(m.read_i(0xdc5344+0x1c),[],receiver=obj)
            self.assertEqual(built,[(group,i+1) for i in range(6)])
            self.assertEqual(m.read_i(obj+0x7c),-430)
            for now in [0,69,70,140,209,210,499,500,510,560,609,610]:
                draw.clear()
                reset.clear()
                alpha.clear()
                m.write_i(m.attributes+0x20,now)
                m.write_i(first+0x168,0x20 if 140<now<=500 else 0)
                if now==510:
                    m.write_i(actor+0x44,4)
                m.call(m.read_i(0xdc5344+4),[],receiver=obj)
                self.assertEqual(reset,[(node,1) for node in nodes] if now==500 else [])
                self.assertEqual(removed,[0] if now==610 else [])
                for front in [0,1]:
                    m.call(0x5797d0,[front,400,200,front],receiver=entries)
                if removed:
                    self.assertEqual(draw,[])
                    break
                self.assertEqual(draw,[(node,400,200-height//2,0) for node in nodes])
                rate = {560:127,609:2}.get(now)
                self.assertEqual(alpha,[(node,rate) for node in nodes] if rate else [])


if __name__ == '__main__':
    unittest.main()
