"""复核斯顿雪域原 PVF 的目录、缺失 ANI 与运行时发射器，禁止借用其他目录的同名文件。"""
import hashlib
import re
import unittest
from pathlib import Path

from audit_death_actions import registry, relative
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from version_manifest import load_sources
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

ROOT = Path(__file__).resolve().parents[1]
GATES = (30518, 30519, 30528)
TOTEMS = (8440, 8442)


def strings(body, tag):
    """只读当前字段，保留每个空占位符，不会把封印门的第三项提前成第一项。"""
    group = body.split('['+tag+']', 1)[1].split('[/'+tag+']', 1)[0]
    return re.findall(r'`([^`]*)`', group)


def put(m, addr, value):
    """在隔离映像安装带终止符的原版宽字符串。"""
    m.cpu.mem_write(addr, value.encode('utf-16le')+bytes(2))


def run(m, start, end, this=0):
    """以独立调用栈运行已定位的原指令区间。"""
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
    m.cpu.reg_write(UC_X86_REG_ECX, this)
    m.run(start, end)


def missing_resource(m, ani):
    """保留 ADE260、ADDF90 和重置链。隔离模板查找、时钟及分配器。"""
    for pc, n in [(0x405070, 0), (0xAE0B80, 0), (0xBC3E90, 1), (0xAE1C30, 0), (0xAE0AA0, 0),
                  (0x578450, 0), (0xB3EFF0, 6), (0xB3EEB0, 5)]:
        m.stub(pc, n, n)
    m.stub(0xC487D4, 0, result=ani+0x800)


