"""由本地 EXE 分支、原始 NPK 和真实进出房间的回放核对城镇过场。"""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_characters import Reference
from reference_cutscene import extend_picture
from reference_npk import filename_key, parse_img, read_index
from reference_physics_exe import OriginalPhysics
from reference_pvf import Archive
from test_characters import CLIENT, ROOT
import test_town_presence as presence
from test_ui_runtime import png
from version_manifest import load_sources
from viewport import HEIGHT, INSET, SIZE, WIDTH


# 由原版插图、项目扩绘层和标题动画独立合成的桌面宽屏首帧 RGB 摘要。
ELVENGARD = '81e63ba98cd0af70ec5761db7849af15b8112d906c2de8cd2a5676266e2fbca3'
OUTPUT = ROOT / 'artifacts/town-cutscene'


def pixels(path):
    """从离屏 PNG 重新解码全部像素，忽略编码器的压缩差异。"""
    width, height, rows = png(path)
    assert (width, height) == SIZE
    return b''.join(rows)


def digest(path):
    """按截图原始行顺序计算 RGB 摘要。"""
    return hashlib.sha256(pixels(path)).hexdigest()


class EntryBranch(OriginalPhysics):
    """只提供旧区域、目标区域和城镇会话，运行原分支直至装载资源或跳过。"""
    def __init__(self):
        """原 43FDE0 同样在隔离 CPU 内运行，三个终点均位于外部资源调用之前。"""
        super().__init__()
        for pc in (0xb21532, 0xb2165c, 0xb21686):
            self.cpu.hook_add(UC_HOOK_CODE, self.stop_at_branch, begin=pc, end=pc)

    def stop_at_branch(self, cpu, address, size, user):
        """记录实际到达的分支。"""
        self.branch = address
        cpu.emu_stop()

    def enter(self, previous, current, old_gate, gate, completed, mode=1):
        """区域类型 1 为 gate，保留前次完成标志和前后城镇编号。"""
        base = 0x200f000
        old = self.vector if previous else 0
        self.write_i(0x108bdd8, self.owner)
        self.write_i(self.owner + 0x4e8, mode)
        self.write_i(self.obj + 0x80, self.table)
        self.write_i(self.obj + 0x7c, current)
        self.write_i(self.obj + 0x8d, completed)
        self.write_i(self.vector + 0x20, old_gate)
        self.write_i(self.table + 0x20, gate)
        self.write_i(base - 0x14, previous)
        self.write_i(base - 0x10, old)
        for reg, value in [(UC_X86_REG_EBP, base), (UC_X86_REG_ESP, base - 64),
                           (UC_X86_REG_ESI, self.obj), (UC_X86_REG_EDI, old)]:
            self.cpu.reg_write(reg, value)
        self.branch = None
        self.cpu.emu_start(0xb214e7, self.stop, count=100)
        assert self.branch is not None
        return self.branch == 0xb21532


class OriginalPictures(Reference):
    """用原始 NPK 合成画芯与标题，宽屏新增部分使用项目的扩绘层。"""
    def __init__(self):
        """以固定 EXE 的帧号和透明度为准，只读取插图、版本标识和标题的来源包。"""
        self.images = {}
        self.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cpu = OriginalPhysics().cpu
        self.alpha_ref = cpu.mem_read(0xbc5d36, 1)[0]
        self.frame = cpu.mem_read(0xb1ed85, 1)[0]
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        source = load_sources()['client'] / 'ImagePacks2'
        for name in ('sprite.NPK', 'sprite_map_cutscene.NPK', 'sprite_map_title.NPK'):
            path = source / name
            with path.open('rb') as stream:
                for row in read_index(stream, path.stat().st_size, key):
                    if not row['path'].startswith(('sprite/map/cutscene/', 'sprite/map/title/', 'sprite/nowloading.img')):
                        continue
                    stream.seek(row['offset'])
                    raw = stream.read(row['bytes'])
                    self.images[row['path']] = raw, parse_img(raw)

    def compose(self, image, title):
        """B1EC90 按原点绘制两张图片，再将标题动画放在逻辑屏幕中心。"""
        self.canvas = bytearray(WIDTH * HEIGHT * 3)
        if image:
            self.sprite(*image)
            extend_picture(self.canvas, *image)
        else:
            # 没有对应插图时只显示版本标识，两侧是保留页的遮罩。
            for y in range(HEIGHT):
                for x in (0, WIDTH-INSET):
                    start = (y*WIDTH + x)*3
                    self.canvas[start:start+INSET*3] = bytes([16]) * (INSET*3)
        self.sprite('sprite/nowloading.img', self.frame)
        if title:
            self.animation(title, (320, 240))
        return hashlib.sha256(self.canvas).hexdigest()


