"""对照两份 Citris-60 映像。从三处原生入口运行到过渡物件、常驻队列和最终查帧参数。"""
import hashlib
import re
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import filename_key, parse_img, read_index, decode_pixels
from reference_pvf import Archive, CITRIS_SHA256
from test_status_icons import CALLS, TABLE
from version_manifest import load_sources
from exe_disasm import load_pe

EVIDENCE = ROOT / 'docs/resources/status-icon-unused.tsv'
INSTALL_HASH = 'f76879c6bee75b29ca74807cb51e911b28abca5326a4d9c4f303801b7e532350'
IMG_HASH = '86db24adaf22a02066060d15372005b3cd81a4423dc0b2a8c4397d66ef71981a'
DIRECT = [(0x47E3BF, 0x5d), (0x47E530, 0x5d), (0x480005, 0x5d), (0x5AAC7F, 0x60), (0x5AB563, 0x5f)]
QUEUE = {
    0x52B2D0: [0x52ADC0, 0x5B6261, 0xA56578],
    0xA44660: [0x52BBD9],
    0xA448C0: [0x47E523],
    0xA4D6A0: [0x52BE16],
    0xA56D80: [0xA4D6E4, 0xA569DB],
    0xA56740: [0x437F8F, 0x47E42D, 0x47FE66, 0x4BE2CE],
    0xA449F0: [0x5296E5, 0x5296F3, 0x52ADF5, 0x52AEC1, 0x52BD37, 0x52BE00,
               0x5B5F0C, 0x5B5F1A, 0x5B6292, 0x5B6349, 0xA565B9, 0xA56675, 0xA56764, 0xA56772],
    0xA56830: [0x5B642C],
}


def references(raw, value):
    """逐字节找地址，包含数据节的虚表或回调指针。两份映像的代码节均从 RVA 1000h 开始。"""
    pattern = re.escape(struct.pack('<I', value))
    return [0x400000 + m.start() for m in re.finditer(pattern, raw)]


def frames_from_stock():
    """扫描所有 NPK 目录，同长度正文再按哈希查别名。"""
    client = load_sources()['client']
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    bundles = sorted(p for p in (client / 'ImagePacks2').iterdir() if p.suffix.lower() == '.npk')
    assert len(bundles) == 703
    hits = []
    for pack in bundles:
        with pack.open('rb') as stream:
            for row in read_index(stream, pack.stat().st_size, key):
                if row['bytes'] != 72602 and 'status_icon' not in row['path'].lower():
                    continue
                stream.seek(row['offset'])
                data = stream.read(row['bytes'])
                if hashlib.sha256(data).hexdigest() == IMG_HASH:
                    hits.append((pack.name, row['path'], data))
                else:
                    assert 'status_icon' not in row['path'].lower(), row
    (package, name, data), = hits
    assert (package, name) == ('sprite_interface.NPK', 'sprite/interface/status_icon.img')
    return data