class SitMachine(PassiveActionMachine):
    """复用原 05h 输出接口，在同一份隔离映像里回送控制席提交的字段。"""

    def stub(self, address, *args, **kwargs):
        """通用物件探针会隔离重置入口，在这里完整执行它。"""
        if address != 0xAE4D40:
            super().stub(address, *args, **kwargs)

    def __init__(self):
        """固定 CNAIMonster 普通身份与活体的无异常输入，替换坐标、声音和时钟服务。"""
        super().__init__()
        self.actor, self.down, self.idle, self.ani = (self.obj+i for i in (0x9000, 0xD000, 0xE000, 0x15000))
        self.frame = self.stack+0x400
        self.write(self.actor, 0xDF48A4)
        self.write(self.actor+0xB4, 0x211)
        self.write(self.actor+0x480, 1, -1)
        self.write(self.actor+0x4C8, 11)
        self.write(self.actor+0x3018, 1)
        self.write(self.actor+0x1F20, -1)
        self.write(self.actor+0xD8, self.down)
        self.write(self.actor+0x1AF4, self.idle)
        # 复用原测试整数池。状态更新由 4CBC26 写回，读取经过原 402180。
        initial = {0x1E20: 4, 0x20DC: 0, 0x30: 0, 0x1ED4: 1000, 0x1F68: 0, 0x1E58: 17}
        for index, (offset, value) in enumerate(initial.items(), 10):
            field = self.actor+offset
            self.write(field, field+index, index)
            for table in (0x5100, 0x5200):
                addr = self.obj+table+4*index
                self.write(addr, addr ^ value)
        for pc, n in [(0x7A6D30, 0), (0x4BAA60, 1), (0x4C9040, 6), (0x4C8F20, 6), (0x5004F0, 3),
                      (0x522130, 2), (0x4C9380, 2), (0x4BBCA0, 1), (0x7A69D0, 1), (0xAD5C10, 0),
                      (0xADE170, 1), (0x438B60, 0), (0xBC3BF0, 2), (0x4BF5E0, 2), (0xB491B0, 0),
                      (0xBC3C70, 0), (0xAD9070, 1), (0xAE4FA0, 1), (0xAE3E70, 0), (0xAE3FC0, 0),
                      (0x501530, 2)]:
            self.stub(pc, n, n)
        self.stub(0x51CC50, 2, 2, result=self.actor)
        self.stub(0xC5BA03, 0, 5, result=self.actor)
        self.network = self.read(0x108C6E8)
        self.cpu.mem_map(0x2100000, 0x100000)
        world = self.obj+0x11000
        self.write(self.network+0x10A060, world)
        self.write(world+0x90, self.actor)
        self.inputs = []
        for slot, size in [(0x54, 2), (0x50, 1)]:
            pc = self.stop+0x300+slot
            self.write(self.read(self.network)+slot, pc)
            self.cpu.hook_add(UC_HOOK_CODE, self.read_field, size, begin=pc, end=pc)

    def install(self, action, body):
        """从原 5124DF 建立坐起 ACT。以原脚本的已解析路径衔接 AE8269 主体分配分支。"""
        filename = self.obj+0x13000
        missing_resource(self, self.ani)
        self.cpu.mem_write(self.action, bytes(0x2F0))
        self.stub(0x401E80, 0, 1, result={0x2F0: self.action, 0x170: self.ani})
        self.stub(0xB30C10, 0, result=filename)
        self.stub(0x43DBA0, 0)
        for i, pc in enumerate([0x894680, 0xB47900, 0xC07BA0]):
            self.stub(pc, 0, result=self.ani+0x1100+i*0x100)
        self.stub(0xAE8BB0, 3, 3)
        put(self, filename, action)
        self.write(self.frame+8, self.obj+0x10000)
        self.cpu.reg_write(UC_X86_REG_EBP, self.frame)
        self.cpu.reg_write(UC_X86_REG_EBX, self.actor)
        run(self, 0x5124DF, 0x512585)
        assert [a[1:] for pc, _, a in self.log if pc == 0xAE8BB0] == [[filename, 0]]
        put(self, filename, body)
        self.write(self.slots+4, filename)
        self.write(self.slots+0x18, len(body))
        self.cpu.reg_write(UC_X86_REG_EDI, self.slots)
        self.cpu.reg_write(UC_X86_REG_EBX, self.action)
        self.cpu.reg_write(UC_X86_REG_ESI, 0)
        run(self, 0xAE8269, 0xAE82DB)
        self.write(self.action+0x7C, self.actor)

    def read_field(self, cpu, pc, instruction_size, size):
        """将 4FD040 的各字段交给 942C54 的原 u8、u16 读取调用。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        cpu.mem_write(self.read(sp+4), self.inputs.pop(0).to_bytes(size, 'little'))
        cpu.reg_write(UC_X86_REG_ESP, sp+8)
        cpu.reg_write(UC_X86_REG_EIP, self.read(sp))

    def receive_state(self, packet, local):
        """执行 942C54 的完整解包及 +238 调用，返回原动作状态和当前主体。"""
        self.write(0x10DC134, local)
        self.inputs = packet[2:]
        self.cpu.reg_write(UC_X86_REG_EBP, self.frame)
        self.cpu.reg_write(UC_X86_REG_ESI, self.network)
        run(self, 0x942C54, 0x942DC4)
        assert not self.inputs
        return self.call(0x402180, self.actor+0x1E20), self.call(0x4A6B90, self.actor)

    def update_state(self, begin, local):
        """保留原恢复段、坐起段和队列提交，控制席和观察席仅切换本机角色。"""
        self.write(0x10DC134, local)
        self.cpu.reg_write(UC_X86_REG_EBP, self.frame)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        run(self, begin, 0x4CD007)
        self.packet.clear()
        self.call(0x4FD040, self.actor)
        return self.packet.copy()


class CharnakReferences(unittest.TestCase):
    """同时检查原声明、同名候选和各类资源的调用方。"""

    @classmethod
    def setUpClass(cls):
        """仅按怪物和被动对象登记表确定根路径。"""
        cls.pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        cls.mobs = registry(cls.pvf, 'monster')
        cls.obj = registry(cls.pvf, 'passiveobject')

    def body(self, owner):
        """只用 ASCII 标签和资源名，不依赖界面翻译。"""
        return ' '.join(self.pvf.read(owner).decode('cp949', 'replace').split())

    def declarations(self):
        """逐条从持有者脚本读取，并区分 PTL 模板的目录和创建者的目录。"""
        for i, tag, sub in [(56036, 'attack action', 7), (56452, 'sit action', 0)]:
            path = self.mobs[i]
            act = relative(path, strings(self.body(path), tag)[sub])
            for name in strings(self.body(act), 'SUB ANI' if i == 56036 else 'BASE ANI'):
                yield act, name
        for i in (8440, 30423):
            ptl = relative(self.obj[i], 'Particle/'+('totem_particle.ptl' if i == 8440 else 'DropBombTail.ptl'))
            for name in strings(self.body(ptl), 'object'):
                yield ptl, name
        for i in GATES:
            yield self.obj[i], strings(self.body(self.obj[i]), 'string data')[2]

    def test_paths(self):
        """21 条声明对应 19 个完整缺失路径，其他拼法和目录必须仍能独立区分。"""
        refs = list(self.declarations())
        missing = {relative(owner, name) for owner, name in refs}
        self.assertEqual((len(refs), len(missing)), (21, 19))
        self.assertFalse(missing & self.pvf.by_path.keys())
        for i in TOTEMS:
            self.assertEqual(strings(self.body(self.obj[i]), 'destroy particle'), ['Particle/totem_particle.ptl'])
        for i in range(6):
            path = relative(self.obj[8440], f'Animation/totem_pltcle{i}.ani')
            self.assertIn(path, missing)
            self.assertIn(path.replace('_pltcle', '_particle'), self.pvf.by_path)
        for i in range(8):
            self.assertIn(relative(self.mobs[56036], f'Animation/snake{i}.ani'), missing)
            self.assertIn(relative(self.obj[8061], f'Animation/snake{i}.ani'), self.pvf.by_path)
        for i in range(1, 4):
            self.assertIn(relative(self.obj[30423], f'Animation/DropBombTail{i}.ani'), missing)
            self.assertIn(f'passiveobject/character/gunner/animation/dropbombtail{i}.ani', self.pvf.by_path)
        self.assertEqual(sum(k.endswith('/barreldestroy.ptl') for k in self.pvf.by_path), 4)
        self.assertIn('passiveobject/monster/cosmofiend/particle/barreldestroy.ptl', missing)
        self.assertIn(relative(self.mobs[56452], 'Animation/Sit.ani'), missing)
        for owner in {p for p, _ in refs}:
            # 89AA90 的格式化结果交给原逆向扫描，正斜杠和反斜杠均保留末尾的目录分隔符。
            for path in (owner, owner.replace('/', '\\')):
                m = PassiveActionMachine()
                put(m, m.stack-0x400, path)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EAX, len(path))
                run(m, 0x89AAC1, 0x89AAF8)
                folder = bytes(m.cpu.mem_read(m.stack-0x400, len(path)*2)).decode('utf-16le').split('\0')[0]
                self.assertEqual(folder, path[:len(path)-len(owner.split('/')[-1])])

    def test_local_original(self):
        """另存的 Citris-60 与项目归档整体不同，独立比对所查声明文件及目标路径。"""
        try:
            path = load_sources()['client'] / 'Script.pvf'
        except (ValueError, FileNotFoundError):
            self.skipTest('未单独配置 Citris-60 目录')
        src = Archive.open(path)
        owners = set()
        for owner, name in self.declarations():
            owners.add(owner)
            self.assertNotIn(relative(owner, name), src.by_path)
        self.assertEqual(len(owners), 7)
        roots = {self.obj[i] for i in (*GATES, *TOTEMS, 30423, 8061)}
        roots.update(self.mobs[i] for i in (56036, 56452))
        for owner in owners | roots:
            self.assertEqual(src.read(owner), self.pvf.read(owner), owner)
        names = {name.split('/')[-1].lower() for _, name in self.declarations()}
        names.update(f'totem_particle{i}.ani' for i in range(6))
        self.assertEqual({p for p in src.by_path if p.rsplit('/', 1)[-1] in names},
                         {p for p in self.pvf.by_path if p.rsplit('/', 1)[-1] in names})

    def test_medusa_body(self):
        """蛇是动作的八个独立附层。8061 的主体和第 0、1、2 帧的石化烟都有独立有效引用。"""
        act = relative(self.mobs[56036], 'action/rangeattack.act')
        text = self.body(act)
        self.assertEqual([int(name[-5]) for name in strings(text, 'SUB ANI')], [6, 5, 4, 2, 0, 1, 3, 7])
        self.assertIn('[FRAME] 0 0 [DO BEHAVIOR] [ME] 1', text)
        self.assertIn('[CREATE PASSIVEOBJECT] [INDEX] 8061', text)
        self.assertIn(relative(act, strings(text, 'BASE ANI')[0]), self.pvf.by_path)
        attack = strings(self.body(self.mobs[56036]), 'attack info')[7]
        self.assertIn(relative(self.mobs[56036], attack), self.pvf.by_path)
        body = relative(self.obj[8061], strings(self.body(self.obj[8061]), 'basic action')[0])
        source = self.body(body)
        self.assertNotIn('[SUB ANI]', source)
        self.assertEqual(re.findall(r'\[FRAME\] (\d+) \1', source), ['0', '1', '2'])
        self.assertIn(relative(body, strings(source, 'BASE ANI')[0]), self.pvf.by_path)
        ptl = relative(body, re.search(r'\[PARTICLE\] `([^`]+)`', source)[1])
        self.assertEqual(strings(self.body(ptl), 'object'), ['../Animation/StoneSmoke.ani'])
        self.assertIn(relative(ptl, '../Animation/StoneSmoke.ani'), self.pvf.by_path)

    def test_emitters(self):
        """保留 OBJ 原目录、三种实际创建入口与 93DAD0 的查找结果分支，仅替换模板库和外部服务。"""
        self.assertEqual(hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        for i in (*GATES, *TOTEMS, 30423):
            factory = 0x61797B if i in GATES else 0x61241E if i == 30423 else 0x610BEA
            self.assertEqual(PassiveActionMachine().factory(i), factory)
            m = PassiveActionMachine()
            owner = self.obj[i]
            base = owner.rsplit('/', 1)[0]+'/'
            folder, filename, emit, template = (m.obj+k for k in (0x12000, 0x13000, 0x14000, 0x15000))
            put(m, folder, base)
            m.write(m.obj+0x21C, folder)
            m.write(m.obj+0x230, len(base))
            if i == 30423:
                filename = 0xDBF774
                name = bytes(m.cpu.mem_read(filename, 64)).decode('utf-16le').split('\0')[0]
                self.assertEqual(name, 'Particle/DropBombTail.ptl')
                start, stop, member = 0x6634E0, 0x663554, 0x87C
            elif i in GATES:
                row = strings(self.body(owner), 'string data')
                self.assertEqual(row[:3], ['', '', 'Particle/BarrelDestroy.ptl'])
                name = row[2]
                m.write(m.obj+0x544, m.slots, m.slots+len(row)*4)
                m.write(m.slots, 0, 0, m.custom)
                m.write(m.custom, 0, len(name))
                start, stop, member = 0x61F6A0, 0x61F7C0, 0x8E8
            else:
                name = strings(self.body(owner), 'destroy particle')[0]
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_EDI, m.action)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack+0x200)
                start, stop, member = 0x4ACF2C, 0x4ACF9C, 0x7A0
            if i != 30423:
                put(m, filename, name)
                m.stub(0xB30C10, 0, result=filename)
            found = relative(owner, name) in self.pvf.by_path
            self.assertEqual(found, i not in GATES)
            m.stub(0x401E80, 0, 1, result=emit)
            for address, count in [(0x450C50, 0), (0xB2FA10, 0), (0xB2FB10, 0), (0x93B790, 0),
                                   (0x92B830, 0), (0xB2FA40, 4), (0x403410, 2), (0x93D4B0, 1),
                                   (0x93C660, 1), (0x4032F0, 3)]:
                m.stub(address, count, count)
            m.stub(0xBD8030, 0, 4, result=template if found else 0)
            run(m, start, stop, m.obj)
            self.assertEqual(m.read(m.obj+member), emit)
            self.assertEqual(m.read(emit+0x128), m.obj)
            self.assertEqual([a[1:] for pc, _, a in m.log if pc == 0xBD8030], [[0xD0A448, folder, filename]])
            self.assertEqual([(dest, args[0]) for pc, dest, args in m.log if pc == 0x4032F0],
                             [(emit+0x14C, template+0xCC), (emit+0x188, template+0xE8)] if found else [])
            if not found:
                self.assertEqual([a for pc, _, a in m.log if pc == m.stop+0x10], [[0xEA9628, folder, filename]])

    def test_missing_sit_state(self):
        """缺主体和未声明 ACT 的两条原版路径，区分装入、坐起重置、下一轮更新及观察席等待。"""
        path = self.mobs[56452]
        action = strings(self.body(path), 'sit action')[0]
        act = relative(path, action)
        body = relative(act, strings(self.body(act), 'BASE ANI')[0])
        self.assertNotIn(body, self.pvf.by_path)
        self.assertNotIn('[sit motion]', self.body(path))
        # 以无坐起声明为对照，原来直接由 4 回 0 的路径仍然成立。
        m = SitMachine()
        m.write(m.down+0x168, 0x20)
        stand = m.update_state(0x4CCB7B, 11)
        self.assertEqual(stand, [5, 2, 0xF001, 7, 0, 0])
        for local in (11, 22):
            m = SitMachine()
            m.install(action, body)
            self.assertEqual(m.read(m.actor+0x1B9C), m.action)
            self.assertEqual(m.read(m.action+0x20), m.ani)
            self.assertTrue(m.read(m.ani+0x168) & 0x20)
            self.assertEqual(m.update_state(0x4CCB7B, 11), [])
            m.write(m.down+0x168, 0x20)
            self.assertEqual(m.update_state(0x4CCB7B, 22), [])
            sit = m.update_state(0x4CCB7B, 11)
            self.assertEqual(sit, [5, 2, 0xF001, 7, 1, 0])
            self.assertEqual(m.receive_state(sit, local), (1, m.ani))
            self.assertFalse(m.read(m.ani+0x168) & 0x20)
            self.assertEqual(m.update_state(0x4CC5A7, 11), [])
            m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
            run(m, 0x4A8B33, 0x4A8B71)
            self.assertEqual([a for pc, _, a in m.log if pc == 0xAE4FA0], [[0xFFFFFFFF]])
            self.assertTrue(m.read(m.ani+0x168) & 0x20)
            self.assertEqual(m.call(0x4BAB60, m.actor) & 255, 0)
            self.assertEqual(m.update_state(0x4CC5A7, 22), [])
            packet = m.update_state(0x4CC5A7, 11)
            self.assertEqual(packet, stand)
            self.assertEqual(m.receive_state(packet, local), (0, m.idle))
            self.assertEqual(m.call(0x4BAB60, m.actor) & 255, 1)
            self.assertEqual([a for pc, _, a in m.log if pc == 0x51CC50], [[0xF001, 7]]*2)

    def test_missing_ani(self):
        """用原创建器执行缺图分支。检查各个 PTL 的目录实参和失效坐姿 ACT 实际送给帧判断的帧号。"""
        for owner, name in self.declarations():
            if owner.endswith('.obj'):
                continue
            m = PassiveActionMachine()
            ani, folder, filename = (m.obj+k for k in (0x15000, 0x12000, 0x13000))
            missing_resource(m, ani)
            if owner.endswith('.ptl'):
                # 93C071 从原条目与 +14C 的长字符串取实参，不替换交给 ADE330 的目录和相对文件名。
                base = owner.rsplit('/', 1)[0]+'/'
                put(m, folder, base)
                put(m, filename, name)
                m.write(m.obj+0x150, folder)
                m.write(m.obj+0x164, len(base))
                m.write(m.slots+4, filename)
                m.write(m.slots+0x18, len(name))
                m.cpu.reg_write(UC_X86_REG_EDI, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESI, m.slots)
                m.cpu.reg_write(UC_X86_REG_EAX, ani)
                run(m, 0x93C071, 0x93C0A0)
                self.assertEqual([a[:2] for pc, _, a in m.log if pc == 0xB3EFF0], [[folder, filename]])
            else:
                put(m, filename, relative(owner, name))
                m.call(0xADE260, ani, filename, 1, 0)
                self.assertEqual([a[0] for pc, _, a in m.log if pc == 0xB3EEB0], [filename])
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), ani)
            self.assertEqual(m.read(ani+0x168) & 0x20, 0x20)
            self.assertEqual(m.read(ani+0xF8), 0xFFFFFFFF)
            if not owner.endswith('/sit.act'):
                continue
            self.assertIn('[SET ACTION] [ATTACK] [RANDOM SELECT] 8 7', self.body(owner))
            m.write(m.action+0x20, ani)
            m.write(m.action+0x78, -1)
            m.stub(0xAE4FA0, 1, 1)
            m.stub(0xAE3E70, 0)
            m.stub(0xAE3FC0, 0)
            run(m, 0xAE7840, 0xAE78F7, m.action)
            frames = [a[0] for pc, _, a in m.log if pc == 0xAE4FA0]
            self.assertEqual(frames, [0xFFFFFFFF])
            a, b = map(int, re.search(r'\[FRAME\] (\d+) (\d+)', self.body(owner)).groups())
            m.write(m.slots, a, b)
            m.write(m.custom+0x28, m.slots, m.slots+8)
            for frame, wanted in [(frames[0], 0), (0, 0), (1, 1), (2, 0)]:
                self.assertEqual(m.call(0xAFD3E0, m.action, frame, m.custom, 0) & 255, wanted)


if __name__ == '__main__':
    unittest.main()
