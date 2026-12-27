"""隔离执行固定版 EXE 的拾取和单色绘图，并逐像素检查离屏城镇角色。"""
from viewport import INSET, WIDTH
import os
from pathlib import Path
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)
from reference_game_cursor_exe import OriginalGameCursor
from reference_npk import decode_pixels, resolve
from test_town import TownReference
import test_town_presence as town
from test_ui_runtime import png


class TownHover(OriginalGameCursor):
    """沿用真实拾取、虚表和时钟边界，分别记录通用贴图参数和设备颜色。"""
    town, area, actor = 0x2031000, 0x2040000, 0x2050000
    animation, renderer = 0x2071000, 0x2080000

    def __init__(self):
        """建立一个有负层和正层的角色，两个附件首帧均标为 LINEARDODGE。"""
        super().__init__()
        self.town_pick((200, 300), [self.actor], 0)
        self.write(self.area + 0x10, 0x2041000, 0x2041004)
        self.write(self.manager + 0x199c, self.object)
        self.write(self.town + 0x44, self.town + 0x1000)
        self.write(self.town + 0x1090, self.area)
        self.write(0x108bdd8, 0x2034000)
        self.write(0x20344e8, 1)
        self.write(0x116b2a0, self.renderer)
        self.write(self.actor + 0xd8, self.animation)
        head = self.animation + 0x2000
        for i in range(3):
            clip = self.animation + i * 0x400
            self.write(clip + 0x6c, 1 + i)
            self.write(clip + 0x10c, -1)
            self.write(clip + 0x60, clip + 0x200, clip + 0x28c)
            self.write(clip + 0x224, 2)
            empty = head + i * 0x100
            self.write(clip + 0x134, empty)
            self.write(empty, empty)
        self.write(head, head + 0x40)
        self.write(head + 0x40, head + 0x80, 0, -1, 0, self.animation + 0x400)
        self.write(head + 0x80, head, 0, 1, 0, self.animation + 0x800)
        self.cpu.mem_write(0x54a6c0, b'\xc3')
        self.calls = []
        self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=0x54a6c0, end=0x54a6c0)

    def record(self, cpu, address, size, user):
        """读取原贴图位置、图层、顶点颜色和 BA9E40 写入的设备状态。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        self.calls.append(tuple(self.read(args + k) for k in (0, 4, 8, 24))
                          + (self.read(self.renderer + 0x40948), self.read(self.renderer + 0x4094c)))

    def update(self, now, point=(200, 300)):
        """由原指针可见位、投影和城镇时钟决定悬停对象及其四个绘制字段。"""
        self.proc(now, point)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_EDI, self.town)
        self.cpu.emu_start(0xb2096e, 0xb20a93, count=2000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xb20a93
        return self.read(self.town + 0xc4)

    def outline(self, opacity=255):
        """从公共物件绘制的当前 ANI 查询起执行，停在正常角色绘制之前。"""
        self.calls.clear()
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.write(self.stack - 16, 200, 300, 0, opacity << 24)
        self.cpu.emu_start(0x4a7055, 0x4a71e1, count=30000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x4a71e1
        return self.calls

    def device_color(self):
        """把实际贴图提交记录送入原 BC6007，读取调用图形设备前的状态号和颜色。"""
        self.write(self.renderer + 0x40948, *self.calls[0][-2:])
        self.cpu.reg_write(UC_X86_REG_ESI, self.renderer)
        self.cpu.reg_write(UC_X86_REG_EDI, self.renderer + 0x40948)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0xbc6007, 0xbc6037, count=50)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xbc6037
        return self.read(self.stack - 12), self.read(self.stack - 8)


class TownHoverTests(unittest.TestCase):
    """调用原始机器码验证拾取门和每个方向的三个实际贴图调用。"""

    def test_native_hover(self):
        """检验三角波、对象透明度、附件顺序、普通混合以及离开和空闲时清除。"""
        native = TownHover()
        for now, alpha in [(0, 100), (250, 177), (500, 255), (600, 224),
                           (750, 177), (999, 100), (1000, 100)]:
            self.assertEqual(native.update(now), native.actor)
            for opacity in (255, 127):
                color = (alpha * opacity // 255) << 24 | 0xffffff
                self.assertEqual(native.outline(opacity), [
                    (x, y, layer, color, 0x10000, alpha << 24 | 0xff9b)
                    for x in (199, 200, 201) for y in (299, 300, 301)
                    if (x, y) != (200, 300) for layer in (2, 1, 3)])
                self.assertEqual(native.device_color(), (60, alpha << 24 | 0x9bff00))
        self.assertEqual(native.update(2000), 0)
        self.assertEqual(native.outline(), [])
        self.assertEqual(native.update(2010, (201, 300)), native.actor)
        self.assertEqual(native.update(2020, (230, 300)), 0)
        self.assertEqual(native.outline(), [])


class TownHoverPixels(unittest.TestCase):
    """使用临时服务端、两条街道连接和正式离屏客户端核对整个画面。"""
    setUp = town.TownPresence.setUp
    start = town.TownPresence.start
    stop = town.TownPresence.stop
    tearDown = town.TownPresence.tearDown
    peer = town.TownPresence.peer
    ui = town.TownPresence.ui
    select = town.TownPresence.select
    cross = town.TownPresence.cross

    def test_hover_pixels(self):
        """两人面朝相反方向，切换悬停、打开物品栏、移出和空闲均不留下旧轮廓。"""
        creator = self.peer()
        creator.roster()
        for name in ('角色甲', '角色乙', '角色丙'):
            self.assertEqual(creator.create(name, 0)[0], b'\1')
        others = []
        for slot, (x, direction) in enumerate([(615, 6), (915, 4)], 1):
            peer = creator if slot == 1 else self.peer()
            peer.roster()
            self.select(peer, slot)
            self.cross(peer, town.position(474, 326, 2), 0, 785, 158, others)
            peer.send(37, town.position(x, 247, direction))
            peer.send(15)
            self.assertEqual(peer.receive(), (1, 15, b'\0\1'))
            for other, _ in others:
                self.assertEqual(other.receive()[:2], (0, 22))
            others.append((peer, town.area(peer.actor, 0, x, 247, direction)))

        def shot(name):
            """在同一游戏时刻截取不同指针位置的无损画面。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / (name + '.png')))

        def pixels(name):
            """用独立 PNG 解码器取得 RGB 画布。"""
            return b''.join(png(self.root / (name + '.png'))[2])

        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')]
        events += town.enter_street() + town.walk('Down', 600)
        # 请求结束不保证街道快照已经到达，先确认两个远端角色均已入场。
        events += [dict(type='wait_status', town_players=2)]
        right, left = [dict(type='pointer', x=x, y=364) for x in (172, 472)]
        leave, inventory = dict(type='pointer_leave'), dict(type='key', key='I')
        events += [shot('base'), right, shot('right'), left, shot('left'),
                   inventory, shot('covered'), inventory, shot('restored'), leave, shot('gone'),
                   dict(type='tick', milliseconds=400), shot('dim-base'), right, shot('dim'),
                   dict(type='tick', milliseconds=2000), shot('idle'), leave, shot('idle-base')]
        report, _ = self.ui(events)
        points = report['checkpoints']
        self.assertEqual(points['covered']['ui']['cursor']['frame'], 62)
        self.assertEqual(pixels('left'), pixels('restored'))
        self.assertEqual(pixels('base'), pixels('gone'))
        self.assertFalse(points['idle']['ui']['cursor']['visible'])
        self.assertEqual(pixels('idle'), pixels('idle-base'))
        reference = OutlineReference()
        for name, x, elapsed, alpha in [('right', 200, 600, 224), ('left', 500, 600, 224),
                                       ('dim', 200, 1000, 100)]:
            ui = points[name]['ui']
            self.assertEqual(ui['elapsed_ms'], town.STREET_WAIT + elapsed)
            self.assertEqual(ui['hits'], points['base']['ui']['hits'])
            reference.canvas = bytearray(pixels('dim-base' if name == 'dim' else 'base'))
            reference.outline(x, 367, name == 'left', town.STREET_WAIT + elapsed, alpha)
            self.assertTrue(reference.canvas == pixels(name), name)
        if folder := os.environ.get('DNF_TOWN_CAPTURE'):
            output = Path(folder)
            output.mkdir(parents=True, exist_ok=True)
            for name in ('base', 'right', 'left', 'dim', 'covered', 'idle'):
                (output / (name + '.png')).write_bytes((self.root / (name + '.png')).read_bytes())


