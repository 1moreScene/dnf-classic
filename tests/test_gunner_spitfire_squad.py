"""同版 x86 散弹枪、强制和黑玫瑰取列与封包。只提供角色、技能存取器和网络边界。"""
import hashlib
import math
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
from item_script_research import registry


def values(text, tag):
    """按原段落读取整数，不从技能说明倒推。"""
    return list(map(int, text.split("[" + tag + "]", 1)[1].split("[/" + tag + "]", 1)[0].split()))


class SpitfireSquad(unittest.TestCase):
    """x86 执行原 4F2E70、5E0940、5C42C0，按 SKL 核对管理者、成员和发射体。"""

    @classmethod
    def setUpClass(cls):
        """校验项目 PVF 对应的三个技能入口，普通最大等级不包含觉醒 70。"""
        cls.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.scripts = {}
        for row in registry(cls.pvf, "skill/gunnerskill.lst"):
            if row["id"] in (48, 70, 90):
                cls.scripts[row["id"]] = cls.pvf.read(row["path"]).decode("cp949")

    def setUp(self):
        """技能读值按原 thiscall 清栈。保留参数循环、所有定宽写入、浮点换算及最终 +2CC。"""
        m = self.m = OriginalGameWindows()
        self.actor, self.buffer = m.manager + 0x1000, m.manager + 0x9000
        m.write(self.actor, m.manager)
        m.write(0xFC5CAC, 256, self.buffer, 0)
        for slot, stub, code in [(0x1DC, 0x100, '31c0c20400'), (0xCC, 0x110, 'b801000000c3')]:
            m.write(m.manager + slot, m.stop + stub)
            m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
        for address, cleanup in [(0x562570, 8), (0x562690, 32), (0x4D9B00, 16)]:
            m.cpu.mem_write(address, bytes([0xC2, cleanup, 0]))
            m.cpu.hook_add(UC_HOOK_CODE, self.lookup, begin=address, end=address)

    def lookup(self, cpu, address, size, user):
        """在原取列边界注入当前测试表。记录每一次列号和读取路径。"""
        column = self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
        static = address == 0x562570
        self.trace.append((address, column))
        cpu.reg_write(UC_X86_REG_EAX, (self.static if static else self.level)[column])

    def run_segment(self, start, stop, rank):
        """限定本次入口及退出地址，禁止计数上限造成假阳性。"""
        m = self.m
        self.trace = []
        m.write(m.stack + 264, rank)
        for reg, val in [(UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, m.manager + 0x6000),
                         (UC_X86_REG_EBP, m.stack + 256), (UC_X86_REG_ESP, m.stack),
                         (UC_X86_REG_EAX, rank)]:
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(start, stop, count=3000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), stop)
        stack = m.cpu.reg_read(UC_X86_REG_ESP)
        return bytes(m.cpu.mem_read(self.buffer, m.read(0xFC5CB4))), stack

    def test_growtype(self):
        """验证原文件哈希、转职入口、前置和二次转职表的第九项。"""
        for index, digest in {
            48: '96edc7b9c3da54c90af25b738a7559fbfcfa5dbaa1463d3086c6600e456c1a6e',
            70: '9be6837d390e16cbe8cf2c0af92eacb4de346dfa900f76c53fb70afe8d1f64a8',
            90: 'ab033b5cbcc3695a0435442c07a93f51990cfdbafdd917e82a297e09fa33cc4d',
        }.items():
            self.assertEqual(hashlib.sha256(self.scripts[index].encode("cp949")).hexdigest(), digest)
            levels = list(map(int, re.split(r"\s+", self.scripts[index].split("[growtype maximum level]")[1].strip())[:5]))
            self.assertEqual(levels, [0, 0, 0, 0, {48: 20, 70: 0, 90: 1}[index]])
        self.assertEqual(values(self.scripts[90], "pre required skill"), [48, 5])
        self.assertEqual(values(self.scripts[70], "pre required skill"), [48, 5, 56, 1])
        second = self.scripts[70].split("[second growtype maximum level]")[1].strip().split()[:10]
        self.assertEqual(list(map(int, second)), [0] * 8 + [20, 0])

    def test_source_archive(self):
        """与 Citris-60 原档逐项核对形成的摘要。目录排序后按路径、零字节、内容摘要拼接。"""
        paths = {"skill/gunnerskill.lst", "data/skill/gunner.sd", "character/gunner/gunner.chr",
                 "passiveobject/passiveobject.lst"}
        for name in self.pvf.by_path:
            if name.startswith(("character/", "passiveobject/", "skill/")) and "gunner" in name:
                if re.search(r"blackrose|crossshot|crossshoot", name):
                    paths.add(name)
        digest = hashlib.sha256()
        for path in sorted(paths):
            digest.update(path.encode() + b'\0' + hashlib.sha256(self.pvf.read(path)).digest())
        self.assertEqual(len(paths), 93)
        self.assertEqual(digest.hexdigest(), "dedad48f859df60ff801e67bd4e243853c56735e0a1f62af6ba3295a6597fa85")

    def test_cancel(self):
        """6FD891 要求已进入普攻取消段，且 90 的有效等级大于零，才对 48 写允许。"""
        m = self.m
        m.write(m.manager + 0x670, m.stop + 0x120)
        m.cpu.mem_write(m.stop + 0x120, bytes.fromhex("8b4130c20400"))
        for cancel in (0, 1):
            for rank in (0, 1):
                m.write(self.actor + 0x30, rank)
                m.cpu.reg_write(UC_X86_REG_EBX, cancel)
                _, stack = self.run_segment(0x6FD891, 0x6FD8B1, rank)
                self.assertEqual((m.read(stack), m.read(stack + 4) & 255), (48, rank * cancel))

    def test_skill_packets(self):
        """两套模式、三级别、改变静态值后执行原装填循环和两条独立的创建路径。"""
        for index in (48, 70):
            normal, pvp = self.scripts[index].split('[pvp]')
            for mode in (normal, pvp):
                width, *levels = values(mode, "level info")
                for rank in (1, 5, 20):
                    self.static = values(normal, "static data")
                    self.level = levels[(rank - 1) * width: rank * width]
                    if rank == 5:
                        self.static = [v + i for i, v in enumerate(self.static)]
                        self.level = [v + 2*i for i, v in enumerate(self.level)]
                    s, l, m = self.static, self.level, self.m
                    if index == 48:
                        data, sp = self.run_segment(0x71EBE9, 0x71ECA2, rank)
                        self.assertEqual(data, struct.pack('<HHBH', *s[1:4], l[1]))
                        self.assertEqual([m.read(sp + i*4) for i in range(3)], [self.actor, 22253, l[0]-100])
                        self.assertEqual(self.trace[-1], (0x4D9B00, 0))
                    else:
                        data, sp = self.run_segment(0x719807, 0x7199B2, rank)
                        expected = b''.join(struct.pack('<BIHI', s[2+i*3], s[3+i*3], s[4+i*3]+100, l[1+i]) for i in range(4))
                        expected += struct.pack('<HHHHfHI', *s[14:17], l[5], l[6]*struct.unpack('<f',struct.pack('<f',0.1))[0], *l[7:9])
                        self.assertEqual(data, expected)
                        self.assertEqual([m.read(sp + i*4) for i in range(2)], [22229, l[0]])
                        self.assertEqual([i for addr, i in self.trace if addr == 0x4D9B00], [1,2,3,4])
                        self.assertEqual([i for addr, i in self.trace if addr == 0x562690], [5,6,7,8,0])

    def test_manager_direction(self):
        """以 719983 的实际参数继续执行 +2CC 中的坐标和方向换算，截取 4FA3A0 的发送实参。"""
        m = self.m
        for n, (slot, field) in enumerate([(0x98, 0x10), (0x9C, 0x14), (0xA0, 0x18), (0xCC, 0x1C)]):
            stub = m.stop + 0x200 + n*16
            m.write(m.manager + slot, stub)
            m.cpu.mem_write(stub, bytes([0x8B, 0x41, field, 0xC3]))
        normal = self.scripts[70].split('[pvp]')[0]
        self.static = values(normal, "static data")
        self.level = values(normal, "level info")[1:10]
        for right in (0, 1):
            m.write(self.actor + 0x10, 319, 137, 9, right)
            data, sp = self.run_segment(0x719807, 0x7199B2, 1)
            self.assertEqual(m.read(sp + 7*4), 4)
            m.cpu.reg_write(UC_X86_REG_EDI, self.actor)
            m.cpu.reg_write(UC_X86_REG_EBP, sp - 8)
            m.cpu.reg_write(UC_X86_REG_ESP, sp - 28)
            m.cpu.emu_start(0x4FA927, 0x4FAA21, count=300)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4FAA21)
            args = struct.unpack('<12I', m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 48))
            self.assertEqual(args, (self.actor, 22229, self.level[0], 319, 137, 9, right, 0,
                                    len(data), self.buffer, 0, 0))

    def test_room_follow(self):
        """65EB40 确定寿命和换房方式。执行 550FA9 的真实分派，队员和管理者在所有者的新 XY 保留原 Z。"""
        m = self.m
        m.cpu.mem_write(0x9292F0, bytes.fromhex('b864000000c20400'))
        m.cpu.mem_write(0xB2FA40, bytes.fromhex('c21000'))
        for appear, lifetime in [(1400, 30000), (815, 10345)]:
            m.write(0xFE64D8, appear)
            m.call(0x65EB40, self.actor, lifetime)
            self.assertEqual(m.read(self.actor + 0x908), lifetime + appear)
            self.assertEqual(m.read(self.actor + 0x4BC), 2)
        self.assertEqual(m.read(0x551360), 0x55100B)
        for n, (slot, field) in enumerate([(0x98, 0x10), (0x9C, 0x14), (0xA0, 0x18)]):
            stub = m.stop + 0x200 + n*16
            m.write(m.manager + slot, stub)
            m.cpu.mem_write(stub, bytes([0x8B, 0x41, field, 0xC3]))
        owner = self.buffer
        m.write(owner, m.manager)
        m.write(owner + 0x10, 450, 315, 10)
        m.write(self.actor + 0x10, 180, 211, 6)
        m.write(self.actor + 0x4BC, 0)
        m.cpu.reg_write(UC_X86_REG_EDI, self.actor)
        m.cpu.emu_start(0x6611F5, 0x6611FF, count=10)
        self.assertEqual(m.read(self.actor + 0x4BC), 2)
        base = m.stack + 256
        m.write(base + 8, 0)
        m.cpu.reg_write(UC_X86_REG_EDI, owner)
        m.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_EBP, base)
        m.cpu.emu_start(0x550FA9, 0x551108, count=200)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x551108)
        self.assertEqual((m.read(base - 0x20), m.read(base + 12), m.cpu.reg_read(UC_X86_REG_EBX)),
                         (450, 315, 6))

    def test_factory_and_trace(self):
        """核对构造类虚表、四个队员与枪口的只读表，并独立运行归一化距离函数。"""
        m = self.m
        for table, offset, target in ((0xD81454,0x374,0x602080),(0xD81454,0x264,0x602280),
            (0xD6DEF4,0x374,0x65F1C0),(0xD6E28C,0x194,0x661220),(0xD6E28C,0x238,0x65F7D0),
            (0xD6E9BC,0x374,0x65FBD0),(0xD6ED54,0x374,0x65FE00)):
            self.assertEqual(m.read(table+offset),target,hex(table+offset))
        for base, expected in [(0xDBF12C, [22230,22231,22232,22233]),(0xFE6530,[63,63,63,68]),(0xFE6540,[43,43,43,47])]:
            self.assertEqual([m.read(base+4*i) for i in range(4)],expected)
        m.write(self.actor+0x8D0,0x3EF377F2)
        ratio = struct.unpack('<f',struct.pack('<I',0x3EF377F2))[0]
        for x,y in ((3,4),(80,0),(0,-40),(-77,181)):
            self.assertEqual(m.call(0x65EC10,self.actor,x,y,0,0),int(math.hypot(x,y/ratio)))

    def test_cross_distance(self):
        """固定 +98 的物件 X，执行 602280 到覆盖攻击加成前，连续复用上次的倍率。"""
        m = self.m
        m.write(m.manager+0x98, m.stop+0x130)
        m.cpu.mem_write(m.stop+0x130,bytes.fromhex('b82c010000c3'))
        m.cpu.mem_write(0x438B60,bytes.fromhex("d901c3"))
        m.cpu.mem_write(0x402180,bytes.fromhex("8b01c3"))
        cross = self.scripts[48].split('[pvp]')[0]
        _, width, close, _ = values(cross,"static data")
        base = values(cross,"level info")[1]
        previous, bonus = 1.0, base-100
        for dx in (0, -width, width/2, -1, width*3):
            m.cpu.mem_write(self.actor+0x87C, struct.pack("<iff",width,1+close/100,previous))
            m.write(self.actor+0x244,bonus)
            m.cpu.mem_write(self.buffer,struct.pack('<f',300+dx))
            m.write(m.stack,m.stop,0,self.buffer,0)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX,self.actor)
            m.cpu.emu_start(0x602280,0x6022F7,count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x6022F7)
            bonus=m.cpu.reg_read(UC_X86_REG_EAX)
            previous=struct.unpack('<f',m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_EBP)+12,4))[0]
            self.assertAlmostEqual(previous, 1+max(0,width-abs(dx))/width*close/100, places=5)
            self.assertLessEqual(abs(bonus+100-previous*base),2)

    def test_last_moment_order(self):
        """原 6FD440 和 660A19 在集中命令已登记时跳过自然寿命，抵达命令帧才触发状态三。"""
        m, obj = self.m, self.actor
        m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01c3"))
        m.cpu.reg_write(UC_X86_REG_EBX, 0xffffffff)
        m.write(obj + 0x7F4, 3)
        normal = self.scripts[70].split("[pvp]")[0]
        for duration, focus in [(values(normal, "level info")[1], values(normal, "static data")[16]),
                                (2000, 1350)]:
            m.write(obj + 0x8DC, focus)
            m.write(obj + 0x908, duration, -1, 0)
            m.write(obj + 0x50, duration)
            self.run_segment(0x660A05, 0x660C0B, 1)
            m.write(obj + 0x50, duration - 1)
            m.call(0x6FD440, obj, 740)
            deadline = duration - 1 + 740
            self.assertEqual(m.read(obj + 0x90C), deadline)
            for now, target in ((duration, 0x660C65), (deadline - 1, 0x660C65), (deadline, 0x660A39)):
                m.write(obj + 0x50, now)
                self.run_segment(0x660A05, target, 1)
            m.write(obj + 0x90C, -1, 1, deadline)
            for now, target in ((deadline + focus - 1, 0x660C65), (deadline + focus, 0x6608D5)):
                m.write(obj + 0x50, now)
                self.run_segment(0x6607E2, target, 1)

    def test_member_spawns(self):
        """执行 6606D4…660775 本地循环，截取 4FA3A0 的四份创建实参及左右朝向。"""
        m=self.m
        for n,(slot,field) in enumerate([(0x98,0x10),(0x9C,0x14),(0xCC,0x18),(0x198,0x1C)]):
            stub=m.stop+0x200+n*16
            m.write(m.manager+slot,stub)
            m.cpu.mem_write(stub,bytes([0x8B,0x41,field,0xC3]))
        spawns=[]
        def capture(cpu,address,size,user):
            """创建函数边界保存固定十二项，不改写管理者的循环或绝对坐标。"""
            args=cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4,48)
            spawns.append(struct.unpack('<12i',args))
        m.cpu.mem_write(0x4FA3A0,b'\xc3')
        m.cpu.hook_add(UC_HOOK_CODE,capture,begin=0x4FA3A0,end=0x4FA3A0)
        for right in [0,1]:
            spawns.clear()
            m.write(self.actor+0x10,319,137,right,self.buffer)
            self.run_segment(0x6606D4,0x660777,1)
            self.assertEqual(len(spawns),4)
            for i, (dx,dy) in enumerate([(80,0),(0,-40),(0,40),(-80,0)]):
                self.assertEqual(spawns[i],(self.buffer,22230+i,i,319+(dx if right else -dx),137+dy,0,right,0,0,0,0,0))
