"""执行固定 EXE 的 OBJ 运动及场景条件，并与 Rust 对象回放对照。"""
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP,
                               UC_X86_REG_EIP, UC_X86_REG_EAX, UC_X86_REG_EDI, UC_X86_REG_EBX)
from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]


class Movement(OriginalGameWindows):
    """复用原追踪、角度、速度与旋转指令，隔离时钟、坐标存取和图像设备。"""

    def __init__(self, limit, tolerance, duration):
        """按原 +C8 控制器字段布置 8085 参数，原三角表使用 BD3000 的整数度顺序。"""
        super().__init__()
        self.motion = m = self.manager
        self.actor = actor = m + 0x1000
        self.target = target = m + 0x2000
        self.visual = visual = m + 0x3000
        table = m + 0x4000
        self.write(actor, table)
        self.write(target, table)
        self.write(table+0xc, 0x4085d0)
        self.write(table+0x98, self.stop+16, self.stop+32)
        self.write(table+0x100, self.stop+48)
        self.cpu.mem_write(self.stop+16, bytes.fromhex('8b4104 c3'))
        self.cpu.mem_write(self.stop+32, bytes.fromhex('8b4108 c3'))
        self.cpu.mem_write(self.stop+48, b'\xb8'+struct.pack('<I', visual)+b'\xc3')
        self.cpu.mem_write(0xbc3b90, bytes.fromhex('8b01 c3'))
        # 将 522130 的轴速度写入测试控制器的空闲区域，不改变原计算。
        self.cpu.mem_write(0x522130, bytes.fromhex('8b442404 8b542408 89948100020000 c20800'))
        self.write(0x1291afc, m+0x5000, m+0x6000)
        for index, op in enumerate([math.sin, math.cos]):
            self.cpu.mem_write(m+0x5000+index*0x1000,
                               struct.pack('<360f', *(op(math.radians(d)) for d in range(360))))
        self.write(m+0x74, actor)
        self.write(m+0xf4, 1)
        self.cpu.mem_write(m+0x100, struct.pack('<ffIIIIf', 400.,400.,100,0,target,1,limit))
        self.cpu.mem_write(m+0x12c, struct.pack('<fi', tolerance,duration))
        self.call(0x5227b0,m,0,0)
        self.previous = 0

    def step(self, now, position):
        """从真实三轴积分后的边界执行到下一阶段，301 毫秒模拟 4ADDB8 的目标移除。"""
        m = self.motion
        self.write(self.actor+4,*position[:2])
        self.write(self.target+4, *([41,100] if now < 200 else [300,-100]))
        if now == 301:
            self.write(m+0x110,0)
        self.write(m+0xa0,now)
        self.write(self.stack-4,now-self.previous)
        self.previous = now
        self.cpu.reg_write(UC_X86_REG_EBP,self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP,self.stack-0x100)
        self.cpu.reg_write(UC_X86_REG_ESI,m)
        self.cpu.emu_start(0x522e19,0x523178,count=4000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x523178
        velocity = struct.unpack('<ff', self.cpu.mem_read(m+0x200,8))
        rotation, = struct.unpack('<f', self.cpu.mem_read(self.visual+0x108,4))
        return velocity,rotation,bool(self.read(m+0xf4)&255)


class ObjectFields(unittest.TestCase):
    """原指令独立计算分支结果，归档检查覆盖所有现存 OBJ。"""

    @classmethod
    def setUpClass(cls):
        """按当前源文件编译，防止误读上次探针的输出。"""
        cls.data = json.loads(subprocess.check_output(
            ['cargo','run','--offline','--locked','-p','dnf-game','--example','obj_probe'],
            cwd=ROOT, timeout=300))

    def test_resource_playback(self):
        """逐一核对严格审计的首错，播放检查包含后续坏引用，防止吞掉不相关错误。"""
        gaps = json.loads((ROOT/'docs/pvf-script/generated/object-gaps.json').read_text('utf8'))
        report = self.data['playback']
        self.assertEqual(report['failures'], {})
        self.assertEqual(report['advanced'], 4044)
        strict = gaps['first_error'].copy()
        self.assertEqual(strict.pop('passiveobject/actionobject/common/throw_wp.obj'), 'advance: path leaves PVF')
        self.assertEqual(len(strict), 60)
        self.assertEqual(set(strict), set(report['recovered']))
        for path, error in strict.items():
            self.assertEqual(report['recovered'][path][0], error, path)
        doc = (ROOT/'docs/pvf-script/generated/obj-recovery.md').read_text('utf8')
        rows = [row for row in doc.splitlines() if row.startswith('| ') and '`' in row]
        self.assertEqual({row.split('|')[2].strip(' `') for row in rows}, set(gaps['first_error']))
        self.assertEqual(len(rows), 61)
        for row in rows:
            _, _, path, error, _, count, _ = row.split('|')
            path = path.strip(' `')
            self.assertEqual(error.strip(' `'), gaps['first_error'][path])
            self.assertEqual(int(count), len(report['recovered'].get(path, [])))
        registry = self.data['registry']
        self.assertEqual(registry['missing'],gaps['missing_registered_paths'])
        self.assertEqual(registry['failed'],{})
        self.assertEqual((registry['total'],registry['advanced']),(2254,2244))
        self.assertEqual(len(gaps['registered_failures']), 8)
        self.assertEqual(self.data['registered_errors'],gaps['registered_failures'])

    def test_exe_resources(self):
        """逐份以原始偏移运行原版索引比较、失败标记、空 ATK 和 ACT 分支。"""
        from reference_pvf import Archive
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        errors = json.loads((ROOT/'docs/pvf-script/generated/object-gaps.json').read_text('utf8'))['first_error']
        m = OriginalGameWindows()
        cpu = m.cpu
        cpu.reg_write(UC_X86_REG_EBP, m.stack)
        cpu.reg_write(UC_X86_REG_ESP, m.stack - 128)
        cpu.reg_write(UC_X86_REG_EDI, m.manager)
        counts = dict(act=0, atk=0, ani=0, index=0, truncated=0, path=0)
        for obj, error in errors.items():
            with self.subTest(obj=obj):
                if error.startswith('PVF path not found: '):
                    path = error.split(': ')[1]
                    self.assertNotIn(path, archive.by_path)
                    kind = path.rsplit('.', 1)[1]
                    counts[kind] += 1
                    if kind != 'ani':
                        start, end = {'act':(0xae8b13,0xae8b59), 'atk':(0x4acc3c,0x4acc4e)}[kind]
                        cpu.reg_write(UC_X86_REG_EAX, 0)
                        cpu.emu_start(start, end, count=2)
                        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
                        continue
                elif 'image path index' in error:
                    counts['index'] += 1
                    raw = archive.read(error.split(': ')[0])
                    cursor = int(error.split()[-1], 16)
                    cpu.mem_write(m.manager+0x400, raw)
                    cpu.reg_write(UC_X86_REG_EBX, m.manager+0x400+cursor)
                    m.write(m.stack-0x54, struct.unpack_from('<h',raw,2)[0])
                    cpu.emu_start(0xadb92a, 0xadbfbe, count=6)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0xadbfbe)
                elif 'truncated' in error:
                    counts['truncated'] += 1
                    raw = archive.read(error.split(': ')[0])
                    base = m.manager+0x400
                    cpu.mem_write(base, raw)
                    offset = raw.index(bytes.fromhex('1a 00 ff e0 f5 05'))+4
                    cpu.reg_write(UC_X86_REG_EBX, base+offset)
                    # 仅执行到越界前，保留未耗尽的循环次数，绝不以零填充模拟归档字节。
                    cpu.emu_start(0xadb748, 0xadb760, count=10)
                    self.assertEqual(m.read(m.stack+8), 1525)
                    while cpu.reg_read(UC_X86_REG_EBX) < base+len(raw):
                        cpu.emu_start(0xadb760, 0xadb918, count=6)
                        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP),0xadb918)
                        cpu.emu_start(0xadb918, 0xadb760, count=6)
                    self.assertLess(m.read(m.stack-0x14), 1525)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EIP),0xadb760)
                    continue
                else:
                    counts['path'] += 1
                    self.assertEqual(error,'advance: path leaves PVF')
                    continue
                m.write(m.manager+0x168, 0x41)
                cpu.reg_write(UC_X86_REG_EDI, m.manager)
                cpu.emu_start(0xade024,0xade036,count=4)
                self.assertEqual(m.read(m.manager+0x168), 0x61)
        self.assertEqual(counts,dict(act=26,atk=5,ani=14,index=11,truncated=4,path=1))

    def test_throw_path(self):
        """按 ACT 目录拼接真实路径，在 B33BB0 的原始目录栈下标越界前停住。"""
        from reference_pvf import Archive
        from unicorn import UcError, UC_ERR_READ_UNMAPPED
        archive=Archive.open(ROOT/'dnf-client/Script.pvf')
        owner='passiveobject/actionobject/common/action/throw_wp.act'
        name=archive.read(owner).split(b'[PARTICLE FILENAME]')[1].split(b'`')[1].decode('ascii')
        self.assertEqual(name.count('../'),5)
        for component in [name[3:],name]:
            m=OriginalGameWindows()
            c=m.cpu
            path=owner.rsplit('/',1)[0]+'/'+component
            out=m.manager+0x1000
            c.mem_write(m.manager,(path+chr(0)).encode('utf-16le'))
            for reg,value in [(UC_X86_REG_ESP,m.stack-128),(UC_X86_REG_EBP,m.stack),
                              (UC_X86_REG_EDI,m.manager),(UC_X86_REG_ESI,out)]:
                c.reg_write(reg,value)
            # 预留一页指针，绕过分配器，压栈、退栈、斜杠和大小写转换均执行原指令。
            m.write(m.stack+8,out)
            m.write(m.stack-16,1,m.manager+0x2000,0,0)
            m.write(m.manager+0x2000,m.manager+0x2100)
            if component==name:
                with self.assertRaises(UcError) as failed:
                    c.emu_start(0xb33be2,0xb33d34,count=10000)
                self.assertEqual(failed.exception.errno,UC_ERR_READ_UNMAPPED)
                self.assertEqual(c.reg_read(UC_X86_REG_EIP),0xb33cd1)
                self.assertEqual(m.read(m.stack-8),0)
            else:
                c.emu_start(0xb33be2,0xb33d34,count=10000)
                self.assertEqual(c.reg_read(UC_X86_REG_EIP),0xb33d34)
                self.assertEqual(bytes(c.mem_read(out,256)).decode('utf-16le').split(chr(0))[0],
                                 'passiveobject/actionobject/common/particle/throw_wp.ptl')

    def test_fire_status(self):
        """执行原始状态读取、等级截断及 STUCK 加法。替换容器分配和对象查找。"""
        from unicorn import UC_HOOK_CODE
        m = OriginalGameWindows()
        c, base = m.cpu, m.manager
        data, table, game, values = [base+i*0x1000 for i in range(1,5)]
        m.write(base, table)
        m.write(table+0x1a4, m.stop+16)
        m.write(table+0x1b0, m.stop+16)
        m.write(0x1298bc8, game, 0)
        m.write(game+0x44, values, values+128)
        m.write(0xfc5cb8, data)
        for address in [m.stop+16,0x476490]:
            c.mem_write(address, bytes.fromhex('c20400'))
        for address in [0x43a310,0x4020f0,0xc5ba03]:
            c.mem_write(address, bytes.fromhex('c3'))
        c.mem_write(0x402320, bytes.fromhex('8b442404 8b00 8901 c20400'))
        c.mem_write(0x51cc50, bytes.fromhex('b801000000 c20800'))
        params = []
        def collect(cpu, address, size, user):
            """记录原指令传入向量的每个参数与清空操作。"""
            if address == 0x43a310:
                params.clear()
            else:
                v = m.read(m.read(cpu.reg_read(UC_X86_REG_ESP)+4))
                params.append(v if v < 2**31 else v-2**32)
        for fn in [0x43a310,0x476490]:
            c.hook_add(UC_HOOK_CODE,collect,begin=fn,end=fn)
        for raw, status, stuck, excluded in self.data['explosion']:
            params.clear()
            c.mem_write(data,bytes(raw))
            m.write(base+0x620,18)
            for i, offset in enumerate([0x630,0x648,0x678,0x6e4]):
                m.write(base+offset,i)
                for cell in [values+4*i,values+128+4*i]:
                    m.write(cell,cell ^ (0x40a00000 if i==3 else 0))
            m.write(0xfc5cbc,4)
            m.write(m.stack+12,len(raw))
            for reg, arg in [(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-256),
                             (UC_X86_REG_EBX,base),(UC_X86_REG_EAX,4),(UC_X86_REG_ESI,base+0x5d8)]:
                c.reg_write(reg,arg)
            c.emu_start(0x6b8c7c,0x6b91a8,count=2000)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP),0x6b91a8)
            self.assertEqual(m.read(0xfc5cbc),len(raw))
            vals = [m.read(values+i)^ (values+i) for i in range(0,16,4)]
            probability, level, duration, rate = struct.unpack('<fiif',struct.pack('<4I', *vals))
            self.assertEqual(status,dict(status=m.read(base+0x620),probability=probability,
                                         level=level,duration=duration,parameters=params))
            self.assertEqual((stuck,excluded),(rate,True))

    def test_derived_parameters(self):
        """派生对象缩放、伤害加成和排除目标互不串用，CNVoid 的到期点从原版计时器读取。"""
        m = OriginalGameWindows()
        m.call(0xb2fa10,m.manager)
        m.call(0xb2fa40,m.manager,100,-1,0,0)
        result = [bool(m.call(0xb2faa0,m.manager,now) & 255) for now in [0,99,100,199,200,450,451]]
        void,mount,fire = self.data['derived']
        factor, = struct.unpack('<f',m.cpu.mem_read(0xd161c0,4))
        scale, = struct.unpack('<f',struct.pack('<f',factor*1500))
        self.assertEqual(void,[23012,scale,False,[60.0,0],result])
        self.assertEqual(mount[:3],[21025,1.25,True])
        self.assertEqual(fire[:3],[23016,0.75,False])
        self.assertEqual(fire[3][1],-10)

    def test_damage_state(self):
        """原版 4AC370 构建七项向量，保留负耐久、三轴和空攻击者的两个 FFFF。"""
        m = OriginalGameWindows()
        m.call(0x4ac370,m.manager+0x100,m.manager,0,35,-7,60,23,42)
        data = m.read(m.manager+4)
        self.assertEqual(m.read(m.manager+8)-data,28)
        self.assertEqual(struct.unpack('<7i',m.cpu.mem_read(data,28)),(35,-7,60,23,42,65535,65535))
        self.assertEqual(self.data['damage_state'], [35,-7,60,23,42,65535,65535])

    def test_damage_display(self):
        """4AAA42 写入耐久后记录 4A5770 实参。替换对象坐标和绘制接口，重复状态不得重画。"""
        m = OriginalGameWindows()
        c, obj = m.cpu, m.manager
        table, values, record = obj+0x1000, obj+0x2000, obj+0x3000
        m.write(obj,table)
        m.write(table+0x35c,m.stop+16)
        m.write(table+0x9c,m.stop+32)
        c.mem_write(m.stop+16,bytes.fromhex("8b4110 c3"))
        c.mem_write(m.stop+32,bytes.fromhex("8b4114 c3"))
        m.write(obj+16,record,0)
        m.write(obj+0x43c,obj)
        m.write(0x10dc134,obj)
        for before,hp,flags in [(28,-7,1),(-7,-7,None),(-7,5,4),(5,1,0)]:
            m.write(record,before)
            m.write(values,35,hp,60,23,42,65535,65535)
            # 指针字段与数据本体隔开，以便保留首个伤害整数。
            m.write(m.stack+12,values-16)
            m.write(values-12,values)
            m.write(0x10dc134,0 if flags==0 else obj)
            c.reg_write(UC_X86_REG_EBP,m.stack)
            c.reg_write(UC_X86_REG_ESP,m.stack-128)
            c.reg_write(UC_X86_REG_ESI,obj)
            end = 0x4aaa83 if flags is None else 0x4aaa7b
            c.emu_start(0x4aaa00,end,count=80)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP),end)
            self.assertEqual(m.read(record),hp & 0xffffffff)
            if flags is not None:
                esp=c.reg_read(UC_X86_REG_ESP)
                self.assertEqual(struct.unpack('<6I',c.mem_read(esp,24)),(obj,60,1,42,35,flags))

    def test_destroy_conditions(self):
        """按 900D81 的每个比较分支核对 +E4，仅替换字符串表查找及计时参数。"""
        m = OriginalGameWindows()
        c = m.cpu
        c.mem_write(0xb30c10,bytes.fromhex('8b01 c3'))
        c.mem_write(0x899580,bytes.fromhex('b83a000000 c3'))
        name = m.manager+4096
        m.write(m.stack-0x20,name)
        for label, expected in [('[on end of animation]',0),('[z pos equal zero]',1),
                                ('[time limite]',2),('[not destroy and z pos equal zero]',3),
                                ('[parent dead]',0xffffffff)]:
            c.mem_write(name,(label+chr(0)).encode('utf-16le'))
            c.reg_write(UC_X86_REG_EBP,m.stack)
            c.reg_write(UC_X86_REG_ESP,m.stack-256)
            c.reg_write(UC_X86_REG_ESI,m.manager)
            c.emu_start(0x900d81,0x900f9e,count=4000)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP),0x900f9e)
            self.assertEqual(m.read(m.manager+0xe4),expected,label)
            if expected == 2:
                self.assertEqual(m.read(m.manager+0x130),58)

    def test_ignored_tags(self):
        """以 900679 的真实字符串分派对照已知标签，额外验证 90155B 追踪内层。"""
        m = OriginalGameWindows()
        c = m.cpu
        c.mem_write(0x899580, bytes.fromhex('b83a000000 c3'))
        labels = ['[layer level]', '[hp gage]', '[is hp by difficulty]', '[can beat index]',
                  '[apply physics]', '[is blocking obj]', '[die when parent die]',
                  '[FOLLOWING IMMORTAL]', '[sync target move]', '[homing keep distance]']
        for start, end, offset, tags in [
                (0x90155b,0x90179e,0x68,labels[-2:]),
                (0x900679,0x901869,0x40,labels+['[pvp room transparent value for observer]'])]:
            for label in tags:
                name = m.manager+4096
                c.mem_write(name,(label+chr(0)).encode('utf-16le'))
                m.write(m.stack-offset+4,name)
                m.write(m.stack-offset+0x14,len(label),64)
                c.reg_write(UC_X86_REG_EBP,m.stack)
                c.reg_write(UC_X86_REG_ESP,m.stack-256)
                c.reg_write(UC_X86_REG_ESI,m.manager)
                c.reg_write(UC_X86_REG_EDI,0)
                c.emu_start(start,end,count=100000)
                self.assertEqual(c.reg_read(UC_X86_REG_EIP),end,label)
                if label in labels:
                    self.assertEqual(c.mem_read(m.manager,0x180),bytes(0x180),label)
                else:
                    self.assertEqual(m.read(m.manager+0x17c),58)

    def test_labels(self):
        """逐项比较生成表与含义来源，防止声明仍存在而说明在重新生成时丢失。"""
        docs = ROOT / 'docs/pvf-script'
        meanings = json.loads((docs / 'obj-meanings.json').read_text('utf8'))
        table = (docs / 'generated/types/obj.md').read_text('utf8')
        rows = [line.strip('| ').split(' | ') for line in table.splitlines()
                if line.startswith('| [')]
        self.assertEqual(len(rows), 74)
        self.assertEqual({row[0]: row[-1] for row in rows}, meanings)

    def test_observer_seats(self):
        """验证本地中继源码版本和两个席位处理函数的五项跳转表。"""
        source = ROOT / ('references/Citris60-Server/src/Citris60.Server/'
                         'Rules/World/WorldAndPvpPackets.cs')
        self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(),
                         '5bc16b1be506533df6fd1cdde6076b81bb5c2b205ca15a73d4e4b5a5b806a944')
        m = OriginalGameWindows()
        for table, branch in [(0x56bf70, 0x56bf3a), (0x57b09c, 0x57b065)]:
            self.assertEqual([team for team in range(5)
                              if m.read(table + 4 * team) == branch], [3, 4])

    def test_sections(self):
        """两份真实 OBJ 的三条跟随指令都归属粒子，两个延迟严格跨界触发一次。"""
        self.assertEqual(self.data['counts'],[4044,1,0,119,3])
        rows = self.data['particles']
        self.assertEqual([len(v) for _,v in rows],[0,1,0,1,0])
        for pos,items in rows:
            self.assertEqual(pos,[10,20,30])
            for _,offset in items:
                self.assertEqual(offset,[0,0,0])
        self.assertTrue(rows[1][1][0][0].endswith('/firebreath.ptl'))
        self.assertTrue(rows[3][1][0][0].endswith('/firebreath1.ptl'))

    def test_destroy(self):
        """8752 严格超过时限才移除。30508 的命中与销毁表共用一次标记。"""
        self.assertEqual(self.data['times'],[1,1,0])
        self.assertEqual(self.data['children'],[
            [True,[[30371,[3,4,5]],[40008,[3,4,5]]]],
            [True,[[40008,[3,4,5]]]]])

    def test_peer_child(self):
        """命中创建应沿用原主人，接收端不能重放或产生回送。"""
        self.assertEqual(self.data['peer_child'], [
            [[40008, [0x111, 1], [3, 4, 5], True, True, False]], 0])

    def test_map_traps(self):
        """无角色父对象的 MAP 机关，冰块触发一次，投石机在第五秒换动作。"""
        traps = self.data['traps']
        for (point, rows), mob in zip(traps, (50078, 1022)):
            self.assertEqual([s for _, s, _ in rows if s], [[[mob, point, 100]]])
            self.assertTrue(rows[-3][0][0].endswith('/ice.ani'))
            self.assertTrue(rows[-2][0][0].endswith('/icehalf.ani'))
        point, rows = traps[-1]
        self.assertTrue(rows[0][0][0].endswith('/snowcatapult.ani'))
        self.assertTrue(rows[1][0][0].endswith('/snowcatapult_shot.ani'))
        self.assertEqual([c for _, _, c in rows if c], [[[8105, [*point[:2], 400]]]])

    def test_modes(self):
        """执行原活动开关和场景选择表；5000 的观察者透明度来自归档。"""
        m = OriginalGameWindows()
        for mode,row in enumerate(self.data['modes']):
            m.write(m.manager+0x4e8,mode)
            flags = [bool(m.call(entry,m.manager)&255) for entry in (0x440150,0x4401d0)]
            pvp = m.call(0x441a70,m.manager,mode)&255
            self.assertEqual(row,flags+[100 if pvp else None])

    def test_vertical(self):
        """原生 x87 在垂直方向输出 90 度。Unicorn 的 FPATAN 在此处先舍入为双精度。"""
        rows, _ = self.data['axis']
        _, pos, velocity, rotation, _ = rows[1]
        self.assertEqual(pos, [40, 0, 0])
        self.assertAlmostEqual(velocity[0], 0., delta=1e-5)
        self.assertAlmostEqual(velocity[1], 116., delta=1e-5)
        self.assertAlmostEqual(rotation, 270 * 3.14 / 180, delta=1e-6)

    def test_tracking(self):
        """双端使用相同目标，严格间隔、转速、偏差、时限和移除均与原指令比较。"""
        traces = self.data['traces']
        self.assertEqual(traces[:4],traces[4:])
        for (rows,messages),args in zip(traces,[(360,180,0),(0,180,0),(90,89,200),(22.5,360,0)]):
            machine = Movement(*args)
            self.assertEqual(messages,0)
            self.assertEqual(rows[1][1],[40,0,0])
            for now,pos,speed,angle,enabled in rows:
                expected,rotation,active = machine.step(now,pos)
                with self.subTest(time=now,args=args):
                    self.assertEqual(enabled,active)
                    self.assertAlmostEqual(angle,rotation,delta=1e-6)
                    for actual,original in zip(speed,expected):
                        self.assertAlmostEqual(actual,original,delta=0.0001)


if __name__ == '__main__':
    unittest.main()