class TownCutscenes(unittest.TestCase):
    """不解锁业务入口，逐个验证登记表及其实际图片。"""
    def test_trigger(self):
        """初次安装、同城、跨城、重复出门、特殊模式均执行原判断。"""
        native = EntryBranch()
        self.assertFalse(native.enter(0, 1, 0, 1, 0))
        self.assertTrue(native.enter(1, 1, 1, 0, 0))
        self.assertFalse(native.enter(1, 1, 1, 0, 1))
        self.assertFalse(native.enter(1, 1, 0, 0, 0))
        self.assertFalse(native.enter(1, 1, 0, 1, 1))
        self.assertTrue(native.enter(2, 1, 0, 0, 1))
        for mode in range(4, 11):
            self.assertFalse(native.enter(1, 2, 0, 0, 1, mode))

    def test_all_areas(self):
        """从登记表独立读取每一张 MAP 的所属城镇，逐城核对组合后的整幅画面。"""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        folder = Path(temporary.name)
        probe = CLIENT.parent / 'examples' / ('town_cutscene_probe' + CLIENT.suffix)
        result = json.loads(subprocess.check_output([probe, folder], cwd=ROOT, timeout=120))
        src = OriginalPictures()
        expected = {}
        (OUTPUT / 'regions').mkdir(parents=True, exist_ok=True)
        for number, path in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', src.pvf.read('town/town.lst')):
            town = int(number)
            script = src.pvf.read('town/' + path.decode('cp949')).decode('cp949')
            image = re.search(r'\[cutscene image\]\s+\x60([^\x60]+)\x60\s+(\d+)', script)
            title = re.search(r'\[entering title\]\s+\x60([^\x60]+)\x60', script)
            image = [image[1], int(image[2])] if image else None
            title = 'town/' + title[1].lower() if title else None
            for area in re.findall(r'\[area\]\s+(\d+)', script):
                expected[town, int(area)] = dict(image=image, title=title, elapsed_ms=0)
            actual = digest(folder / f'{town}.png')
            self.assertEqual(actual, src.compose(image, title), path)
            (OUTPUT / 'regions' / f'{town}.png').write_bytes((folder / f'{town}.png').read_bytes())
            if town == 1:
                self.assertEqual(actual, ELVENGARD)
        self.assertEqual(len(result), 50)
        self.assertEqual({(r['town'], r['area']): r['cutscene'] for r in result}, expected)


