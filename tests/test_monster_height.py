"""在本地 Citris-60 指令中复核怪物首帧、虚表、高度缓存、尺寸消费和派生类赋值。"""
import json
import re
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_ani import parse
from reference_npk import parse_img, resolve
from reference_pvf import Archive
from monster_reaction_evidence import Constructors

CLIENT = ROOT / 'dnf-client'
DATA = ROOT / 'docs/resources/evidence/monster-height.json'


class NativeHeight(OriginalGameWindows):
    """保留 DF48A4 实际表、AD8030 帧选择、AD61F0、浮点转换与递归展开。"""

    def __init__(self):
        """只用空壳代替粒子储存容器和日志。"""
        super().__init__()
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.write(0x1164314, 0)
        self.write(self.manager, 0xdf48a4)
        self.motion = self.manager + 0x4000
        self.action = self.manager + 0x5000
        self.effect = self.manager + 0x6000
        self.particle = self.manager + 0x7000
        self.write(self.effect + 4, self.manager)
        self.write(self.effect + 0xc4, self.particle)
        self.write(self.particle, self.particle + 0x100)
        self.write(self.particle + 0x124, self.stop + 8)
        self.cpu.mem_write(self.stop + 8, bytes.fromhex('8bc1c3'))
        self.write(0x107f5ac, self.stop + 10)
        self.cpu.mem_write(self.stop + 10, bytes.fromhex('c3'))

    def frame(self, motion, *, xy, trim, size, scale=(1., 1.), flip=0, canvas=0):
        """在动画中布置首帧、裁剪信息与受保护浮点字段。"""
        frame = motion + 0x200
        image = motion + 0x400
        self.write(motion + 0x60, frame, frame + 0x8c)
        self.write(frame, image if any(size) else 0)
        self.write(frame + 8, *xy)
        self.write(frame + 0x54, flip)
        self.cpu.mem_write(image + 0x1c, struct.pack('<HHhhH', *size, *trim, canvas))
        for address, value in zip((frame + 0x10, frame + 0x14), scale):
            self.write(address, address + struct.unpack('<I', struct.pack('<f', value))[0])
        return motion

    def execute(self, start, end, obj):
        """执行原片段直至指定汇合点，不能提前退出。"""
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESI, obj)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack + 0x400)
        self.cpu.emu_start(start, end, count=20000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def measure(self, motion=None, action=None, cached=-1):
        """实际执行待机选择和 5AF5BB 读取高度、左右范围的生产者与消费者。"""
        self.write(self.manager + 0x15c, cached)
        self.write(self.manager + 0x1af4, self.frame(self.motion, **motion) if motion else 0)
        self.write(self.manager + 0x1b94, self.action if action else 0)
        if action:
            self.write(self.action + 0x20, self.frame(self.action + 0x500, **action))
        self.execute(0x4cbdcb, 0x4cbe6e, self.manager)
        self.write(self.particle + 0x10, -1, -1, -1)
        self.execute(0x5af5bb, 0x5af658, self.effect)
        return [signed(self.read(self.particle + n)) for n in (0x18, 0x10)]


def signed(x):
    """还原有符号结果。"""
    return x - (1 << 32) if x >= 1 << 31 else x


def assets():
    """只使用项目 NPK 和 Script.pvf。清单的路径及偏移标识当前 IMG。"""
    images = {}
    for group in ('dungeon-monsters', 'dungeon-maps', 'dungeon-monster-height', 'equipment-effect'):
        metadata = json.loads((CLIENT / (group + '-resources.json')).read_text('utf8'))
        for pack in metadata['packages']:
            for row in pack['entries']:
                images[row['path'].lower()] = (CLIENT / pack['output'], row['offset'], row['bytes'])
    return images


def body(pvf, images, path):
    """从真实 ANI 和 IMG 提取一帧，图像链接交给独立 Python 实现解析。"""
    clip = parse(pvf.read(path))
    frame = clip['frames'][0]
    if frame['image_path_index'] < 0:
        return dict(xy=frame['image_position'], trim=(0, 0), size=(0, 0))
    image = 'sprite/' + clip['image_paths'][frame['image_path_index']]['text'].lower()
    filename, offset, size = images[image]
    with filename.open('rb') as f:
        f.seek(offset)
        img = parse_img(f.read(size))
    _, pixels = resolve(img, frame['image_frame'])
    parameters = {p['code']: p['value']['value'] for p in frame['parameters']}
    scale = tuple(struct.unpack('<f', struct.pack('<I', i))[0] for i in parameters[7]) if 7 in parameters else (1., 1.)
    return dict(xy=frame['image_position'], trim=(pixels['trim_x'], pixels['trim_y']),
                size=(pixels['width'], pixels['height']), canvas=pixels['canvas_width'],
                scale=scale, flip=parameters.get(24, 0))


class MonsterHeight(unittest.TestCase):
    """用原指令的结果约束 Rust 回归中的同一批样本。"""

    def test_virtuals(self):
        """沿用怪物 MP 测试识别本版全部 281 张怪物表。"""
        raw, base, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        count = 0
        for name, _, rva, size, file in sections:
            if name.rstrip(b'\0') != b'.data':
                continue
            for match in re.finditer(re.escape(struct.pack('<I', 0x7ae9b0)), raw[file:file+size]):
                v = base + rva + match.start() - 0x5d8
                count += 1
                for slot, address in [(0xf0, 0x4086e0), (0xf4, 0x4086f0), (0x394, 0x4bb450), (0x3b4, 0x7a6900)]:
                    self.assertEqual(struct.unpack_from('<I', raw, offset(v+slot))[0], address)
        self.assertEqual(count, 281)

    def test_precedence(self):
        """覆盖同时有两种主体、无图、上下和左右镜像、负高及已缓存的情况。"""
        m = NativeHeight()
        a = dict(xy=(-27, -83), trim=(6, 11), size=(58, 92), scale=(1.25, 1.5))
        b = dict(xy=(-4, -54), trim=(0, 3), size=(13, 120), flip=3)
        self.assertEqual(m.measure(a), [108, 92])
        self.assertEqual(m.measure(a, b), [69, 92])
        self.assertEqual(m.measure(None, b), [69, 18])
        self.assertEqual(m.measure(a, b, 0), [0, 92])
        self.assertEqual(m.measure(a, b, 200), [200, 92])
        empty = dict(xy=(20, -30), trim=(18, 0), size=(1, 1), canvas=18)
        self.assertEqual(m.measure(empty), [0, 0])
        self.assertEqual(m.measure(a, empty), [108, 92])
        self.assertEqual(m.measure(None, None), [0, -1])
        self.assertEqual(m.measure(dict(a, xy=(-27, 1))), [-18, 92])

    def test_real_animations(self):
        """真实样本共用一份原始测量结果，避免用 Rust 给自己生成预期。"""
        m = NativeHeight()
        pvf = Archive.open(CLIENT/'Script.pvf')
        images = assets()
        for row in json.loads(DATA.read_text('utf8')):
            with self.subTest(index=row['index']):
                frame = body(pvf, images, row['body'])
                result = m.measure(action=frame) if row['action'] else m.measure(motion=frame)
                self.assertEqual(result, [row['top'], row['width']])

    def test_derived(self):
        """核对 7C22C0 派发和覆盖 +15C 的构造、初始化、阶段与缩放写入。"""
        m = Constructors()
        for i, ctor in ((3002, 0x7bc5d0), (60012, 0x7b3b70), (711, 0x813630),
                        (50064, 0x813be0), (50065, 0x8138c0), (50066, 0x813b70),
                        (50067, 0x813a70), (50068, 0x8137f0), (60109, 0x813b70)):
            m.call(0x7c22c0, 0, i, 18, 0, 0)
            self.assertEqual(m.selected[1], ctor)
        n = NativeHeight()
        for start, expected in ((0x820ae6, 200), (0x7d5aa6, 104), (0x7d5f92, 65)):
            n.execute(start, start+10, n.manager)
            self.assertEqual(n.read(n.manager+0x15c), expected)
        for increase, stage, expected in [(1, 1, 65), (1, 2, 85), (0, 1, 65), (0, 0, 65)]:
            n.write(n.stack+0x408, increase)
            n.cpu.reg_write(UC_X86_REG_EAX, stage)
            n.execute(0x80c205, 0x80c22f, n.manager)
            self.assertEqual(n.read(n.manager+0x15c), expected)
        for scale, expected in [(1.1, 71), (1.3, 84)]:
            n.write(n.manager+0x15c, 65)
            n.cpu.mem_write(n.manager+0x30c8, struct.pack('<f', scale))
            n.execute(0x80d140, 0x80d157, n.manager)
            self.assertEqual(n.read(n.manager+0x15c), expected)


if __name__ == '__main__':
    unittest.main()
