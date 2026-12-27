"""本版 23043 原生直接命中和换跳顺序，重新执行粉末和星弹已有样本。"""
import json
import re
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP

from reference_mage_exe import enhanced_producer, powder_attack, powder_buff
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]


def enhanced_order():
    """从 68E780 完整入口运行到返回，隔离场景、接触、状态队列和计时器输入。"""
    m = OriginalSkills()
    obj, table, target = m.actor+0x1000, m.actor_table+0x1000, m.actor+0x6000
    pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
    sd = pvf.read('data/skill/mage.sd').decode('cp949')
    delay = int(re.search(r'`emm hit delay`\s+(\d+)',sd)[1])
    for slot, offset, code in ((0x98,0x3a00,'8b8100040000c3'),(0x9c,0x3a40,'8b8104040000c3'),
                              (0xa0,0x3a80,'8b8108040000c3'),(0xf0,0x3ac0,'8b810c040000c3'),
                              (0x88,0x3b00,'c20800'),(0x170,0x3b40,'c20400'),
                              (0x2a0,0x3b80,'c21400'),(0x48,0x3bc0,'b812000000c3')):
        m.write_i(table+slot,m.code+offset)
        m.cpu.mem_write(m.code+offset,bytes.fromhex(code))
    for address, code in ((0x4aae90,'c3'),(0x68c9f0,'c3'),(0xbc3b90,'c3'),
                          (0x4a8e70,'c3'),(0x46ff80,'c20c00'),(0x4faf50,'c3'),
                          (0x470250,'c3'),(0x402180,'8b01c3'),(0x68d8e0,'c3'),
                          (0x407070,'c20400'),(0x557bf0,'c3')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    events = []

    def callback(cpu,address,size,user):
        """+170、+2A0 只记录实参。原来两道时间门、控制席和跳数判断均在 68E780 内部执行。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xbc3b90:
            cpu.reg_write(UC_X86_REG_EAX,elapsed)
        elif address == 0x4a8e70:
            cpu.reg_write(UC_X86_REG_EAX,controller)
        elif address == 0x4faf50:
            assert [m.read_i(sp+n) for n in (4,8,16,20)] == [obj,target,1,1]
            events.append('hit')
        elif address == 0x68d8e0:
            events.append('select')
            cpu.reg_write(UC_X86_REG_EAX,target if found else 0)
        elif address == m.code+0x3b40:
            events.append('destroy')
        elif address == m.code+0x3b80:
            assert m.read_i(sp+4)==3
            events.append('state')

    m.cpu.hook_add(UC_HOOK_CODE,callback)
    for controller in [0,1]:
        for found in [0,1]:
            for count in [1,4]:
                for elapsed in [99,100,100+delay-1,100+delay]:
                    m.reset()
                    events.clear()
                    for offset,value in ((0,table),(0x7f4,3),(0x880,0),(0x90c,target),
                                         (0x934,100),(0x938,0),(0x8d0,count),(0x8d8,4),
                                         (0x8f4,100),(0x8f0,300)):
                        m.write_i(obj+offset,value)
                    for base,point in ((obj+0x910,[300,230,60]),(obj+0x91c,[500,231,40]),
                                       (obj+0x928,[500,231,40]),(target+0x400,[500,230,0,80])):
                        for i,value in enumerate(point):
                            m.write_i(base+4*i,value)
                    m.write_i(target,table)
                    m.write_i(0x10dd41c,1)
                    m.write_i(0x10dd418,delay)
                    m.call(0x68e780,[],receiver=obj)
                    yield controller,found,count,elapsed>=100,elapsed>=100+delay,list(events)


class WitchEnhanced(unittest.TestCase):
    """同一份指令重新读取当前 PVF，避免沿用历史 PVF 的全包哈希。"""

    def test_original_order(self):
        """直接命中、最后一次销毁、命中与换跳同帧、观察席都保留原调用顺序。"""
        rows = list(enhanced_order())
        self.assertEqual(len(rows),32)
        for ctrl,found,count,arrived,due,events in rows:
            expected = []
            if ctrl and arrived:
                expected.append('hit')
                if count == 4:
                    expected.append('destroy')
                elif due:
                    expected.extend(['select','state' if found else 'destroy'])
            self.assertEqual(events,expected)

    def test_existing_mage_rows(self):
        """当前脚本与历史样本逐项比较，覆盖两种粉末、实际附加槽和三档星弹生产者。"""
        baseline = json.loads((ROOT/'docs/pvf-script/evidence/noirpera-mage-native.json').read_bytes())
        for fn in (powder_buff,powder_attack,enhanced_producer):
            self.assertEqual(fn(),baseline[fn.__name__])

    def test_apc_slots(self):
        """核对 Ghoul 和 Mami 的快捷栏、装备、AI 返回名和按键映射。"""
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        for name,weapon,skill,level in [('ghoul',34250,90,15),('mami',34247,100,11)]:
            base = 'aicharacter/_weresist/magician/'+name+'/'
            text = pvf.read(base+'body.aic').decode('cp949')
            quick = re.search(r'\[quick skill\]([^\[]*)',text)[1]
            self.assertEqual(list(map(int,quick.split()))[6:8],[skill,level])
            self.assertEqual(int(re.search(r'\[equipment\]\s+(\d+)',text)[1]),weapon)
            stream = re.search(r'\[key stream\]([^\[]*)',text)[1]
            actions = dict(re.findall(r'`([^`]+)`\s+`([^`]+)`',stream))
            keys = [k for k,path in actions.items() if path.lower()=='f.key']
            self.assertTrue(keys)
            self.assertIn('`f`',pvf.read(base+'key/f.key').decode('cp949'))
            returns = set()
            for f in pvf.by_path:
                if f.startswith(base+'ai/') and f.endswith('.ai'):
                    returns.update(re.findall(r'\[return str\]\s*`([^`]+)`',pvf.read(f).decode('cp949')))
            self.assertEqual(any(k in returns for k in keys),name=='mami')


if __name__ == '__main__':
    unittest.main()