class TownSession(unittest.TestCase):
    """临时服务端与正式客户端回放，验证过场起止、输入隔离和再次出门。"""
    setUp = presence.TownPresence.setUp
    start = presence.TownPresence.start
    stop = presence.TownPresence.stop
    tearDown = presence.TownPresence.tearDown
    peer = presence.TownPresence.peer
    ui = presence.TownPresence.ui

    def test_first_exit(self):
        """插图期间新按下的方向键立即生效，松键后停步，鼠标和窗口快捷键不会补执行。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('入城过场')[0], b'\1')
        peer.close()
        OUTPUT.mkdir(parents=True, exist_ok=True)
        wait = dict(type='wait_server')
        events = [wait, dict(type='key', key='Enter'), wait, dict(type='checkpoint', name='room')]
        events += presence.walk('Down', 630)
        down = dict(type='physical_key_state', key='ArrowDown', down=True)
        events += [dict(type='pointer', x=310, y=314), dict(type='right_mouse', down=True),
                   down, dict(type='key', key='I')]
        previous = 0
        for ms in (0, 300, 600, 1800, 1950, 2099, 2100, 2400, 2550, 2700, 4800, 4950, 5100):
            events += [dict(type='tick', milliseconds=ms - previous),
                       dict(type='checkpoint', name=str(ms), screenshot=str(self.root / f'{ms}.png'))]
            if ms == 600:
                events.append(dict(down, down=False))
            if ms == 2100:
                events += [dict(type='right_mouse', down=False), dict(type='pointer_leave')]
            previous = ms
        events += presence.walk('Up', 630)
        events += [dict(type='checkpoint', name='returned')]
        events += presence.walk('Up', 520) + presence.walk('Down', 490)
        states = self.ui(events + [dict(type='checkpoint', name='again')])[0]['checkpoints']
        for label in ('room', 'returned', 'again', '5100'):
            self.assertNotIn('cutscene', states[label]['town'])
        self.assertEqual(states['returned']['town']['entry']['position'], [474, 336])
        self.assertEqual(states['again']['town']['entry']['area'], 0)
        for ms in (0, 300, 600, 1800):
            self.assertEqual(digest(self.root / f'{ms}.png'), ELVENGARD)
        start, moving, stopped = (states[str(ms)]['town']['player']['previous_position']
                                  for ms in (0, 300, 600))
        self.assertEqual(start, [785, 158])
        self.assertGreater(moving[1], start[1])
        self.assertGreater(stopped[1], moving[1])
        full = pixels(self.root / '0.png')
        for ms, alpha in [(1950, 127), (2099, 254)]:
            darken = bytes((v * (255 - alpha) + 127) // 255 for v in range(256))
            self.assertEqual(digest(self.root / f'{ms}.png'), hashlib.sha256(full.translate(darken)).hexdigest())
        # 从原始 ANI 定位标题内的纯白笔画。遮罩盖住街景时 HUD 可见，标题淡入后位于遮罩上层。
        source = OriginalPictures()
        source.canvas = bytearray(len(full))
        source.animation(states['0']['town']['cutscene']['title'], (320, 240))
        white = b'\xff' * 3
        strokes = [i for i in range(0, len(full), 3) if source.canvas[i:i + 3] == white]
        self.assertTrue(strokes)
        black = pixels(self.root / '2100.png')
        street = pixels(self.root / '2700.png')
        self.assertTrue(any(black))
        self.assertTrue(all(black[i:i + 3] == bytes(3) and street[i:i + 3] == white for i in strokes))
        for path in self.root.glob('[0-9]*.png'):
            (OUTPUT / path.name).write_bytes(path.read_bytes())
        for ms, alpha in [(0, 0), (1800, 0), (1950, 127), (2099, 254), (2100, 255),
                          (2400, 229), (2700, 204), (4800, 25), (5100, 0)]:
            point = states[str(ms)]
            self.assertEqual(point['screen_fade'], alpha, ms)
            if ms >= 600:
                self.assertEqual(point['town']['player']['previous_position'], stopped)
            self.assertEqual('town-player-circle' in point['control_names'], ms >= 2100)
            if ms < 2100:
                self.assertFalse(point['ui']['hits'])
        for ms, alpha in [(2100, 0), (2400, 0), (2550, 127), (2700, 255), (4800, 255), (4950, 127)]:
            point = states[str(ms)]
            index = point['control_names'].index('town-entering-title')
            self.assertEqual(point['ui']['states'][index]['alpha'], alpha, ms)
        self.assertNotIn('town-entering-title', states['5100']['control_names'])
