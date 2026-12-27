"""雪山雀瑟 AIC 的成功事件、缺失 PTL 的 KEY 分支及 48053。"""
from pathlib import Path
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
DIR = 'aicharacter/priest/snowstorm2/'


def enter(m, at, stop):
    """准备调用者栈帧，保留实际对象、数据表、条件和调用参数。"""
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
    m.run(at, stop)


class Snowstorm(unittest.TestCase):
    """执行 Citris-60 原程序片段并从原归档复核资源。"""

    def test_archive(self):
        """查明 2.key 的两个别名以及全体 KEY 中不在本目录的 PTL。"""
        import re
        from reference_pvf import Archive
        from version_manifest import load_sources
        from audit_death_actions import registry, relative
        pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')

        def doc(path):
            """按原件逐字节核对脚本，保留文本的空名和大小写。"""
            body = pvf.read(path)
            self.assertEqual(body, local.read(path))
            return ' '.join(body.decode('cp949', 'replace').split())

        owner = registry(pvf, 'aicharacter')[20607]
        self.assertEqual(owner, DIR + 'snowstorm2.aic')
        aic = doc(owner)
        action = doc(DIR + 'ai/Action.ai')
        event = doc(DIR + 'ai/Event.ai')
        self.assertIn('[attack damage rate] 0.1', aic)
        keys = aic.split('[key stream]')[1].split('[/key stream]')[0]
        stream = re.findall(r'`([^`]*)` `([^`]+)`', keys)
        self.assertEqual([(i, name) for i, (name, path) in enumerate(stream) if path == '2.key'],
                         [(8, 'snowstorm'), (20, 'attacksnowstorm')])
        self.assertIn('[key cooltime] `snowstorm` 5000 `attacksnowstorm` 600', aic)
        self.assertEqual(set(re.findall(r'\[return\] (\d+)', action)), {'1', '3', '18'})
        self.assertEqual(re.findall(r'\[return str\] `([^`]+)`', action), ['x'])
        self.assertIn('[attack success] 1 [true] [think] [check key cooltime] `attacksnowstorm` '
                      '[false] [return str] `attacksnowstorm`', event)
        self.assertIn('[INDEX] 48053 [PARTICLE FILENAME] `key/Dummy.ptl` [LEVEL] 0 '
                      '[POS] 0 0 100 [USE MY BASEPOS] [USE MY DIRECTION]', doc(DIR + 'key/2.key'))
        files = {e['path'].replace('\\', '/').lower() for e in pvf.entries}
        missing = set()
        for f in files:
            if f.endswith('.key') and '/key/' in f:
                for name in re.findall(r'\[PARTICLE FILENAME\] `([^`]+)`', doc(f)):
                    path = relative(f, '../' + name)
                    if path not in files:
                        missing.add((f, path))
        self.assertEqual(missing, {(DIR + 'key/2.key', DIR + 'key/dummy.ptl')})
        for key, index in [('s', 8368), ('d', 8369)]:
            flame = doc(f'aicharacter/gunner/flameman/key/{key}.key')
            self.assertIn(f'[INDEX] {index} [PARTICLE FILENAME] `` [LEVEL] 0 '
                          '[POS] 50 0 0 [USE MY BASEPOS] [/CREATE PASSIVEOBJECT]', flame)
        obj = doc('passiveobject/common/coldboysnowfall.obj')
        self.assertNotIn('[hp max]', obj.lower())
        self.assertNotIn('[hp destroy]', obj.lower())
        self.assertIn('[int data] 1000 [/int data]', obj)
        self.assertIn('[active status] `[freeze]` 40 45 3000',
                      doc('passiveobject/common/AttackInfo/ColdBoySnowFall.atk'))
        doc('character/swordman/swordman.chr')
        doc('etc/activestatustable_ex.etc')

    def test_success(self):
        """54631D 对 STUCK 只写 22、24，普通命中另写变量 16。"""
        for stuck in (0, 1):
            m = PassiveActionMachine()
            m.write(m.stack + 0x14, stuck)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.stub(0x5427F0, 3, 3)
            enter(m, 0x54631D, 0x546354)
            self.assertEqual([args for at, _, args in m.log if at == 0x5427F0],
                             [[n, 0x3f800000, 0] for n in ([22, 24] if stuck else [16, 22, 24])])

    def test_cooltime(self):
        """542D70 仅在未到期时阻止选招。计时来源由 BC3B90 的角色时钟提供。"""
        for now, cooling in ((799, 1), (800, 0), (801, 0)):
            m = PassiveActionMachine()
            m.write(m.obj + 0x40, m.action)
            m.write(m.obj + 0x54, 200, 600)
            m.stub(0xBC3B90, 0, result=now)
            self.assertEqual(m.call(0x542D70, m.obj) & 255, cooling)
            self.assertEqual(m.log[-1], (0xBC3B90, m.action + 0x50, []))

    def test_freeze_status(self):
        """原攻击槽到 0E。检查实际角色属性、万分位边界、时长、控制权和等级。"""
        import re
        import struct
        from reference_attribute_growth_exe import OriginalAttributeGrowth
        from reference_charnak_snowstorm import SnowfallStatus
        from reference_pvf import Archive
        from version_manifest import load_sources
        pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        raw = pvf.read('character/swordman/swordman.chr').decode('cp949', 'replace').lower()

        def fields(start, end):
            """只抽取该职业首段和未转职成长中的智力、冰冻抗性，交原成长入口合成。"""
            section = raw.split(start, 1)[1].split(end, 1)[0]
            return {k: float(v) for k, v in re.findall(
                r'(\[(?:magical attack|freeze resistance)\])\s*(-?[\d.]+)', section)}

        doc = dict(initial=dict(values=fields('[initial value]', '[growtype 1]')),
                   growtypes={'1': dict(attributes=dict(values=fields('[growtype 1]', '[growtype 2]')))})
        stats = OriginalAttributeGrowth()
        m = SnowfallStatus(pvf)
        self.assertEqual(m.slot, dict(status=1, probability=40., level=45, duration=3000, parameters=[]))
        for level, intelligence, limits, duration in [(45, 122, [4123, 2062], 2999),
                                                      (52, 141, [2391, 1196], 1945),
                                                      (60, 163, [414, 207], 742)]:
            actual = stats.growth(doc, level, 0)
            self.assertEqual(actual['[magical attack]'], intelligence)
            self.assertEqual(actual['[freeze resistance]'], 0)
            for resist, limit in zip((0, 50), limits):
                with self.subTest(level=level, resistance=resist):
                    self.assertEqual(m.hit(level, intelligence, resist, limit - 1),
                                     [0x111, 11, 1, 45, 0x111, 10000, 0xffff, 0xffff, duration, 0])
                    self.assertEqual(m.initial[:6], (1, struct.unpack('<I', struct.pack('<f', 40.))[0],
                                                     45, m.owner, 0, 3000))
                    self.assertEqual(m.applied[:5], (1, 45, m.owner, 0, duration))
                    self.assertEqual(m.header, (14, 1))
                    self.assertTrue(m.flushed)
                    self.assertEqual(m.hit(level, intelligence, resist, limit), [])
                    self.assertIsNone(m.applied)
                    self.assertFalse(m.flushed)
            self.assertEqual(m.hit(level, intelligence, 100, 0), [])
            self.assertEqual(m.chance, 0)
            self.assertEqual(m.hit(level, intelligence, 0, 0, control=False), [])
            self.assertIsNone(m.chance)

    def test_freeze_source(self):
        """+2B8 经 +198 取角色或怪物本体。装备修正属于施加者，不能把物件号当作角色号。"""
        from reference_charnak_snowstorm import SnowfallStatus
        from reference_pvf import Archive
        from version_manifest import load_sources
        m = SnowfallStatus(Archive.open(load_sources()['client'] / 'Script.pvf'))
        for table in (0xDF1044, 0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C, 0xDF48A4):
            self.assertEqual([m.read_i(table + off) for off in (0x2B8, 0x424, 0x428, 0x544, 0x5A0)],
                             [0x7A7E30, 0x4BA9B0, 0x4BF9E0, 0x4BD1F0, 0x4C0150])
        for table in (0xD9132C, 0xD4CB04):
            self.assertEqual([m.read_i(table + off) for off in (0x198, 0x1A8, 0x2B8)],
                             [0x43ED20, 0x43E3B0, 0x43EE30])
        # 两级被动物件沿用同一施加者，+430 和 +4C0 按原装备修正槽输入。
        parent = m.owner + 0x1800
        m.write_i(m.snow + 0x528, parent)
        m.write_i(parent, 0xD4CB04)
        m.write_i(parent + 0x528, m.owner)
        m.equipment(2, 25)
        self.assertEqual(m.hit(45, 122, 0, 0), [0x111, 11, 1, 47, 0x111, 10000, 0xffff, 0xffff, 4124, 0])
        self.assertEqual(m.hit(45, 122, 0, 4123), [])
        # 断开创建链时无活动来源，不借用角色。此时 4BA9B0 不调 523F20。
        m.write_i(parent + 0x528, 0)
        self.assertEqual(m.hit(45, 122, 0, 0), [0x111, 11, 1, 45, 0xffff, 0xffff, 0xffff, 0xffff, 3000, 0])
        self.assertEqual(m.chance, 40.)
        # 怪物的 +2B8 仍返回怪物，+2BC 的召唤者只用于其它分派。
        m.equipment(0, 0)
        m.write_i(parent + 0x528, m.owner)
        m.write_i(m.owner + 0xB4, 0x211)
        m.write_i(m.owner + 0xB8, 0x211)
        m.write_i(m.slot_table + 0x2B8, m.read_i(0xDF48A4 + 0x2B8))
        m.write_i(m.owner + 0x2924, m.actor)
        self.assertEqual(m.hit(45, 122, 0, 0)[4:8], [0x211, 10000, 0xffff, 0xffff])
        # 角色本体直接持有同一攻击资料时，+2B8 不再沿物件 +528 读取。
        m.write_i(m.slot_table + 0x1A8, m.read_i(0xDF1844 + 0x1A8))
        m.write_i(m.snow, m.slot_table)
        m.write_i(m.snow + 0xB4, 0x111)
        m.write_i(m.snow + 0xB8, 0x111)
        m.protect(m.snow + 0xBC, 22)
        self.assertEqual(m.hit(45, 122, 0, 0)[4:8], [0x111, 22, 0xffff, 0xffff])

    def test_snowfall_image(self):
        """只读原 NPK 里的 SnowFall.img，逐字节比对项目已挂载图集并解码七帧。"""
        import json
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        from reference_pvf import Archive
        from version_manifest import load_sources
        source = load_sources()['client']
        data = ROOT / 'dnf-client'
        name = 'sprite/map/stormpass/snowfall.img'
        document = json.loads((data / 'dungeon-monster-objects-resources.json').read_bytes())
        key = filename_key(ROOT / 'raw-exe/DNF.exe')

        def entry(path):
            """从原名对应的唯一目录行读取正文。"""
            with path.open('rb') as f:
                row, = (r for r in read_index(f, path.stat().st_size, key)
                        if r['path'].lower().replace(chr(92), '/') == name)
                f.seek(row['offset'])
                return f.read(row['bytes'])

        clip = 'passiveobject/common/animation/snowfall.ani'
        self.assertEqual(Archive.open(source / 'Script.pvf').read(clip),
                         Archive.open(data / 'Script.pvf').read(clip))
        raw = entry(source / document['image_candidates'][name][0]['source'])
        mounted, = (p['output'] for p in document['packages'] if any(
            row['path'] == name for row in p['entries']))
        self.assertEqual(raw, entry(data / mounted))
        image = parse_img(raw)
        self.assertEqual(len(image['frames']), 7)
        for i in range(7):
            self.assertTrue(decode_pixels(raw, image, i)[1])

    def test_missing(self):
        """在 899540 的打开失败边界执行原 PTL 分配、失败析构及返回空指针。"""
        m = PassiveActionMachine()
        m.stub(0x899540, 0, 2, result=0)
        m.stub(0xB41610, 0)
        m.stub(0xC5ABE3, 0, 1)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.write(m.stack + 8, m.custom)
        enter(m, 0xB40298, 0xB4066D)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), 0)
        self.assertEqual([t for t, _, _ in m.log[-3:]], [0x899540, 0xB41610, 0xC5ABE3])

    def test_key(self):
        """实际执行 543EB1 含目标和基点选择，分别提供资源未命中和非空指针作对照。"""
        for index, found in ((48053, False), (48053, True), (8368, False), (8369, False)):
            m = PassiveActionMachine()
            me, target, ai = m.obj + 0x10000, m.obj + 0x16000, m.obj + 0x20000
            for i, (actor, values) in enumerate(((me, [573, 580, 2, 1]), (target, [621, 570, 5, 0]))):
                table = m.slots + i * 0x400
                m.write(actor, table)
                for offset, value in zip((0x98, 0x9C, 0xA0, 0xCC), values):
                    addr = m.stop + 0x1000 + i * 0x400 + offset
                    m.write(table + offset, addr)
                    m.stub(addr, 0, result=value)
            m.write(m.slots + 0x2C8, m.stop + 0x2400)
            m.stub(m.stop + 0x2400, 14, 14)
            m.stub(0x4FA3A0, 0, 12)
            m.write(me + 0x3330, ai)
            m.write(ai + 0x14, m.custom)
            m.write(ai + 0x28, 0x20)
            m.write(m.obj + 0x40, me)
            m.write(m.obj + 0x14, m.action - 0x34)
            path = 'key/Dummy.ptl' if index == 48053 else ''
            params = ([0, index, 0, 0, 0, 0, 0, 0, 0, 100, 1, 3] if path
                      else [0, index, 0, 0, 0, 50, 0, 0, 0, 0, 1])
            m.write(m.action + 0x28, m.last, m.last + len(params) * 4)
            m.write(m.last, *params)
            m.write(m.action + 0x18, m.custom + 0x100, m.custom + 0x11c)
            m.write(m.custom + 0x104, m.custom + 0x200)
            m.write(m.custom + 0x114, len(path), 15)
            m.cpu.mem_write(m.custom, (DIR + '\0').encode('utf-16le'))
            m.cpu.mem_write(m.custom + 0x200, (path + '\0').encode('utf-16le'))
            m.stub(0x4A8E70, 0, result=1)
            m.stub(0x542E30, 0, result=1)
            m.stub(0x403780, 1, receiver=True)
            m.stub(0x9577F0, 0)
            m.stub(0xBD8030, 0, 4, result=m.last if found else 0)
            m.stub(0x4CD570, 0, result=target)
            m.cpu.reg_write(UC_X86_REG_EDI, m.obj)
            enter(m, 0x543EB1, 0x5440D2)
            self.assertEqual([args[1:] for at, _, args in m.log if at == 0xBD8030],
                             [[0xD0A448, m.custom, m.custom + 0x200]] if path else [])
            if not path:
                self.assertEqual((m.log[-1][0], m.log[-1][2]),
                                 (0x4FA3A0, [me, index, 0, 571, 570, 5, 0, 0, 0, 0, 0, 0]))
            elif found:
                self.assertEqual(m.log[-1][0], m.stop + 0x2400)
                self.assertEqual(m.log[-1][2][:9], [me, 48053, 0, 573, 580, 102, m.last, 0, 1])
            else:
                self.assertEqual((m.log[-1][0], m.log[-1][2]),
                                 (0x4FA3A0, [me, 48053, 0, 621, 570, 105, 1, 0, 0, 0, 0, 0]))

    def test_snowfall(self):
        """原工厂、6BCA70 的碰撞开关和 6BC930 落地、子对象、动画结束门限。"""
        self.assertEqual(PassiveActionMachine().factory(48053), 0x6191C1)
        for level, z in ((0, 100), (0, 0), (1, 394), (1, 395)):
            m = PassiveActionMachine()
            m.write(m.obj + 0x538, 1)
            m.stub(0xC5ABCD, 0, result=0)
            m.stub(0x403410, 2)
            m.call(0x6BCA70, m.obj, 48053, level)
            self.assertEqual(m.read(m.obj + 0x538) & 255, 0)
            self.assertEqual((m.read(m.obj + 0x87C), m.read(m.obj + 0x884)), (level, 48053))
            m.write(m.obj, m.slots)
            m.write(m.obj + 0xD8, m.custom)
            m.write(m.obj + 0xC8, m.last)
            m.write(m.custom + 0x168, 0)
            m.stub(0x4AAE90, 0)
            m.stub(0x4A8E70, 0, result=1)
            m.stub(0x522C00, 2, 2)
            m.stub(0x522130, 2, 2)
            m.stub(0xAD6F00, 1, 1, result=10000)
            m.stub(0xADB2A0, 1, 1)
            for offset, n, value in ((0xA0, 0, z), (0x1D8, 1, 1000), (0x98, 0, 621), (0x9C, 0, 570),
                                   (0x84, 3, 0), (0x2CC, 13, 0), (0x170, 1, 0)):
                address = m.stop + 0x1000 + offset
                m.write(m.slots + offset, address)
                m.stub(address, n, n, result=value)
            m.call(0x6BC930, m.obj)
            m.write(m.custom + 0x168, 0x20)
            m.call(0x6BC930, m.obj)

            def calls(address):
                """同一对象第二次更新不可重复定位动画或派生子对象。"""
                return [a for at, _, a in m.log if at == address]

            self.assertEqual(calls(0x522C00), [[2, 0xfffffc18 if z > 0 else 0]]*2)
            self.assertEqual(calls(0xAD6F00), [[1]] if not z else [])
            self.assertEqual(calls(0xADB2A0), [[10000]] if not z else [])
            self.assertEqual(calls(m.stop + 0x12CC), [[48053, 0, 0, 0, 0, 0, 5, 4, 0, 0, 0, 0, 0]]
                             if level and z < 395 else [])
            self.assertEqual(calls(m.stop + 0x1170), [[0]])

    def test_first_sound_and_landing_frame(self):
        """6BCA70 设置固定声音，4AAE9F 播一次。判交和绘制都会采样重新定位的动画。"""
        m = PassiveActionMachine()
        self.assertEqual([m.read(0xD9132C + off) for off in (0x18, 0x194, 0x258, 0x2CC)],
                         [0x4A6E70, 0x6BC930, 0x4F8790, 0x4FA8F0])
        sound = 'R_SNOW_SLIDE\0'.encode('utf-16le')
        self.assertEqual(bytes(m.cpu.mem_read(0xDCAC54, len(sound))), sound)
        m.stub(0xC5ABCD, 0, 1, result=12)
        m.stub(0x403410, 2, 2)
        m.call(0x6BCA70, m.obj, 48053, 0)
        self.assertEqual(m.log[-1], (0x403410, m.obj + 0x7C8, [0xDCAC54, 12]))
        m.write(m.obj, m.slots)
        m.write(m.obj + 0x7CC, 0xDCAC54)
        m.write(m.obj + 0x7E0, 15, 0)
        m.write(m.slots + 0x118, m.stop + 0x3400)
        m.stub(m.stop + 0x3400, 4, 4)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        for _ in range(2):
            enter(m, 0x4AAE9F, 0x4AAED8)
        self.assertEqual([a for at, _, a in m.log if at == m.stop + 0x3400], [[0xDCAC54, 0xffffffff, 0, 0]])
        m.stub(0xADABE0, 0)
        m.cpu.reg_write(UC_X86_REG_EBX, m.action)
        for frame in (-1, 1):
            m.write(m.action + 0xF8, frame)
            enter(m, 0x4F87CC, 0x4F87DC)
        m.write(m.obj + 0xD8, m.action)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        enter(m, 0x4A6E87, 0x4A6EB6)
        self.assertEqual([obj for at, obj, _ in m.log if at == 0xADABE0], [m.action, m.action])

    def test_client(self):
        """两种原图行从普通攻击实际接触进事件，核对创建、接收和落地后的帧。"""
        subprocess.run(['cargo', 'test', '-p', 'dnf-client', '--offline', '--locked', '--lib',
                        '--', 'charnak_snowstorm_', '--test-threads=1', '--nocapture'],
                       cwd=ROOT, check=True)

    def test_game(self):
        """真实 APC 的 13h 成功事件按冷却表去重，同类落雪和有运动文件的 KEY 同时回归。"""
        subprocess.run(['cargo', 'test', '-p', 'dnf-game', '--offline', '--locked', '--lib',
                        '--', 'charnak_snowstorm_', 'pvp_field::snow', 'fortress_apc_creations',
                        '--test-threads=1', '--nocapture'], cwd=ROOT, check=True)
