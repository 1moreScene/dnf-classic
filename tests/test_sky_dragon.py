"""龙人之塔。枚举地图，隔离执行 Citris-60 工厂、格挡、暴击、心脏攻击和分身请求。"""
import os
import subprocess
import unittest
from collections import Counter

from test_monster_slot_evidence import ROOT, Constructors, dispatch
import test_expeller
from reference_game_windows_exe import OriginalGameWindows
from audit_skycastle_expellers import load_inputs, monster_rows


def scene():
    """保留 EXE 的虚表和数值处理，隔离场景对象的查询。"""
    exe = OriginalGameWindows()
    obj, table = exe.manager, 0xe1b814
    exe.write(obj, table)
    calls = []
    return exe, obj, table, calls, test_expeller.Expeller.record_stubs(exe, calls)


class SkyDragon(unittest.TestCase):
    """原版指令与项目战斗测试分开，避免以实现生成期望值。"""

    def test_rooms(self):
        """普通、指定、封印图去重。三个领主摆放行保留 MAP 下标。"""
        example = ROOT / os.environ.get('CARGO_TARGET_DIR', 'target') / 'debug/examples/dungeon_object_audit'
        if os.name == 'nt':
            example = example.with_suffix('.exe')
        pvf, census = load_inputs(example if example.exists() else None)
        layout = census['dungeons']['11']
        self.assertFalse(layout['errors'])
        rooms = set(layout['rooms'] + layout['specified'] + layout['seals'])
        self.assertEqual(rooms, set(range(1601, 1621)) | {60001})
        counts = Counter()
        bosses = []
        for room in sorted(rooms):
            raw = pvf.read(census['maps'][str(room)]['path']).decode('cp949', 'replace')
            for n, (index, *_, kind) in enumerate(monster_rows(raw)):
                counts[index] += 1
                if kind != '[normal]':
                    bosses.append((index, room, n, kind))
        self.assertEqual(counts, {50: 95, 51: 100, 70: 34, 71: 3, 72: 46})
        self.assertEqual(bosses, [(71, r, n, '[boss]') for r,n in [(1601,15),(1615,18),(1619,15)]])

    def test_classes(self):
        """7C22C0 与最终虚表。两个龙人模板使用同一派生类。"""
        image = Constructors()
        for index, name, vt, update, switch, ai in [
            (50,'CNDrakeSerimalion','e14104','802180','802260','800670'),
            (51,'CNDrakeLooseSerimalion','e1489c','802560','8023d0','800670'),
            (70,'CNDracoMirkius','e1b11c','7fce00','7fe190','7fcd10'),
            (72,'CNDracoMirkius','e1b11c','7fce00','7fe190','7fcd10'),
            (71,'CNDracoLakius','e1b814','7fd150','7fe190','7fdf50'),
        ]:
            label, _, *addresses = dispatch(image, index)
            self.assertEqual([label, *addresses], [name, vt, update, switch, ai])

    def test_initial_mode(self):
        """原版 +60C 在模式零只发出一次 +618，下一轮才分派新模式。"""
        for vt, role in [(0xe14104, 0), (0xe1489c, 0), (0xe1b11c, 0),
                         (0xe1bf0c, 0), (0xe1b814, 3)]:
            m, obj, _, calls, stub = scene()
            m.write(obj, vt)
            m.write(obj + 0x22dc, 0)
            m.write(obj + 0x2268, role)
            m.write(obj + 0x2430, 0x2020000)
            m.write(0x108c6e8, 0x2030000)
            m.write(0x2030000, 0x2040000)
            m.write(0x204008c, 0x2050000)
            stub(0x2050000, 0, 0x2060000)
            self.assertEqual(m.read(vt + 0x6dc), 0x500d20)
            for offset in [0x98, 0x9c, 0x44]:
                stub(m.read(vt + offset))
            for addr in [0x50b180, 0x92b830, 0x7fdbe0, 0x4a8e70]:
                stub(addr)
            stub(0x40ecb0, 1)
            change = m.read(vt + 0x618)
            stub(change, 1)
            m.call(m.read(vt + 0x60c), obj)
            self.assertEqual([c for c in calls if c[0] == change], [(change, 15 if role else 13)])

    def test_alert_projectile(self):
        """执行 7FECC0，仅通过 +1C0 的来源继续查角色，STUCK 不拦截通知。"""
        for passive, particle in [(0, 0), (0, 1), (1, 0), (1, 1)]:
            m, obj, _, calls, stub = scene()
            vt, source = 0xe1b11c, 0x2020000
            m.write(obj, vt)
            m.write(source, vt)
            m.write(obj + 0x3030, 5000, 60)
            stub(0x4a8e70, 0, 1)
            stub(0x92b830)
            stub(0xbc3b90, 0, 5001)
            stub(0x7fe970, 3)
            self.assertEqual(m.read(vt + 0x1c0), 0x4f8d30)
            stub(m.read(vt + 0x2c), 1, passive)
            m.write(source + 0xc8, 0x2030000)
            m.write(0x2030078, particle)
            owner = m.read(vt + 0x2bc)
            stub(owner)
            for stuck in [0, 1]:
                calls.clear()
                m.call(0x7fecc0, obj, source, 0, stuck)
                self.assertIn((m.read(vt + 0x2c), 0x21), calls)
                self.assertEqual(calls.count((owner,)), passive and particle)
                self.assertEqual(calls[-1], (0x7fe970, source, 0, stuck))

    def test_heart_assignment(self):
        """贯通 7FD070、4BE060 和 4C3A30，核对实写 HP 与 14h 的差额。"""
        from reference_hp_request_exe import OriginalHpRequest
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP

        class HeartRequest(OriginalHpRequest):
            """控制权按调用对象区分，攻击者在本席，受体允许位于另一席。"""

            def __init__(self):
                """保留 4BBE00 的原写入顺序，只拦截网络发送器的外部接口。"""
                super().__init__()
                self.reports = []
                for offset, name, pop in [(0x20, 'byte', 4), (0x34, 'block', 8)]:
                    address = self.code + 0x7600 + offset
                    self.cpu.mem_write(address, bytes([0xc2, pop, 0]))
                    self.write_i(self.writer_table + offset, address)
                    self.request_callbacks[address] = name
                    self.cpu.hook_add(UC_HOOK_CODE, self.send, begin=address, end=address)

            def send(self, cpu, address, size, data):
                """0Ch 仍由原夹具校验。另记录 14h 的身份、接触、差值和实际 HP。"""
                stack = cpu.reg_read(UC_X86_REG_ESP)
                value = self.read_i(stack + 4)
                kind = self.request_callbacks[address]
                if kind == 'begin':
                    self.report = value == 0x14 and self.read_i(stack + 8) == 2
                if not self.report:
                    return super().send(cpu, address, size, data)
                if kind == 'begin':
                    self.fields = []
                elif kind == 'send':
                    self.reports.append(self.fields)
                elif kind == 'block':
                    self.fields.append(int.from_bytes(cpu.mem_read(value, self.read_i(stack + 8)), 'little'))
                else:
                    self.fields.append(value & 0xff if kind == 'byte' else value)
                cpu.reg_write(UC_X86_REG_EAX, 0)

            def controlled(self, cpu, address, size, data):
                """对应 7FD0BA 和 4BE060 的两次独立 4A8E70 查询。"""
                local = cpu.reg_read(UC_X86_REG_ECX) != self.actor or self.environment['controlling']
                cpu.reg_write(UC_X86_REG_EAX, int(local))

        m = HeartRequest()
        m.write_i(m.actor_table + 0x40c, 0x4be060)
        m.cpu.mem_write(0x507fa0, bytes.fromhex('c20c00'))
        m.cpu.mem_write(m.read_i(0xe1b814 + 0x40), bytes.fromhex('b811020000 c3'))
        m.cpu.mem_write(m.read_i(0xe1b814 + 0x44), bytes.fromhex('b810270000 c3'))
        m.cpu.mem_write(m.read_i(0xe1b814 + 0x23c), bytes.fromhex('b808000000 c3'))
        for hp, controlling in [(1, True), (2, True), (3, True), (101, True), (101, False)]:
            m.reports.clear()
            m.request(dict(environment=dict(maximum=[1000], controlling=controlling, overkill_eligible=False,
                                            now_ms=17),
                           state=dict(value=hp, dead=False, synchronization_started_ms=-1), operations=[]))
            m.calls = []
            source = m.allocate(0x3100)
            m.write_i(source, 0xe1b814)
            m.protect(source + 0x20dc, 1)
            contact = m.allocate(48)
            # OriginalSkills 的 438B60 从测试槽直接读取单精度坐标。
            for i, bits in enumerate([0x3fc00000, 0x40000000, 0x40400000, 0x40800000, 0x40a00000, 0x40c00000]):
                m.write_i(contact + 8 * i, bits)
            m.call(0x7fd070, [m.actor, contact, 0], receiver=source)
            remaining = hp // 3 if controlling else hp
            self.assertEqual(m.call(0x402180, [], receiver=m.actor + 0x1ae4), remaining)
            delta = hp - hp // 3
            self.assertEqual(m.reports, [[0x211, 10000, 37, 501, 0x3fc00000, 2, 3, 4, 5, 6,
                                          delta, delta, remaining, 1, 0, 0]])

    def test_wing_reaction(self):
        """801610 只覆盖非 STUCK、非霸体命中的 +118，8A2657 对应 knuck back。"""
        m, obj, _, calls, stub = scene()
        src, atk, ani, vt = 0x2020000, 0x2030000, 0x2040000, 0xe14104
        m.write(obj, vt)
        m.write(src, vt)
        m.write(obj+0xd8, ani)
        stub(m.read(vt+0x1a8),0,atk)
        stub(0x50a220,3)
        # 保留原传参地址与数值，只将 404540 的字段写入简化为镜像记录。
        m.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
        for stuck, armor, frame, blocked, expected in [(0,0,0,0,2),(1,0,0,0,0),(0,1,0,0,0),(0,0,1,0,0),(0,0,0,1,0)]:
            m.write(obj+0x4a0,armor)
            m.write(obj+0x4e0,blocked)
            m.write(ani+0x9c, (ani+0x9c)+(m.read(0x1164310)^frame))
            m.write(atk+0x118,0)
            m.call(m.read(vt+0x274),obj,src,0,stuck)
            self.assertEqual(m.read(atk+0x118),expected)

    def test_blue_resources(self):
        """51 使用 new_flydragon。核对同名旧资源，防止跨目录拼接 ETC 和攻击资料。"""
        from test_monster_slot_evidence import Archive, registry
        pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
        live=registry(pvf,'monster')[51]
        self.assertEqual(live,'monster/new_flydragon/looseseri.mob')
        old='monster/flydragon/looseseri.mob'
        for path,effect,exists in [(live,'DashEffect.ani',False),(old,'LooseSpecialAttackEffect.ani',True)]:
            script=pvf.read(path).decode('cp949','replace')
            etc=script.split('[etc motion]')[1].split('[/etc motion]')[0].split(chr(96))[1::2]
            self.assertEqual(etc[0],'LooseSeriAnimation/SpecialAttack.ani')
            self.assertEqual(etc[4],'LooseSeriAnimation/'+effect)
            self.assertEqual((path.rsplit('/',1)[0]+'/'+etc[0].lower()) in pvf.by_path,exists)
        self.assertEqual(registry(pvf,'passiveobject')[50806],'passiveobject/monster/flydragon/bouncer1.obj')
        self.assertIn('passiveobject/monster/flydragon/particle/bouncer.ptl',pvf.by_path)

    def test_blue_range(self):
        """直接调用 +6F0，覆盖横向距离两端、背向、攻击中、已收到命令与计时器。"""
        m, obj, _, calls, stub = scene()
        vt, target = 0xe1489c, 0x2020000
        m.write(obj, vt)
        m.write(target, vt)
        self.assertEqual(m.read(vt+0x6f0), 0x802700)
        # 坐标、当前状态和计时器读测试字段。800A80 与 4467F0 执行原比较。
        m.cpu.mem_write(m.read(vt+0x98), bytes.fromhex('8b4104 c3'))
        m.cpu.mem_write(m.read(vt+0x23c), bytes.fromhex('8b4108 c3'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0xbc3b90, bytes.fromhex('8b01 c3'))
        stub(m.read(vt+0xcc),0,1)
        stub(m.read(vt+0x3b0),1)
        stub(m.read(vt+0x108),1)
        stub(0x800920,1)
        stub(0xbc3c70)
        stub(0xbc3bf0,2)
        m.write(obj+4,500)
        for dx, elapsed, state, previous, present, fire in [
            (200,10000,0,0,1,False),(201,9999,0,0,1,False),
            (201,10000,0,0,1,True),(-300,10000,0,0,1,True),
            (301,10001,0,0,1,False),(250,10000,8,0,1,False),
            (250,10000,0,18,1,False),(250,10000,0,0,0,False),
        ]:
            calls.clear()
            m.write(obj+8,state)
            m.write(obj+0x2430,target if present else 0)
            m.write(obj+0x3110,previous,0)
            m.write(obj+0x30e0,elapsed)
            m.write(obj+0x3108,10000)
            m.write(target+4,500+dx)
            m.call(0x802700,obj)
            self.assertEqual([c for c in calls if c[0]==0x800920],[(0x800920,18)] if fire else [])
            self.assertEqual((0xbc3bf0,10000,0) in calls,fire)
            self.assertEqual(m.read(obj+0x3114),0)

    def test_blue_message(self):
        """8027C0 接到 12h 只改命令。802560 在准备标记与动画帧同时满足时仅发一次。"""
        m, obj, _, calls, stub = scene()
        vt, ani, particle, table = 0xe1489c, 0x2020000, 0x2030000, 0x2040000
        m.write(obj,vt)
        m.write(particle,table)
        m.write(table+0x1c,0x2050000)
        stub(0x2050000,0,particle)
        stub(0x501aa0,0,18)
        stub(0x801ec0)
        stub(m.read(vt+0x3b0),1)
        stub(m.read(vt+0x108),1)
        stub(m.read(vt+0x100),0,ani)
        stub(m.read(vt+0x23c),0,0)
        stub(m.read(vt+0xc4),1)
        stub(0x522090,2)
        shot = m.read(vt+0x2cc)
        stub(shot,13)
        m.write(obj+0x3110,-1,0,particle)
        m.call(m.read(vt+0x5ec),obj)
        self.assertEqual((m.read(obj+0x3110),m.read(obj+0x3114)),(18,0))
        # 无准备时进入撤层分支。仅给原版加密字段分配隔离存储。
        m.write(0x1298bc8,0x2060000)
        m.write(0x2060044,0x2061000,0x2062000)
        m.write(ani+0xf8,3)
        m.call(0x802560,obj)
        self.assertEqual(m.read(obj+0x3110),0xffffffff)
        self.assertFalse(any(c[0]==shot for c in calls))
        m.write(obj+0x3110,18,1)
        for frame, count in [(2,0),(3,1),(4,1)]:
            m.write(ani+0xf8,frame)
            m.call(0x802560,obj)
            self.assertEqual([c[1] for c in calls if c[0]==shot],[50806]*count)

    def test_cage_first_contact(self):
        """直接执行 267 的 +268，非活动对象不占用，先到的活动对象不因 STUCK 或第二次命中被替换。"""
        m, obj, _, calls, stub = scene()
        vt, av, a, b = 0xd9f70c, 0xe1b814, 0x2020000, 0x2030000
        m.write(obj,vt)
        self.assertEqual(m.read(vt+0x248),0x4fed50)
        self.assertEqual(m.read(vt+0x268),0x623830)
        for target in (a,b):
            m.write(target,av)
        m.cpu.mem_write(m.read(av+0x2c),bytes.fromhex('8b4104 c20400'))
        for off, value in [(0x98,101),(0x9c,205),(0xa0,33)]:
            stub(m.read(av+off),0,value)
            if m.read(vt+off)!=m.read(av+off):
                stub(m.read(vt+off),0,value)
        move = m.read(av+0x84)
        stub(move,3)
        stub(m.read(vt+0x2ec),1)
        stub(m.read(vt+0x360),1)
        stub(0x4ffc00,1)
        stub(0x4aa6d0,3)
        for first,second in [(a,b),(b,a)]:
            calls.clear()
            m.write(obj+0x880,0)
            m.write(second+4,0)
            m.call(0x623830,obj,second,0,0)
            self.assertEqual(m.read(obj+0x880),0)
            for target in (first,second):
                m.write(target+4,1)
                m.call(0x623830,obj,target,0,int(target==first))
            self.assertEqual(m.read(obj+0x880),first)
            self.assertEqual([c for c in calls if c[0]==move],[(move,101,204,33)])

    def test_guard(self):
        """格挡标记打开和关闭分别测试，执行原乘数与 FPU 转换。"""
        m, obj, vt, _, stub = scene()
        src, atk, out = 0x2020000, 0x2030000, 0x2040000
        m.write(src, vt)
        stub(0x5067a0, 2, 0)
        stub(m.read(vt + 0x1a8), 0, atk)
        for enabled, kind, expected in [(0,0,100),(1,0,34),(1,1,25),(1,2,100)]:
            m.write(obj+0x3008, enabled)
            m.write(atk+0x18, 0)
            m.write(atk+0x178, kind)
            m.write(out, 100)
            response = m.call(m.read(vt+0x32c), obj, out, src)
            self.assertEqual(response, 2 if enabled else 0)
            self.assertEqual(m.read(out), expected)

    def test_critical(self):
        """+314 在公共结算之后只按第一个输出字节翻倍。"""
        m, obj, vt, _, stub = scene()
        stub(0x5074e0, 6, 61)
        for flag in (0,1):
            m.write(0x2030000,flag)
            self.assertEqual(m.call(m.read(vt+0x314),obj,0x2030000,0,0,0,0,0),61*(1+flag))

    def test_heart(self):
        """+40C 的实参是商。STUCK 不应重复扣血。"""
        m, obj, vt, calls, stub = scene()
        src = 0x2020000
        m.write(src, vt)
        stub(0x507fa0,3)
        stub(m.read(vt+0x23c),0,8)
        stub(0x402180,0,1)
        stub(0x4a8e70,0,1)
        stub(m.read(vt+0x2c),1,1)
        stub(m.read(vt+0x240),0,101)
        request = m.read(vt+0x40c)
        stub(request,3)
        stub(0x4bbe00)
        for stuck in (1,0):
            calls.clear()
            result = m.call(0x7fd070,obj,src,0,stuck)
            self.assertEqual(result,0 if stuck else 68)
            self.assertEqual([c for c in calls if c[0]==request],[] if stuck else [(request,33,0,obj)])

    def test_get_up(self):
        """隔离执行原版 7FDD70，核对普通怪物不发请求，领主直接取攻击槽三。"""
        m, obj, vt, calls, stub = scene()
        stub(0x4a8e70,0,1)
        stub(0x407070,1)
        state = m.read(vt+0x2a0)
        stub(state,5)
        for role in (0,3,8):
            calls.clear()
            m.write(obj+0x2268,role)
            m.call(0x7fdd70,obj)
            self.assertEqual([c[1] for c in calls if c[0]==state],[8] if role else [])
            self.assertEqual([m.read(c[1]) for c in calls if c[0]==0x407070],[3] if role else [])

    def test_copy_master(self):
        """分身入场清空 +4C8，房主随即使用公共代价函数，已有控制者才有两秒门。"""
        from test_monster_control import OriginalMaster
        u = OriginalMaster()
        vt = 0xe1b814
        self.assertEqual([u.read(vt+x) for x in (0x10,0x344,0x628,0x6c0)],
                         [0x504ae0,0x5008f0,0x501bb0,0x50fc30])
        # 从入场的 +344 调用执行至控制者写回，跳过与分配无关的后续初始化。
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_ESP
        u.write(u.obj,vt)
        u.write(u.obj+0x4c8,0x2020000)
        u.write(u.obj+0x20,5)
        u.write(u.obj+0x26bd,1)
        u.cpu.reg_write(UC_X86_REG_ESI,u.obj)
        u.cpu.reg_write(UC_X86_REG_ESP,u.stack)
        u.cpu.emu_start(0x504b32,0x504b3f,count=10000)
        self.assertEqual((u.read(u.obj+0x4c8),u.read(u.obj+0x2654)),(0,2005))
        u.write(u.obj,u.table,-10000,0)
        players = [[11,57,330,1],[22,27,330,0]]
        self.assertEqual(u.run_master(players,assigned=False,now=1),
                         ([22,10191],[6,2,0x211,10000,22],2001))
        self.assertEqual(u.run_master(players,now=1999),(None,[],2000))
        self.assertEqual(u.run_master(players,state=18,now=2000),(None,[],2000))

    def test_split(self):
        """7FDBE0 以地图角色、当前生命和左右通行为门限，仅一次状态十八。"""
        m, obj, vt, calls, stub = scene()
        stub(0x4a8e70,0,1)
        stub(m.read(vt+0x23c),0,0)
        stub(m.read(vt+0x244),0,100)
        stub(m.read(vt+0x98),0,400)
        stub(m.read(vt+0x9c),0,250)
        place = m.read(vt+0xb8)
        stub(place,3,1)
        stub(0x92b830,0,1)
        stub(0x407070,1)
        stub(0x51e7f0,0,123)
        state = m.read(vt+0x2a0)
        stub(state,5)
        stub(0x557bf0)
        # 让原虚调用每次读取当前 HP，避免运行中改写已经翻译的代码。
        m.cpu.mem_write(m.read(vt+0x240), bytes.fromhex('8b4104 c3'))
        for role, hp, used, expected in [(3,50,0,False),(0,49,0,False),(3,49,1,False),(3,49,0,True)]:
            calls.clear()
            m.write(obj+0x2268,role)
            m.write(obj+0x3016,used)
            m.write(obj+4,hp)
            m.call(0x7fdbe0,obj)
            self.assertEqual([c[1:] for c in calls if c[0]==place],[(320,250,0),(480,250,0)] if expected else [])
            self.assertEqual([c[1] for c in calls if c[0]==state],[18] if expected else [])

    def test_runtime(self):
        """正式战斗路径覆盖双方身份、命中、分身、牢笼和 AI 模式回归。"""
        subprocess.run(['cargo','--config','profile.dev.package.dnf-game.opt-level=0',
                        '--config','profile.dev.package.dnf-game.debug=0','test','--offline',
                        '-p','dnf-game','-p','dnf-protocol','--lib','--','sky_dragon','fountain_pursuit',
                        'monster_message_words','monster_down_catalog','monster_attack_catalog'],cwd=ROOT,check=True)


if __name__ == '__main__':
    unittest.main()