class IconQueue:
    """在内存中给三条路径提供同一空场景和一格可用容量。"""

    def __init__(self):
        """替换场景分配、外部时间和对象基类，保留判重、哨兵、入队、拷贝和索引读取。"""
        m = self.m = OriginalGameWindows()
        self.vec = m.manager + 0x1264
        self.data, self.actor = m.manager + 0x4000, m.manager + 0x5000
        table, stub = m.manager + 0x7000, m.stop + 0x100
        m.write(self.actor, table)
        m.write(table + 0x60, stub)
        m.write(0x10DC134, self.actor)
        m.cpu.mem_write(stub, b'\xb8\x01\x00\x00\x00\xc3')
        for addr, data in (
            (0x401E80, b'\xb8' + struct.pack('<I', self.actor + 0x400) + b'\xc3'),
            (0xA4BD00, b'\x31\xc0\xc2\x04\x00'),
            (0x52BB20, b'\x89\xc8\xc2\x08\x00'),
            (0x51F090, b'\xc2\x1c\x00'), (0x405070, b'\xc3'),
            (0xBC3BF0, b'\xc2\x08\x00'), (0x5154F0, b'\xc2\x04\x00'),
        ):
            m.cpu.mem_write(addr, data)
        m.cpu.hook_add(UC_HOOK_CODE, self.transition, begin=0x52BB20, end=0x52BB20)
        for stop in (0x52AF73, 0x5B640F, 0xA56729):
            m.cpu.hook_add(UC_HOOK_CODE, self.skip, begin=stop, end=stop)

    def transition(self, cpu, addr, size, data):
        """截取实际提交给 CNChangeStatusIconUIEffect 的帧号和移入标志。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.motion.append((self.m.read(sp+4), self.m.read(sp+8)))

    def skip(self, cpu, addr, size, data):
        """在原分支已决定不创建图标时停止，避免执行与本轮无关的后续游戏逻辑。"""
        cpu.emu_stop()

    def project(self, source, kind, amount=0):
        """执行原选帧和常驻记录安装，再把首格交给 A4FD7B，停在 BAC6E0 调用前。"""
        m, cpu = self.m, self.m.cpu
        self.motion = []
        m.write(self.vec+4, self.data, self.data, self.data+0x38)
        m.write(self.data, 0xff)
        m.write(m.stack+0x1c, m.manager)
        m.write(m.stack+8, kind)
        m.write(m.stack-0x20, m.manager)
        m.write(m.stack-0x14, self.vec)
        sp = m.stack - 0x200
        cpu.reg_write(UC_X86_REG_EBP, m.stack)
        cpu.reg_write(UC_X86_REG_ESP, sp)
        cpu.reg_write(UC_X86_REG_EBX, m.manager)
        cpu.reg_write(UC_X86_REG_ECX, m.manager)
        cpu.reg_write(UC_X86_REG_ESI, self.actor)
        if source == '能力':
            start, stop = 0x5B60C5, 0x5B6266
            m.write(sp, kind, amount)
        elif source == '异常':
            start, stop = 0x52AC25, 0x52ADC5
            m.write(self.actor+4, kind)
        else:
            start, stop = 0xA564A9, 0xA5657D
            cpu.reg_write(UC_X86_REG_ESI, 0)
        cpu.emu_start(start, stop, count=800)
        ip = cpu.reg_read(UC_X86_REG_EIP)
        if ip in (0x52AF73, 0x5B640F, 0xA56729):
            assert not self.motion and m.read(self.vec+8) == self.data
            return 0x74
        assert ip == stop and m.read(self.vec+8) == self.data+0x38, (hex(ip), source, kind)
        cpu.reg_write(UC_X86_REG_ESI, self.vec)
        cpu.reg_write(UC_X86_REG_EBX, 0)
        cpu.emu_start(0xA4FD7B, 0xA4FD88, count=8)
        frame = m.read(cpu.reg_read(UC_X86_REG_ESP))
        assert self.motion == [(frame, 1)] and frame == m.read(self.data)
        return frame


def reachable():
    """两个跳转表分别按无符号编号限界。数值比较包含 i32 两端及正、负、零。"""
    q, ref = IconQueue(), OriginalGameWindows()
    reached = set()
    for kind in [*range(-1, 51), -2**31, 2**31-1]:
        for value in (-2**31, -1, 0, 1, 2**31-1):
            actual = q.project('能力', kind, value)
            assert actual == ref.call(0xA42BD0, ref.manager, kind, value)
            reached.add(actual)
    for kind in [*range(-1, 19), -2**31, 2**31-1]:
        actual = q.project('异常', kind)
        assert actual == ref.call(0xA42AF0, ref.manager, kind)
        reached.add(actual)
    for address, frame in DIRECT:
        arg = 0x47E52C if address == 0x47E530 else address - 2
        assert ref.read(arg) & 0xffff == frame << 8 | 0x6a
        assert q.project('独立', frame) == frame
        reached.add(frame)
    reached.remove(0x74)
    assert len(reached) == 72
    return reached


def inventory():
    """把三个登记入口均未送到绘制器的帧逐项列出，区分说明函数和清理比较。"""
    data, seen = frames_from_stock(), reachable()
    image = parse_img(data)
    # 包括裁切与锚点。图案相同不代表两个编号都能从原队列读出。
    keys = ('color', 'width', 'height', 'trim_x', 'trim_y', 'canvas_width', 'canvas_height')
    pixels = [decode_pixels(data, image, n)[1] for n in range(116)]
    sprites = [(tuple(frame[k] for k in keys), pixels[n]) for n, frame in enumerate(image['frames'])]
    assert len(set(sprites)) == 100
    twins = {n: other for n in range(1, 116) if n not in seen
             for other in seen if sprites[n] == sprites[other]}
    assert twins == {0x09: 0x64, 0x0a: 0x65, 0x0b: 0x66, 0x0c: 0x67}
    rows = ['帧（十六进制）\t能力/异常/直接登记\t说明分支\t其他原版引用\t同图案的已登记帧\t原始像素 SHA-256']
    for n, line in enumerate(TABLE.read_text().splitlines()[1:]):
        number, target, desc = line.split('\t')
        assert n == int(number, 16)
        if n == 0 or n in seen:
            continue
        assert '未找到登记入口' in desc
        note = {0x51: '破甲说明存在，异常 17 返回 74h', 0x5a: 'A569B3 生命通知清理时跳过'}.get(n, '未见其他单帧入口')
        twin = f'{twins[n]:02X}' if n in twins else '—'
        digest = hashlib.sha256(pixels[n]).hexdigest()
        rows.append(f'{number}\t0/0/0\t{target}\t{note}\t{twin}\t{digest}')
    assert len(rows) == 44
    return '\n'.join(rows)+'\n'


class StatusIconRoutes(unittest.TestCase):
    """直接扫描安装包和原始映像，独立验证传参、来源及额外消费者。"""

    def test_storage(self):
        """检索全量脚本与客户端可装载的同目录模块，防止忽略脚本加载或其他图集持有者。"""
        client = load_sources()['client']
        archive = Archive.open(client / 'Script.pvf')
        self.assertEqual(hashlib.sha256(archive.data).hexdigest(), CITRIS_SHA256)
        self.assertEqual(len(archive.by_path), 140175)
        def matches(body):
            """支持单字节及宽字符路径。"""
            body = body.lower()
            return any(s in body for s in (b'status_icon', 'status_icon'.encode('utf-16le')))
        self.assertFalse([k for k in archive.by_path if matches(archive.read(k))])
        self.assertFalse([f.name for f in client.glob('*.dll') if matches(f.read_bytes())])
        self.assertFalse([f.name for f in (client/'Strings').glob('*.txt') if matches(f.read_bytes())])

    def test_calls(self):
        """记录首地址与函数指针，分别检查代码节、常量池、虚表和入队函数的直接入口。"""
        stock = load_sources()['client'] / 'DNF.exe'
        raw, base, sections, _ = load_pe(ROOT/'raw-exe/DNF.exe')
        installed = stock.read_bytes()
        self.assertEqual(hashlib.sha256(installed).hexdigest(), INSTALL_HASH)
        _, _, rva, size, start = sections[0]
        self.assertEqual((base, rva, start, size), (0x400000, 0x1000, 0x1000, 0x900000))
        self.assertTrue(raw[start:start+size] == installed[start:start+size])
        for data in (raw, installed):
            self.assertEqual(data.lower().count('status_icon'.encode('utf-16le')), 1)
            self.assertNotIn(b'status_icon', data.lower())
            self.assertEqual(references(data, 0xEBB120), [0xA4BE91])
            self.assertEqual(references(data, 0x11629B0), [0x52BCE7, 0x52BDBB, 0x9BAC0C, 0xA4BE9B, 0xA4FD16, 0xA4FD84])
            for dest in (*QUEUE, *CALLS):
                self.assertFalse(references(data, dest), hex(dest))
        found = {key: [] for key in QUEUE}
        for match in re.finditer(b'[\xe8\xe9]', raw[start:start+size]):
            pos = start+match.start()
            address = base+pos+5+struct.unpack_from('<i', raw, pos+1)[0]
            if address in found:
                found[address].append(base+pos)
        self.assertEqual(found, QUEUE)
        # 非 HUD 窗口的六个槽和 HUD 的常驻背景都明确传零。
        self.assertEqual(raw[0x5bac10:0x5bac12], b'\x6a\x00')
        self.assertEqual(raw[0x64fd1a:0x64fd1c], b'\x6a\x00')

    def test_transitions(self):
        """执行原过渡构造字段、两路查帧及删除匹配，确认移出没有第 4 个选帧器。"""
        m = OriginalGameWindows()
        for site, frame in zip(QUEUE[0xA56740], (0x60, 0x5D, 0x5D, 0x5F), strict=True):
            self.assertEqual(m.read(site - 2) & 0xffff, 0x6a | frame << 8)
        slot, motion = m.manager + 0x2000, m.manager + 0x3000
        m.write(m.manager+0x1268, slot, slot+0x38, slot+0x38)
        for frame in range(1, 0x74):
            m.write(slot, frame, 0)
            self.assertEqual(m.call(0xA449F0, m.manager, frame, 0, 0), slot)
            self.assertEqual(m.call(0xA449F0, m.manager, frame+1, 0, 0), 0)
            for enter, start, end in ((1, 0x52BCC8, 0x52BCF8), (0, 0x52BD90, 0x52BDBF)):
                m.write(m.stack+8, frame, enter)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack-0x100)
                m.cpu.reg_write(UC_X86_REG_ESI, motion)
                m.cpu.emu_start(0x52BB67, 0x52BB7F, count=16)
                self.assertEqual(m.read(motion+0x1d0) & 255, enter)
                m.cpu.emu_start(start, end, count=32)
                self.assertEqual(m.read(m.cpu.reg_read(UC_X86_REG_ESP)), frame)

    def test_projection(self):
        """原路径的终点与图集中每个未登记前景逐行比对。"""
        self.assertEqual(EVIDENCE.read_text(), inventory())


if __name__ == '__main__':
    if sys.argv[1:] == ['--write']:
        EVIDENCE.write_text(inventory())
    else:
        unittest.main()
