"""隔离执行原版房主检查、控制者选择和发包参数，使用与 Rust 单元测试相同的样本。"""
import hashlib
import json
from pathlib import Path
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


DATA = Path(__file__).resolve().parents[1] / 'docs/resources/evidence/monster-control.json'


class OriginalMaster(OriginalGameWindows):
    """只替换时钟、封装字段读取、测试对象接口和网络写入边界，保留原表遍历及距离运算。"""

    def __init__(self):
        """以 DF48A4 的怪物表执行 628、6C0 和距离入口，模块和对象只占用隔离映像。"""
        super().__init__()
        t, module = 0x2040000, 0x2054000
        self.obj, self.world, self.arr, self.module = 0x2010000, 0x2050000, 0x2051000, module
        self.table = t
        c = self.cpu
        c.mem_write(t, bytes(c.mem_read(0xdf48a4, 0x6d0)))
        # 测试对象头依次存放指针、X、Y、类型、排除标志和对象号。
        for i, (offset, body) in enumerate([
            (0x2c, '8b442404 23410c 3b442404 0f94c0 c20400'),
            (0x34, '8b4110 c3'), (0x40, '8b410c c3'), (0x44, '8b4114 c3'),
            (0x94, '8b442404 8b448104 c20400'), (0x16c, '8b81c8040000 c3')
        ]):
            address = t + 0x1000 + i*32
            self.write(t+offset, address)
            c.mem_write(address, bytes.fromhex(body))
        for address in [0xbc3b90, 0x402180]:
            c.mem_write(address, bytes.fromhex('8b01 c3'))
        self.write(self.obj, t, 500, 100, 0x211, 0, 10000)
        self.write(self.obj+0xd4, self.world)
        self.write(0x108c6e8, module)
        self.write(0x114f928, module)
        self.write(module, module+0x100)
        for offset, body in [(0xa0, '8b4104 c3'), (8, 'c20800'), (0x24, 'c20400'), (0x44, 'c21000')]:
            address = module+0x200+offset*4
            self.write(module+0x100+offset,address)
            c.mem_write(address,bytes.fromhex(body))
        c.hook_add(UC_HOOK_CODE, self.observe, begin=0x50fe83, end=0x50fe83)
        for address in (0x50ff3a, 0x50ff52, 0x50ff6a, 0x50ff83):
            c.hook_add(UC_HOOK_CODE, self.observe, begin=address, end=address)

    def observe(self, cpu, address, size, user):
        """从原指令写回的选择结果和三次短整数写入的实参采样。"""
        if address == 0x50fe83:
            ptr = cpu.reg_read(UC_X86_REG_EAX)
            cost = self.read(cpu.reg_read(UC_X86_REG_EBP)-0x24)
            self.choice = [self.read(ptr+0x14), cost if cost < 2**31 else cost-2**32] if ptr else None
        else:
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.fields.append(self.read(sp))
            if address == 0x50ff3a:
                self.fields.append(self.read(sp+4))

    def run_master(self, players, target=None, attacker=None, now=2000, state=0, host=True, assigned=True, exclude=()):
        """按世界对象表顺序提供候选和同归属的其他怪物，首人作为初始控制者。"""
        self.cursor = 0x2080000
        self.choice, self.fields = None, []
        self.write(self.obj+0x20, now)
        self.write(self.obj+0x2654, 2000)
        self.write(self.obj+0x1e20, state)
        objects = [self.obj]
        actors = {p[0]: 0x2020000+i*0x4000 for i,p in enumerate(players)}
        first = next(iter(actors.values()))
        self.write(self.module+4, first)
        self.write(0x10dc134, first if host else 0)
        self.write(self.obj+0x4c8, first if assigned else 0)
        self.write(self.obj+0x2430, actors.get(target,0),actors.get(attacker,0))
        for actor,x,y,count in players:
            ptr = actors[actor]
            self.write(ptr,self.table,x,y,0x111,int(actor in exclude),actor)
            self.write(ptr+0x4c8,ptr)
            objects.append(ptr)
            for _ in range(count):
                mob = 0x2060000+0x600*len(objects)
                self.write(mob,self.table,0,0,0x211)
                self.write(mob+0x4c8,ptr)
                objects.append(mob)
        self.write(self.arr,*objects)
        for offset in (0x10,0x90):
            self.write(self.world+offset,self.arr,self.arr+4*len(objects))
        self.cpu.reg_write(UC_X86_REG_ESI,self.obj)
        self.cpu.reg_write(UC_X86_REG_ESP,self.stack)
        self.cpu.emu_start(0x50e422,0x50e46a,count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x50e46a
        return self.choice, self.fields, self.read(self.obj+0x2654)

    def receive_assignment(self, payload):
        """把外层校验通过的 06 正文交给 942E5A 原指令，返回实际写入的控制者角色号。"""
        c = self.cpu
        receiver, scene, body = 0x2200000, 0x2055800, 0x2056000
        roster, buckets, node, head, slot = 0x2057000,0x2057100,0x2057200,0x2057300,0x2057400
        c.mem_map(receiver,0x110000)
        self.write(receiver,self.module+0x100)
        self.write(self.module+0x100+0x54,0x455b50)
        self.write(receiver+0x10a05c,body,scene)
        self.write(scene+0x90,self.world)
        c.mem_write(body,payload)
        # 4974D0 的单桶角色表。新控制者在世界中，通过字段 44 识别新控制角色。
        self.write(0x108c6bc,roster)
        self.write(roster+0xc,head)
        self.write(roster+0x18,buckets)
        self.write(roster+0x24,0,1)
        self.write(buckets,node,head)
        self.write(node,head,head,self.read(0x2024000+0x14),slot)
        self.write(slot+0x288,0x2024000)
        self.write(self.table-4,self.read(0xdf48a4-4))
        c.mem_write(self.obj+0x26bd,b'\x01')
        c.reg_write(UC_X86_REG_EBP,self.stack)
        c.reg_write(UC_X86_REG_ESP,self.stack-0x400)
        c.reg_write(UC_X86_REG_ESI,receiver)
        c.emu_start(0x942e5a,0x942fa1,count=20000)
        assert c.reg_read(UC_X86_REG_EIP) == 0x942fa1
        assert self.read(receiver+0x10a05c) == body+6
        return self.read(self.read(self.obj+0x4c8)+0x14)


class MasterControl(unittest.TestCase):
    """同时复核选人、未变更不发包、角色号及两秒复查。"""

    def test_boss_sweep(self):
        """执行 51D28C 至 51D483，核对清场队伍、死亡标记及控制端调用。"""
        from test_monster_health import OriginalHealth
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EDX
        u = OriginalHealth()
        base = u.stack + 0x800
        u.write(base + 8, 100)
        u.write(u.world + 0x10, u.arr, u.arr + 4)
        u.write(u.arr, u.obj)
        u.write(u.table + 0x1d0, u.tmp + 0x200)
        u.write(u.table + 0x400, u.tmp + 0x210)
        u.write(u.table + 0x40c, u.tmp + 0x220)
        # 对象接口仅提供队伍、已死、控制权，并记录 +40C 调用次数。
        u.cpu.mem_write(u.tmp + 0x200, bytes.fromhex('8b4104 c3'))
        u.cpu.mem_write(u.tmp + 0x210, bytes.fromhex('8b4108 c3'))
        u.cpu.mem_write(u.tmp + 0x220, bytes.fromhex('ff4114 c20c00'))
        u.cpu.mem_write(0x4a8e70, bytes.fromhex('8b4110 c3'))
        for team, dead, local, marked, killed in ((0, 0, 1, 0, 0), (101, 0, 1, 0, 0),
                                                  (100, 1, 1, 0, 0), (100, 0, 0, 1, 0),
                                                  (100, 0, 1, 1, 1)):
            u.write(u.obj + 4, team, dead, 0x211, local, 0)
            u.field(u.obj + 0x2604, 0)
            for reg, value in ((UC_X86_REG_ECX, u.obj), (UC_X86_REG_EDX, u.table),
                               (UC_X86_REG_EBX, 0), (UC_X86_REG_ESI, u.world),
                               (UC_X86_REG_EBP, base)):
                u.cpu.reg_write(reg, value)
            u.execute(0x51d28c, 0x51d483)
            self.assertEqual(u.call(0x402180, u.obj + 0x2604), marked)
            self.assertEqual(u.read(u.obj + 0x14), killed)

    def test_boss_spawn(self):
        """执行 504B7A 至 504CE4，保留迷宫坐标、世界遍历、队伍和归属判定，记录 +410 实参。"""
        from test_monster_health import OriginalHealth
        u = OriginalHealth()
        room, boss, owner = u.tmp + 0x400, 0x2020000, 0x2030000
        u.write(0x108bdd8, u.module)
        u.write(0x10dc134, owner)
        u.write(u.world + 0x114, room)
        u.field(0x108e4f0, 2)
        u.field(0x108e4f8, 3)
        u.write(u.world + 0x90, u.arr, u.arr + 8)
        u.write(u.arr, u.obj, boss)
        u.write(owner, u.table)
        u.write(u.table + 0x1d0, 0x43e3f0)
        u.write(u.table + 0x400, u.tmp + 0x200)
        u.write(u.table + 0x2bc, u.tmp + 0x210)
        u.cpu.mem_write(u.tmp + 0x200, bytes.fromhex('8b4108 c3'))
        u.cpu.mem_write(u.tmp + 0x210, bytes.fromhex('8b4110 c3'))
        self.assertEqual(u.read(u.table + 0x410), 0x507180)
        u.cpu.mem_write(0x507180, bytes.fromhex('c20c00'))
        calls = []

        def record(cpu, address, size, data):
            """记录写入的生命、来源角色与第三项标志。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append(tuple(u.read(sp + n) for n in (4, 8, 12)))

        u.cpu.hook_add(UC_HOOK_CODE, record, begin=0x507180, end=0x507180)
        for mode, pos, role, dead, team, parent, kill in (
            (3, (2, 3), 3, 1, 100, None, True),
            (3, (1, 3), 3, 1, 100, None, False),
            (3, (2, 2), 3, 1, 100, None, False),
            (3, (2, 3), 3, 0, 100, None, False),
            (3, (2, 3), 8, 0, 100, None, False),
            (10, (2, 3), 8, 1, 101, 100, True),
            (3, (2, 3), 0, 0, 100, None, True),
            (3, (2, 3), 3, 1, 0, None, False),
            (3, (2, 3), 3, 1, 100, 0, False),
            (4, (2, 3), 3, 1, 100, None, False),
        ):
            calls.clear()
            u.field(u.module + 0x18, mode)
            u.write(room + 0x98, *pos)
            u.write(boss, u.table, 0, dead, 0x111 if role == 8 else 0x211)
            u.write(boss + 0x2268, role)
            u.write(u.obj + 0x47c, team)
            u.write(u.obj + 0x10, owner if parent is not None else 0)
            u.write(owner + 0x47c, parent or 0)
            u.cpu.reg_write(UC_X86_REG_EBP, u.stack + 0x800)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.cpu.reg_write(UC_X86_REG_EDI, 0)
            u.execute(0x504b7a, 0x504ce4)
            self.assertEqual(calls, [(0, owner, 1)] if kill else [], (mode, pos, role, dead, team, parent))

    def test_boss_objects(self):
        """执行 51D28C 的物件分支和 4A5DD0 的 17 发送，隔离 +170 的附加表现。"""
        from test_monster_health import OriginalHealth
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EDX
        u = OriginalHealth()
        base = u.stack + 0x800
        u.write(base + 8, 100)
        u.write(u.world + 0x10, u.arr, u.arr + 4)
        u.write(u.arr, u.obj)
        u.write(0x10dc134, u.tmp)
        u.write(u.table + 0x1d0, 0x43e3f0)
        self.assertEqual(u.read(0xd4cb04 + 0x170), 0x4aba40)
        u.write(u.table + 0x170, 0x4a5dd0)
        # 原网络接口依次取操作码和两项短整数。测试对象的 +40、+44 返回网络域和行号。
        sent = []

        def record(cpu, address, size, data):
            """读取网络写入边界的第一项实参。"""
            sent.append(u.read(cpu.reg_read(UC_X86_REG_ESP) + 4))

        for slot in (8, 0x24):
            address = u.read(u.module + 0x100 + slot)
            u.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        for flag, team, local, destroy in ((0, 100, True, False), (2, 100, True, False),
                                           (1, 200, True, False), (1, 100, False, False),
                                           (1, 100, True, True)):
            sent.clear()
            u.write(u.obj + 0xc, 0x21, 0, 23)
            u.write(u.obj + 0x1bc, 0)
            u.write(u.obj + 0x47c, team)
            u.write(u.obj + 0x4c8, u.tmp if local else 0)
            u.write(u.obj + 0x518, flag)
            for _ in range(2):
                for reg, value in ((UC_X86_REG_ECX, u.obj), (UC_X86_REG_EDX, u.table),
                                   (UC_X86_REG_EBX, 0), (UC_X86_REG_ESI, u.world),
                                   (UC_X86_REG_EBP, base)):
                    u.cpu.reg_write(reg, value)
                u.execute(0x51d28c, 0x51d3a1 if destroy else 0x51d483)
            self.assertEqual(sent, [0x17, 0x21, 23] if destroy else [])

    def test_installed_ranges(self):
        """按虚拟地址逐段核对已登记客户端，整文件不同不能单凭版本名推定代码一致。"""
        from exe_disasm import load_pe
        from version_manifest import load_sources
        try:
            path = load_sources()['client'] / 'DNF.exe'
        except (FileNotFoundError, ValueError) as err:
            self.skipTest(str(err))
        if not path.is_file():
            self.skipTest('已登记的素材目录没有 DNF.exe')
        exe, _, _, offset = load_pe(path)
        evidence = json.loads(DATA.with_name('dungeon-exe.json').read_text('utf8'))
        for group in ('monster_master', 'party_control', 'party_damage', 'summon_owner',
                      'monster_die_effect', 'room_rest', 'monster_hit_reaction', 'boss_finale', 'dungeon_result'):
            for entry in evidence['ranges'][group]:
                lo, hi = int(entry['start'], 16), int(entry['end'], 16)
                region = exe[offset(lo):offset(hi - 1) + 1]
                self.assertEqual(hashlib.sha256(region).hexdigest(), entry['sha256'], (group, hex(lo)))

    def test_choice(self):
        """同一组坐标、目标、攻击者和负载输入也交给 Rust 的正式选人入口。"""
        cpu = OriginalMaster()
        for case in json.loads(DATA.read_text('utf8')):
            expected = case.pop('choice')
            actor = expected[0]
            msg = [] if actor == case['players'][0][0] else [6,2,0x211,10000,actor]
            self.assertEqual(cpu.run_master(**case), (expected,msg,4000),case)

    def test_schedule(self):
        """状态限制、候选排除、无主立即接管与房主身份均由原指令判断。"""
        cpu = OriginalMaster()
        players = [[11,650,100,0],[22,500,100,0]]
        for kw in [dict(now=1999),dict(state=1),dict(state=3),dict(host=False,assigned=False)]:
            self.assertEqual(cpu.run_master(players,**kw),(None,[],2000))
        self.assertEqual(cpu.run_master(players,state=2),([22,100],[6,2,0x211,10000,22],4000))
        self.assertEqual(cpu.run_master(players,assigned=False,now=1,state=3),([22,100],[6,2,0x211,10000,22],2001))
        self.assertEqual(cpu.run_master(players,exclude=[22]),([11,250],[],4000))
        self.assertEqual(cpu.run_master(players,exclude=[11,22]),(None,[],4000))

    def test_host_slot(self):
        """从 26 读取后的席位存储开始，执行四人表查找和怪物安装控制者，到 4A8E70 判断本机。"""
        u = OriginalMaster()
        module = u.module
        party, slot, actor, local = 0x2058000, 0x2059000, 0x2020000, 0x2030000
        u.write(module+0x100+0xa4,0x93ff80)
        u.write(0x108bdd8,0x205a000)
        u.write(0x108c6cc,party)
        u.write(0x10dc134,local)
        u.write(party+0x10,0,0,slot,0)
        u.write(slot+0x288,actor)
        for seat,expected in [(-1,local),(0,local),(4,local),(2,actor)]:
            u.call(0x403d00,u.call(0xbdec50,0),seat)
            self.assertEqual(u.call(0x93f7b0,module),expected)
        u.write(u.obj+0x20,321)
        # 已运行过首次 AI 初始化。使用原始怪物表的 +16C 访问器，安装远端不需网络运动接口。
        u.cpu.mem_write(u.obj+0x26bd,b'\x01')
        u.write(u.obj,0xdf48a4)
        u.call(0x5008f0,u.obj,actor)
        self.assertEqual(u.read(u.obj+0x2654),2321)
        self.assertEqual(u.read(u.obj+0x4c8),actor)
        self.assertEqual(u.call(0x4a8e70,u.obj),0)
        u.write(0x10dc134,actor)
        self.assertEqual(u.call(0x4a8e70,u.obj),1)

    def test_receive_master(self):
        """将发送分支的三个实参写回原读取游标，走原角色表、世界查找、类型判断与换主。"""
        u = OriginalMaster()
        choice,fields,_ = u.run_master([[11,650,100,0],[22,500,100,0]])
        self.assertEqual(choice[0],22)
        payload = b''.join(v.to_bytes(2,'little') for v in fields[2:])
        self.assertEqual(u.receive_assignment(payload),22)

    def test_confused_mob_credit(self):
        """原 +22D8 初值和无主怪物的 +2BC 空返回。有效角色先命中过时不覆盖其编号。"""
        u = OriginalMaster()
        c = u.cpu
        victim = 0x2068000
        u.write(victim, u.table, 700, 100, 0x211, 0, 10002)
        c.reg_write(UC_X86_REG_ESI, victim)
        c.emu_start(0x4c1650, 0x4c165a, count=1)
        self.assertEqual(u.read(victim + 0x22d8), 65535)
        self.assertEqual(u.call(0x7ae9d0, u.obj), 0)
        for previous in (65535, 11):
            u.write(victim + 0x22d8, previous)
            u.call(0x501600, victim, u.obj)
            self.assertEqual(u.read(victim + 0x2434), u.obj)
            self.assertEqual(u.read(victim + 0x22d8), previous)

    def test_summon_owner_and_master(self):
        """原 16 的召唤来源、06 的控制者和 2BC 追溯的角色可以不同，移除顺序各自生效。"""
        u = OriginalMaster()
        c = u.cpu
        # 与角色表 DF1044 一样，角色的 +2BC 指回本人。坐标读取沿用测试接口。
        u.run_master([[11,650,100,0],[22,500,100,0]])
        root, other, parent = 0x2020000, 0x2024000, 0x2060000
        hero_table = 0x205a000
        c.mem_write(hero_table, bytes(c.mem_read(u.table,0x6d0)))
        u.write(hero_table+0x2bc,u.read(0xdf1044+0x2bc))
        u.write(root,hero_table)
        u.write(other,hero_table)
        u.write(parent,u.table,450,100,0x211,0,10001)
        u.write(parent+0x4c8,other)
        for mob, caller in [(parent,root),(u.obj,parent)]:
            # 9457F8…945806 在世界对象查找和类型检查通过后安装召唤来源。
            c.reg_write(UC_X86_REG_EDI, mob)
            c.reg_write(UC_X86_REG_EBP,u.stack)
            c.reg_write(UC_X86_REG_ESP,u.stack-0x400)
            u.write(u.stack-0x18,caller)
            c.emu_start(0x9457f8,0x945806,count=2000)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP),0x945806)
            self.assertEqual(u.call(0x7aea00,mob),caller)
            self.assertEqual(u.call(0x7ae9d0,mob),root)
        self.assertEqual(u.call(0x4a8e70,u.obj),1)
        c.mem_write(u.obj+0x26bd,b'\x01')
        u.call(0x5008f0,u.obj,other)
        self.assertEqual(u.call(0x4a8e70,u.obj),0)
        self.assertEqual(u.call(0x4bb110,u.obj),other)
        self.assertEqual(u.call(0x7ae9d0,u.obj),root)
        # 501600 分别保存直接攻击对象和沿召唤链追溯的角色号，不会把控制者 22 当成击杀者。
        victim = 0x2068000
        u.write(victim,u.table,700,100,0x211,0,10002)
        u.call(0x501600,victim,u.obj)
        self.assertEqual(u.read(victim+0x2434),u.obj)
        self.assertEqual(u.read(victim+0x22d8),11)
        for removed, stop, expected in [(parent,0x505e07,root),(root,0x505e19,0)]:
            c.reg_write(UC_X86_REG_ESI,u.obj)
            c.reg_write(UC_X86_REG_EBX,removed)
            c.reg_write(UC_X86_REG_ESP,u.stack-0x400)
            c.emu_start(0x505d99,stop,count=2000)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP),stop)
            self.assertEqual(u.call(0x7aea00,u.obj),expected)
            self.assertEqual(u.call(0x7ae9d0,u.obj),expected)
            self.assertEqual(u.call(0x4bb110,u.obj),other)
