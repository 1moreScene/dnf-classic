"""召唤师资源来源、原指令中的门分层和双向运动。完全离线，不运行原客户端。"""
import bisect
import hashlib
import json
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from reference_ani import parse
from exe_disasm import load_pe
from audio_resources import resolve
from npk_img_probe import EXE_HASH, filename_key, read_index
from summoner_resources import ROOT, Archive, SUMMON, collect, dependencies, load_sources

OUTPUT = ROOT / 'dnf-client'
EVIDENCE = ROOT / 'docs/pvf-script/evidence/summoner-resources.json'


def original_door(pvf):
    """执行 6BD780 到 6BD924，保留选择分支和 43F720 的原始插值及整数转换。"""
    m = OriginalGameWindows()
    actor, table, slots = m.manager, m.manager + 0x1000, m.manager + 0x2000
    clips = [m.manager + 0x3000 + 0x1000 * i for i in range(5)]
    m.write(actor, table)
    m.write(table + 0xCC, m.stop + 0x100)
    m.write(actor + 0xD8, clips[0])
    m.write(actor + 0xF4, slots)
    m.write(slots, *clips)
    m.write(actor + 0x88C, 14, 100)
    ani = parse(pvf.read('monster/casillas/animation/appear/dodge.ani'))
    times = [0]
    for frame in ani['frames']:
        delay, = [row['value']['value'] for row in frame['parameters'] if row['code'] == 12]
        times.append(times[-1] + delay)
    # 记录原方法传给裁剪器、各时钟与公共前后景入口的参数，不在测试端创建图像。
    for address, stack in [(m.stop + 0x100, 0), (0xAD6F00, 4), (0x4D9A80, 0),
                           (0x549050, 0), (0xADABE0, 0), (0xAD9230, 16),
                           (0x4012D0, 0), (0x4A8550, 16)]:
        m.cpu.mem_write(address, struct.pack('<BH', 0xC2, stack))

    def call(cpu, address, size, user):
        """仅替换方向、经过时间、帧起点查询和图形输出；记录双方移动层实际提交顺序。"""
        esp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop + 0x100:
            cpu.reg_write(UC_X86_REG_EAX, right)
        elif address == 0xAD6F00:
            cpu.reg_write(UC_X86_REG_EAX, times[m.read(esp + 4)])
        elif address == 0x4D9A80:
            cpu.reg_write(UC_X86_REG_EAX, elapsed)
        elif address in (0x549050, 0xAD9230, 0x4A8550):
            args = struct.unpack('<4i', cpu.mem_read(esp + 4, 16))
            if address == 0x549050:
                trace.append(['clip', *args])
            elif address == 0x4A8550:
                trace.append(['base', *args])
            else:
                trace.append([clips.index(cpu.reg_read(UC_X86_REG_ECX)), *args[1:]])
        elif address == 0x4012D0:
            trace.append(['end'])

    m.cpu.hook_add(UC_HOOK_CODE, call)
    cases = []
    for right in (0, 1):
        x = 320
        for effect, front, elapsed, delivered, finished in (
                (0, 1, times[12], 0, 0), (6, 0, times[12], 0, 0),
                (6, 1, times[12] - 1, 0, 0), (6, 1, times[12], 0, 0),
                (6, 1, (times[12] + times[14]) // 2, 0, 0),
                (6, 1, times[14] - 1, 0, 0), (6, 1, times[14], 0, 0),
                (6, 1, times[14], 1, 0), (6, 1, times[15], 1, 1)):
            trace = []
            frame = bisect.bisect_right(times, elapsed) - 1
            m.write(clips[0] + 0xF8, frame)
            m.write(clips[2] + 0x168, finished << 5)
            m.write(actor + 0x87C, effect)
            m.write(actor + 0x89D, delivered)
            m.call(0x6BD780, actor, front, x, 340, 1 - right)
            cases.append(dict(right=right, effect=effect, front=front, elapsed=elapsed, frame=frame,
                              delivered=delivered, finished=finished, trace=trace))
    return dict(times=times, cases=cases)


def original_events():
    """执行 6BE180 的出场事件及重复帧，主体交付位预置，拦截图形、声音和震屏消费者。"""
    m = OriginalGameWindows()
    actor, table, clip, particle, room = [m.manager + i * 0x1000 for i in range(5)]
    m.write(actor, table)
    m.write(actor + 0xD4, room, clip)
    m.write(actor + 0x87C, 6)
    m.write(actor + 0x89C, 1)
    m.write(actor + 0x8A0, particle)
    m.write(particle, table)
    m.write(room + 0x114, room)
    for slot, value in [(0x98, 310), (0x9C, 340), (0xA0, 9), (0x198, 1)]:
        stub = m.stop + 0x1000 + slot * 4
        m.write(table + slot, stub)
        m.cpu.mem_write(stub, struct.pack('<BIB', 0xB8, value, 0xC3))
    outputs = {}
    for address, label, n, pop in [(0x4AAE90, None, 0, 0), (0x520160, None, 5, 20),
                                   (0x28, 'position', 3, 12), (0x5C, None, 1, 4),
                                   (0x118, 'play', 4, 16), (0x11C, 'stop', 1, 4),
                                   (0x600F60, 'flash', 14, 0), (0x548E20, 'shake', 2, 8)]:
        if address < 0x1000:
            m.write(table + address, m.stop + 0x2000 + address * 4)
            address = m.stop + 0x2000 + address * 4
        m.cpu.mem_write(address, struct.pack('<BH', 0xC2, pop))
        if label:
            outputs[address] = label, n

    def call(cpu, address, size, user):
        """采集原调用栈，播放指令的标签读取原始 UTF-16 零结尾字串。"""
        if address not in outputs:
            return
        label, n = outputs[address]
        args = list(struct.unpack(f'<{n}i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, n * 4)))
        if label == 'play':
            args[0] = bytes(cpu.mem_read(args[0], 128)).decode('utf-16le', 'replace').split('\0')[0]
        elif label == 'flash':
            assert args.pop(0) == actor
        trace.append([frame, label, *args])

    m.cpu.hook_add(UC_HOOK_CODE, call)
    trace = []
    for frame in [0, 0, 7, 8, 8, 14, 15, 15]:
        m.write(clip + 0xF8, frame)
        m.call(0x6BE180, actor)
    return trace


def original_marks():
    """执行 5013A0…50146A 的脚标选择，拦截图集取帧、队伍与可见性虚调用。"""
    m = OriginalGameWindows()
    actor, player, table = m.manager, m.manager + 0x4000, m.manager + 0x6000
    m.write(0x10DC134, player)
    m.write(actor, table)
    m.write(player, table)
    m.write(table + 0x55C, m.stop + 0x100)
    m.write(table + 0x1D0, m.stop + 0x200)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('8b4104c3'))
    m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('8b4108c3'))
    m.cpu.mem_write(0xBA9E40, b'\xc3')
    m.cpu.mem_write(0xBA9EB0, b'\xc3')
    m.cpu.mem_write(0xBAC6E0, bytes.fromhex('8b442404c20400'))
    m.cpu.mem_write(0x54A6C0, b'\xc3')
    m.write(player + 8, 4)

    def draw(cpu, address, size, user):
        """54A6C0 第三个参数取自 BAC6E0，此处用返回帧号代表原图指针。"""
        trace.append(list(struct.unpack('<3i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 12))))

    m.cpu.hook_add(UC_HOOK_CODE, draw, begin=0x54A6C0, end=0x54A6C0)
    rows = []
    for front, args, visible, team, own in [(0, 1, 1, 4, 1), (0, 1, 1, 4, 0), (0, 1, 1, 7, 0),
                                             (1, 1, 1, 4, 1), (0, 0, 1, 4, 1), (0, 1, 0, 7, 0)]:
        m.write(actor + 4, visible, team)
        m.write(actor + 0x292C, actor if args else 0)
        m.write(actor + 0x4C8, player if own else 0)
        m.write(m.stack, m.stop, front, 320, 340, 0)
        m.cpu.reg_write(UC_X86_REG_ECX, actor)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        trace = []
        m.cpu.emu_start(0x5013A0, 0x50146A, count=150)
        rows.append(dict(front=front, arguments=args, visible=visible, team=team, own=own, trace=trace))
    return rows


def original_aura():
    """从 4C9740 进入真实附加状态列表及 DDDB6C 虚表，记录前后景和结束位对提交的影响。"""
    m = OriginalGameWindows()
    owner = m.manager
    manager, slots, node, module, clip = [owner + i * 0x1000 for i in range(4, 9)]
    m.write(owner + 0x1B90, manager)
    m.write(manager + 4, slots, slots + 4)
    m.write(slots, node)
    m.write(node, 0xDDDB6C)
    assert m.read(0xDDDB6C + 0x18) == 0x5D8D10 and m.read(0xDDDB6C + 0x68) == 0x4712B0
    m.write(node + 0x78, module)
    m.write(node + 0x8C, clip)
    m.cpu.mem_write(0x441A70, bytes.fromhex('31c0c20400'))
    m.cpu.mem_write(0x4A5C80, bytes.fromhex('c21000'))
    m.cpu.mem_write(0xADABE0, bytes.fromhex('c3'))
    m.cpu.mem_write(0xAD9230, bytes.fromhex('c21000'))

    def observe(cpu, address, size, user):
        """只截取时钟和图形设备的调用，验证接收对象始终是强化状态自带的动画。"""
        if address in (0xADABE0, 0xAD9230):
            assert cpu.reg_read(UC_X86_REG_ECX) == clip
            if address == 0xADABE0:
                trace.append(['advance'])
            else:
                args = struct.unpack('<3i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 8, 12))
                trace.append(['draw', *args])

    m.cpu.hook_add(UC_HOOK_CODE, observe)
    rows = []
    for mirror in (0, 1):
        for active, front, finished in [(0, 1, 0), (1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 0, 1)]:
            m.write(node + 0x50, active)
            m.write(clip + 0x168, finished << 5)
            trace = []
            m.call(0x4C9740, owner, front, 320, 340, mirror)
            rows.append(dict(active=active, mirror=mirror, front=front, finished=finished, trace=trace))
    return rows


def evidence(pvf):
    """将原程序和 PVF 身份、隐式路径及控制分支与增量清单分开留档。"""
    report = collect(pvf)
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    # 仅报告 E8 直接调用。虚表、跨函数间接引用及其他职业共享对象另按各消费者的证据处理。
    direct = {}
    for lo, hi in ((0x6BD638, 0x6BE4EA), (0x738170, 0x738928), (0x7510E4, 0x751BA0),
                   (0x7D2100, 0x7D3050), (0x6D0E00, 0x6D1160)):
        code = raw[offset(lo):offset(hi)]
        direct[f'{lo:X}..{hi:X}'] = [f'{lo+i:X}' for i in range(len(code)-4)
                                      if code[i] == 0xE8 and
                                      lo+i+5+struct.unpack_from('<i', code, i+1)[0] == 0x4BA080]
    flips = []
    for path in report['scripts']:
        if path.endswith('.ani'):
            ani = parse(pvf.read(path))
            if any(p['code'] == 24 for frame in ani['frames'] for p in frame['parameters']):
                flips.append(path)
    return dict(exe=EXE_HASH, pvf=report['pvf_sha256'], door=original_door(pvf), events=original_events(),
                marks=original_marks(), aura=original_aura(), direct_4BA080=direct, ani_flip_type=flips,
                native_resources=report['native_resources'], native_sounds=report['native_sounds'],
                scripts=len(report['scripts']), images=len(set(report['images']) | set(report['preload'])),
                tags=len(report['sound_tags']))


def norm(path):
    """按资源索引的大小写和分隔符规则统一路径。"""
    return path.lower().replace('\\', '/')


def index(path, key):
    """经已验证的 NPK 目录读取所有条目，拒绝同名覆盖。"""
    with path.open('rb') as stream:
        entries = read_index(stream, path.stat().st_size, key)
    result = {norm(e['path']): e for e in entries}
    if len(result) != len(entries):
        raise ValueError(f'duplicate entry in {path}')
    return result


def payload(path, row):
    """只读指定原始条目正文。"""
    with path.open('rb') as stream:
        stream.seek(row['offset'])
        return stream.read(row['bytes'])


class TestSummonerResources(unittest.TestCase):
    """只依赖已安装增量清单和本地原版数据。"""

    @classmethod
    def setUpClass(cls):
        """预读归档、来源与清单。"""
        cls.pvf = Archive.open(OUTPUT / 'Script.pvf')
        cls.key = filename_key(ROOT / 'raw-exe/DNF.exe')
        cls.client = load_sources()['client']
        cls.report = collect(cls.pvf)
        cls.images = json.loads((OUTPUT / 'summoner-resources.json').read_bytes())
        cls.audio = json.loads((OUTPUT / 'summoner-audio.json').read_bytes())

    def test_original_door(self):
        """原指令只能在效果六、前景、未交付且帧号足够时绘制两层移动。"""
        data = evidence(self.pvf)
        self.assertEqual(json.loads(EVIDENCE.read_bytes()), data)
        self.assertEqual([v[1] for v in data['events']],
                         ['play', 'position', 'flash', 'shake', 'play', 'play', 'stop', 'play'])
        for case in data['door']['cases']:
            trace = case['trace']
            self.assertEqual(trace[-1][0], 'base')
            move = case['front'] and case['effect'] == 6 and not case['delivered'] and case['frame'] >= 12
            if move:
                self.assertEqual([v[0] for v in trace], ['clip', 3, 4, 'end', 2, 'base'])
                self.assertEqual(trace[1][1:], trace[2][1:])
            else:
                self.assertNotIn(3, [v[0] for v in trace])

    def test_original_aura(self):
        """强化状态只在启用且进入前景时绘制，角色朝向和动画完成位不改变提交。"""
        for row in original_aura():
            expected = [['advance'], ['draw', 320, 340, 0]] if row['active'] and row['front'] else []
            self.assertEqual(row['trace'], expected, row)
        ani = parse(self.pvf.read('character/mage/effect/animation/summonmonsterauraarea.ani'))
        self.assertEqual(len(ani['frames']), 1)
        self.assertEqual([p['value']['value'] for p in ani['frames'][0]['parameters'] if p['code'] == 12], [70])

    def test_script_chain(self):
        """所有技能、怪物和对象根均可解析；共享清单已提供的资源不要求重复打入。"""
        self.assertFalse(self.report['missing'])
        self.assertFalse(self.report['rejected_animations'])
        self.assertEqual(self.images['exe_sha256'], EXE_HASH)
        self.assertEqual(self.images['scripts'], self.report['scripts'])
        self.assertEqual([r['skill'] for r in self.report['native_resources'] if r['file'].endswith('.mob')], list(SUMMON))
        images, sounds = dependencies(OUTPUT, self.report)
        self.assertLessEqual(images, set(self.images['image_candidates']))
        self.assertLessEqual(sounds, set(self.audio['roots']) | set(self.audio['missing_roots']))
        self.assertEqual(self.audio['missing_roots'], ['SOR_APPEAR'])
        xml = (self.client / 'audio.xml').read_bytes()
        self.assertEqual(xml, (OUTPUT / 'audio.xml').read_bytes())
        self.assertEqual(set(resolve(xml, self.audio['roots'])), set(self.audio['tags']))
        path = norm(resolve(xml, ['SOR_APPEAR'])['SOR_APPEAR'].attrib['FILE'])
        for archive in (self.client / 'SoundPacks').glob('*.npk'):
            self.assertNotIn(path, index(archive, self.key), archive)

    def test_original_payloads(self):
        """逐包比对摘要、条目边界与来自原包的逐字节正文，不能带入清单外的文件。"""
        sources = {}
        for pack in self.images['packages'] + self.audio['packages']:
            dest = OUTPUT / (pack['output'] if 'output' in pack else pack['path'])
            self.assertEqual(hashlib.sha256(dest.read_bytes()).hexdigest(), pack['sha256'])
            entries = index(dest, self.key)
            self.assertEqual(len(entries), len(pack['entries']))
            for item in pack['entries']:
                if isinstance(item, str):
                    name = item
                    source = self.client / pack['source']
                else:
                    name = item['path']
                    source = self.client / 'ImagePacks2' / item['source']
                    self.assertEqual(item['sha256'], hashlib.sha256(payload(dest, entries[name])).hexdigest())
                if source not in sources:
                    sources[source] = index(source, self.key)
                self.assertEqual(payload(dest, entries[name]), payload(source, sources[source][name]), name)


if __name__ == '__main__':
    if '--write-evidence' in sys.argv:
        sys.argv.remove('--write-evidence')
        data = evidence(Archive.open(OUTPUT / 'Script.pvf'))
        EVIDENCE.write_text(json.dumps(data, indent=2, ensure_ascii=False) + '\n', encoding='utf8')
    unittest.main()
