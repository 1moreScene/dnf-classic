"""对照同版本房间选帧和真实频道的两层小地图，全部使用离屏输入。"""
import hashlib
import json
import struct
import unittest

import test_dungeon_session as session
from reference_game_windows_exe import OriginalGameWindows
from reference_npk import ROOT, filename_key, read_index, parse_img
from reference_physics_exe import OriginalPhysics
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ECX
from version_manifest import load_sources
from viewport import HEIGHT, INSET, WIDTH


# 展开图靠在圆图左侧，预留一格和 MiniMap.img 第 30 帧的边框宽度。
MAP_SHIFT = 546 + INSET - 18 - 6 - 627


class MinimapEvidence(unittest.TestCase):
    """独立检查来源包、重建正文和原函数的显式种子选帧。"""

    def test_resources(self):
        """对比目录、条目正文与清单，禁止把未引用的 minimap.img 一起拷入。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        root = ROOT / 'dnf-client'
        report = json.loads((root / 'dungeon-minimap-resources.json').read_bytes())
        names = set()
        for pack in report['packages']:
            def entries(path, digest):
                """按同版本目录索引读取并保留独立 IMG 字节。"""
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), digest)
                with path.open('rb') as source:
                    index = read_index(source, path.stat().st_size, key)
                    result = {}
                    for entry in index:
                        source.seek(entry['offset'])
                        result[entry['path']] = source.read(entry['bytes'])
                    return result
            source = entries(load_sources()['client'] / pack['source'], pack['source_sha256'])
            output = entries(root / pack['output'], pack['sha256'])
            for name, body in output.items():
                self.assertEqual(source[name], body)
                self.assertEqual(len(parse_img(body)['frames']), 122)
                names.add(name)
        self.assertEqual(names, {f'sprite/map/minimap/act{i}.img' for i in (1, 2, 3, 6)})

    def test_room_frames(self):
        """A41D30 保留 92B830 的原计算，BAC6E0 仅返回收到的图集帧号。"""
        exe = OriginalPhysics()
        exe.cpu.mem_write(0xBAC6E0, bytes.fromhex('8b442404 c20400'))
        for shape in range(16):
            for seed in (0, 9, 30, 44, 65535 * 255 * 255):
                for lit in (0, 1):
                    stack = 0x200f000
                    exe.cpu.mem_write(stack, struct.pack('<5I', exe.stop, shape, seed, lit, exe.obj))
                    exe.cpu.reg_write(UC_X86_REG_ESP, stack)
                    exe.cpu.emu_start(0xA41D30, exe.stop, count=500)
                    self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), exe.stop)
                    state = seed
                    for _ in range(3):
                        state = (state * 0x41c64e6d + 0x3039) & 0xffffffff
                    frame = (shape-1)*8 + ((state >> 16) & 3) + 4*lit if shape else 120+lit
                    self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EAX), frame)

    def test_escape(self):
        """执行原动作 48 的键位查询、两类窗口关闭、队列消费及下一次菜单分派。"""
        for inventory in (False, True):
            with self.subTest(inventory=inventory):
                self.check_escape(inventory)

    def check_escape(self, inventory):
        """构造副本内已展开的 92 号图，按需在右侧槽挂上物品栏。"""
        exe = OriginalGameWindows()
        manager, cpu = exe.manager, exe.cpu
        popup, control, layer = 0x2020000, 0x2020400, 0x2020800
        active, pool, queue = 0x2020c00, 0x2020c20, 0x2020c40
        exe.write(popup, 0xeb6284, 92, control)
        exe.control(control, [573 + MAP_SHIFT, 30, 54, 72])
        exe.control(layer, [-INSET, 0, WIDTH, HEIGHT], [control])
        exe.write(manager+0x100, layer)
        exe.write(active, popup)
        exe.write(manager+0x108+92*16, active, active+4, active+4)
        exe.write(manager+0xcf8+92*16, pool, pool, pool+4)
        exe.write(manager+0x18e8, queue, queue, queue+4)
        cpu.mem_write(0x11610a0, b'\x01')
        # 无其他交互。给状态查询提供未激活对象及不可见的控件。
        blank = 0x2030000
        exe.write(blank+8, blank+0x800)
        for offset in (0x1b18, 0x50, 0xf4, 0x1920, 0x19bc):
            exe.write(manager+offset, blank)
        exe.write(manager+0x68, blank+0x1000)
        exe.write(manager+0xd0, 24, 24)
        exe.write(0x10dc138, 0)
        if inventory:
            bag, panel, root = 0x2060000, 0x2060400, 0x2060800
            exe.write(bag, 0xeacd2c, panel, manager, 1)
            exe.control(panel, [0, 0, 1, 1])
            exe.control(root, [-INSET, 0, WIDTH, HEIGHT], [panel])
            exe.write(manager+0x6c, root, bag)
            exe.write(manager+0xd4, 0, 1)
            # 物品栏关闭回调附带的 +F4 界面未活动，隔离其焦点、显隐和外部通知。
            cpu.mem_write(0xa749d0, b'\xc3')
        # 原 B47940 查询单节点键位树。键盘只报告 Escape 的按下沿，无组合键。
        head, node, keyboard, table = 0x2040000, 0x2040100, 0x2040200, 0x2040300
        exe.write(0x108ca80, head)
        exe.write(head, node, node, node)
        cpu.mem_write(head+0x15, b'\x01')
        exe.write(node, head, head, head, 48, 26)
        exe.write(0x116a528, keyboard)
        exe.write(keyboard, table)
        exe.write(table+0x14, table+0x80, table+0x90)
        cpu.mem_write(table+0x80, bytes.fromhex('837c24041a 0f94c0 c20400'))
        cpu.mem_write(table+0x90, bytes.fromhex('31c0 c20400'))
        # 模块查询固定为副本，菜单控件只记录原 94E880 下发的可见位。
        cpu.mem_write(0x402180, bytes.fromhex('b803000000 c3'))
        menu = 0x2050000
        exe.write(table+0x10, table+0xa0)
        cpu.mem_write(table+0xa0, bytes.fromhex('8b442404 884110 c20400'))
        for i in range(5):
            exe.write(manager+0x1a44+i*4, menu+i*0x100)
            exe.write(menu+i*0x100, table)

        exe.call(0x952c40, manager)
        self.assertEqual(exe.read(manager+0x18ec), queue+4)
        self.assertEqual(exe.read(queue), popup)
        self.assertEqual(exe.children(layer), [control])
        self.assertEqual(exe.read(menu+0x410), 0)
        if inventory:
            self.assertEqual(exe.children(root), [])
            self.assertEqual(exe.read(manager+0xd8) & 255, 0)
        exe.call(0x9533b0, manager)
        self.assertEqual(exe.read(manager+0x10c+92*16), active)
        self.assertEqual(exe.read(pool), popup)
        self.assertEqual(exe.children(layer), [])
        self.assertEqual(cpu.mem_read(0x11610a0, 1), b'\x01')
        exe.call(0x952c40, manager)
        self.assertEqual(exe.read(menu+0x410), 1)

    def test_popup_calls(self):
        """执行 9F6360 的双循环、定位和领主分支，替换外部对象查询与最终绘图。"""
        exe = OriginalPhysics()
        cpu = exe.cpu
        view, window, close = exe.obj, exe.obj + 0x300, exe.obj + 0x500
        world, dungeon = exe.owner, exe.owner + 0x400
        sizes, grid, loaded = exe.table, exe.table + 0x80, exe.table + 0x100
        ui, atlas = exe.vector, exe.vector + 0x4000
        for field, value in [
            (view+8, window), (view+0xd0, close), (view+0xd4, ui),
            (world+0x94, dungeon), (world+0x98, 1), (world+0x9c, 0),
            (dungeon+0x8c, atlas), (dungeon+0xf4, sizes), (dungeon+0x104, sizes+16),
            (sizes, 2), (sizes+4, 3), (sizes+20, grid), (0x108e53c, loaded),
            (0x108e4e8, 0), (0x108e4f0, 0), (0x108e4f8, 2),
            (0x108e500, -1), (0x108e508, -1), (0x108c6f0, exe.owner_table),
            (exe.owner_table+0x1904, exe.owner_table+0x2000),
            (exe.owner_table+0x64, dungeon), (0x108c9b8, 0),
            (ui+30*64+28, 6), (ui+28*64+28, 6 << 16), (ui+36*64+28, 22),
        ]:
            exe.write_i(field, value)
        for i, shape in enumerate([9, 4, 11, 12, 3, 6]):
            exe.write_i(grid+4*i, shape)
        # 真实洛兰的第一行，测试已访问左格、当前右格和未探索的左下领主格。
        for i, index in enumerate([3, 4]):
            room = exe.owner + 0x1000 + 0x400*i
            exe.write_i(loaded+4*i, room)
            exe.write_i(room+0x50, index)
        cpu.mem_write(0x43fbd0, b'\xb8' + struct.pack('<I', world) + b'\xc3')
        cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        cpu.mem_write(0x571010, bytes.fromhex('b802000000 c20400'))
        cpu.mem_write(0xbb1b10, b'\xb8' + struct.pack('<I', ui) + bytes.fromhex('c20400'))
        cpu.mem_write(0xbac6e0, bytes.fromhex('8b442404 c1e006 01c8 c20400'))
        cpu.mem_write(0xbcbaf0, bytes.fromhex('c20c00'))
        cpu.mem_write(0xbcbbe0, bytes.fromhex('c22400'))
        draws = []

        def record(machine, address, size, context):
            """从原始绘制栈参数还原图集、帧号和屏幕位置。"""
            stack = machine.reg_read(UC_X86_REG_ESP)
            x, y, sprite = struct.unpack('<3i', machine.mem_read(stack+4, 12))
            source = atlas if sprite >= atlas else ui
            draws.append((source, (sprite-source)//64, x, y))

        for address in (0xbcbaf0, 0xbcbbe0):
            cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        stack = 0x200f000
        cpu.mem_write(stack, struct.pack('<II', exe.stop, window))
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.reg_write(UC_X86_REG_ECX, view)
        cpu.emu_start(0x9f6360, exe.stop, count=30000)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), exe.stop)
        self.assertEqual([exe.read_i(window+i) for i in (20, 24, 28, 32)], [573, 30, 54, 72])
        self.assertEqual([exe.read_i(close+i) for i in (20, 24)], [611, 32])
        self.assertIn((ui, 3, 615, 52), draws)
        self.assertIn((ui, 37, 592, 86), draws)
        self.assertIn((ui, 36, 586, 33), draws)
        self.assertEqual([(x, y) for src, _, x, y in draws if src == atlas],
                         [(591, 48), (609, 48), (591, 84), (591, 84)])


class MinimapSession(unittest.TestCase):
    """使用独立数据库进洛兰，观察真实流转中的 HUD、窗口与鼠标命中。"""
    setUp = session.DungeonSession.setUp
    start = session.DungeonSession.start
    stop = session.DungeonSession.stop
    tearDown = session.DungeonSession.tearDown
    peer = session.DungeonSession.peer
    ui = session.DungeonSession.ui
    create = session.DungeonSession.create

    def test_two_layers(self):
        """同时检查两种输入、窄图留白、领主位置、聊天拦截和回城卸载。"""
        self.create()
        folder = ROOT / 'artifacts/dungeon'
        folder.mkdir(exist_ok=True)
        events = session.gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='pointer_leave'),
            dict(type='checkpoint', name='hud', screenshot=str(self.root / 'minimap.png')),
            dict(type='physical_key_state', key='KeyN', down=True),
            dict(type='physical_key_state', key='KeyN', down=False),
            dict(type='checkpoint', name='full', screenshot=str(self.root / 'dungeon-map.png')),
            dict(type='click', control='game-window:dungeon-map:close'),
            dict(type='checkpoint', name='closed'),
            dict(type='click', control='dungeon-map-toggle'),
            dict(type='checkpoint', name='mouse'),
            dict(type='key', key='n'),
            dict(type='key', key='Enter'), dict(type='key', key='n'), dict(type='key', key='Escape'),
            dict(type='checkpoint', name='chat'),
            dict(type='click', control='dungeon-map-toggle'),
            dict(type='checkpoint', name='before-esc'),
            dict(type='key', key='Escape'), dict(type='checkpoint', name='after-esc'),
            dict(type='key', key='I'), dict(type='key', key='n'),
            dict(type='checkpoint', name='both'),
            dict(type='key', key='Escape'), dict(type='checkpoint', name='after-both'),
            dict(type='key', key='Escape'), dict(type='checkpoint', name='menu'),
            dict(type='click', control='system:town'),
            dict(type='wait_server')]
        data, _ = self.ui(events)
        states = data['checkpoints']
        for name in ('hud', 'full', 'closed', 'mouse', 'chat'):
            state = states[name]
            controls = dict(zip(state['control_names'], state['ui']['states']))
            self.assertEqual(controls['minimap-background']['position'], [546 + INSET, 34])
            self.assertEqual(controls['minimap-room-578-60']['position'], [578 + INSET, 60])
            self.assertEqual(controls['minimap-player']['position'], [580 + INSET, 63])
            self.assertEqual(controls['dungeon-map-toggle']['position'], [605 + INSET, 23])
            self.assertEqual('dungeon-map-player' in controls, name in ('full', 'mouse'))
            if name in ('full', 'mouse'):
                x, y = state['dungeon']['start']['position']
                bx, by = state['dungeon']['boss']
                self.assertEqual(controls['dungeon-map-player']['position'], [597+MAP_SHIFT+18*x, 52+18*y])
                self.assertEqual(controls['dungeon-map-boss']['position'], [592+MAP_SHIFT+18*bx, 50+18*by])
                self.assertEqual(controls['game-window:dungeon-map:close']['position'], [611 + MAP_SHIFT, 32])
                self.assertEqual(sum(c.startswith('dungeon-map-room-') for c in controls), 2)
        for name in ('before-esc', 'after-esc', 'both', 'after-both', 'menu'):
            names = states[name]['control_names']
            self.assertIn('minimap-player', names, name)
            self.assertEqual('dungeon-map-player' in names, name in ('before-esc', 'both'), name)
            self.assertEqual('game-window:inventory:close' in names, name == 'both', name)
            self.assertEqual('system:town' in names, name == 'menu', name)
        self.assertEqual(data['flow']['page'], 'town')
        self.assertNotIn('minimap-player', data['control_names'])
        self.assertNotIn('dungeon-map-player', data['control_names'])
        for name in ('minimap.png', 'dungeon-map.png'):
            (folder / name).write_bytes((self.root / name).read_bytes())