class OutlineReference(TownReference):
    """从 PVF 的 LAY 和 ANI 读取默认鬼剑士各层，独立组合八个方向。"""

    def sprite(self, path, index, position, effect, alpha):
        """本用例所有非空 IMG 均为二值 Alpha，保留相同像素在不同层的多次贡献。"""
        raw, image = self.images['sprite/' + path.lower()]
        _, frame = resolve(image, index)
        _, data = decode_pixels(raw, image, index)
        if not data:
            return
        assert (frame['color'], effect, alpha) == (14, 0, 255)
        for i, high in enumerate(data[1::2]):
            if high & 128:
                x = position[0] + frame['trim_x'] + i % frame['width']
                y = position[1] + frame['trim_y'] + i // frame['width']
                self.ink.append((x, y))

    def outline(self, x, y, mirrored, elapsed, alpha):
        """普通外观完全覆盖中心。只在外部像素叠加单色，再画原版气泡指针。"""
        self.ink = []
        self.swordman(elapsed, (0, 0))
        layers = [(x + (-1 - i if mirrored else i), y + j) for i, j in self.ink]
        opaque = set(layers)
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for u, v in layers:
                    if (u + dx, v + dy) in opaque:
                        continue
                    at = ((v + dy) * WIDTH + INSET + u + dx) * 3
                    for i, channel in enumerate((155, 255, 0)):
                        old = self.canvas[at + i]
                        self.canvas[at + i] = (channel * alpha + old * (255 - alpha) + 127) // 255
        super().sprite('interface/base.img', 124 + elapsed // 180 % 4, (x - 28, 364))
