"""同版 EXE 的视频编号、素材登记、真实频道和宽屏任务对白回放。"""
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
import mysql_database
import test_characters as characters
import test_town_presence as presence
from test_npc import ENTER, click
from test_ui_runtime import png
from reference_game_windows_exe import OriginalGameWindows
from viewport import INSET, SIZE
from quest_audit import Archive, JOBS, fields, scripts
from version_manifest import load_sources


class VideoAssets(unittest.TestCase):
    """执行原编号选择指令，并独立核对全部任务和 AVI 正文。"""

    def test_quest_mapping(self):
        """A76FFB 先保留视频参数，女枪手只替换标题，与脚本任务号无关。"""
        client = characters.ROOT / 'dnf-client'
        original = load_sources()['client']
        manifest = json.loads((client / 'class-change-videos.json').read_bytes())
        exe = OriginalGameWindows()
        cpu, frame, player, task = exe.cpu, exe.stack, 0x2020000, 0x2030000
        exe.write(player + 0x18, task)
        self.assertEqual(cpu.mem_read(0xEA03BC, 26), '[grow number]'.encode('utf-16le'))
        videos = {}
        for qid, text in scripts(Archive.open(client / 'Script.pvf'), 'quest'):
            q = dict(fields(text))
            if 'grow number' not in q:
                continue
            self.assertEqual(q['job change quest'], ['1'])
            job, grow = JOBS.index(q['job'][0][2:-2]), int(q['grow number'][0])
            exe.write(task + 0x244, grow)
            for reg, value in ((UC_X86_REG_EDI, job), (UC_X86_REG_ESI, player),
                               (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 0x240)):
                cpu.reg_write(reg, value)
            cpu.emu_start(0xA76FFB, 0xA77029, count=32)
            stack = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(exe.read(stack + 8), 0xEBEE38)
            name = cpu.mem_read(exe.read(stack + 8), 48).decode('utf-16le').rstrip('\0')
            path = name % exe.read(stack + 12)
            self.assertEqual(exe.read(player + 0x14), (2 if job == 5 else job) * 4 + grow)
            data = (client / path).read_bytes()
            self.assertEqual(data, (original / path).read_bytes())
            self.assertEqual(data[:4], b'RIFF')
            self.assertEqual(struct.unpack_from('<I4xII', data, 56), (1, 240, 120))
            videos[path] = (hashlib.sha256(data).hexdigest(), [qid])
        self.assertEqual(len(videos), 23)
        self.assertEqual(videos, {v['path']: (v['sha256'], v['quests']) for v in manifest['files']})

    def test_preview_music(self):
        """执行原播停入口传参及三号跳转表，核对所选音乐与同版文件。"""
        exe = OriginalGameWindows()
        cpu = exe.cpu
        cpu.reg_write(UC_X86_REG_ESI, 0x2020000)
        for target, sites in ((0x584CD0, (0xA7706A, 0xA7BB7F)),
                              (0x584D80, (0xA7BA7A, 0xA7BADB, 0xA7BB0F, 0xA768C1))):
            for start in sites:
                cpu.reg_write(UC_X86_REG_ESP, exe.stack)
                cpu.emu_start(start, target, count=4)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), target)
                self.assertEqual(exe.read(cpu.reg_read(UC_X86_REG_ESP) + 4), 3)
        cpu.reg_write(UC_X86_REG_EAX, 3)
        cpu.emu_start(0x58498A, 0x584B17, count=12)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x584B17)
        ptr = exe.read(cpu.reg_read(UC_X86_REG_ESP))
        tag = cpu.mem_read(ptr, 64).decode('utf-16le').split('\0')[0]
        client = characters.ROOT / 'dnf-client'
        music, = json.loads((client / 'class-change-video-audio.json').read_bytes())['music']
        self.assertEqual(music['id'], tag)
        self.assertEqual((client / music['path']).read_bytes(),
                         (load_sources()['client'] / music['path']).read_bytes())


class VideoFlow(unittest.TestCase):
    """使用隔离 MySQL 和真实网络请求检查视频不会替玩家提交任务。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def test_mentor_video(self):
        """G.S.D 首播、右键、重播、自然结束和退出共用一个任务详情。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('视频核对')[0], b'\1')
        p.close()
        path = self.root / 'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=18')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')
            db.execute('INSERT INTO character_area SELECT character_id,2,2,846,271,5 FROM characters')
        out = self.root.resolve()

        def checkpoint(name):
            """把业务状态和同一帧的宽屏像素一起保存。"""
            return dict(type='checkpoint', name=name, screenshot=str(out / f'{name}.png'))

        def pixels(name):
            """游戏坐标相对居中原点，图像行距取自 PNG 宽度。"""
            width, height, rows = png(out / f'{name}.png')
            self.assertEqual((width, height), SIZE)
            return b''.join(row[(INSET+200)*3:(INSET+440)*3] for row in rows[137:257])

        walk = ENTER + presence.enter_street() + presence.walk('Down', 550) + presence.walk('Right', 2700)
        menu = walk + [dict(type='tick', milliseconds=300)] + click(440, 286)
        escape = dict(type='key', key='Escape')
        choose = dict(type='click', control='quest:row:804')
        # 比较重播首帧时将光标移到视频区域以外，避免按钮处的手形光标进入对照像素。
        outside = dict(type='pointer', x=500, y=100)
        events = menu + [dict(type='click', control='npc:quest'), choose, outside, checkpoint('first'),
                         dict(type='key', key='Enter'), dict(type='tick', milliseconds=3500),
                         checkpoint('playing'), dict(type='right_mouse', down=True),
                         dict(type='right_mouse', down=False), checkpoint('skipped'),
                         dict(type='click', control='quest-video:replay'), outside, checkpoint('replay'),
                         dict(type='tick', milliseconds=22000), checkpoint('replayed'),
                         escape, choose, dict(type='tick', milliseconds=22000), checkpoint('finished'),
                         escape, choose, escape, checkpoint('exited')]
        result, _ = self.ui(events, 'video')
        points = result['checkpoints']
        if folder := os.environ.get('DNF_WINDOW_FRAMES'):
            dest = Path(folder).resolve()
            dest.mkdir(parents=True, exist_ok=True)
            for name in points:
                shutil.copyfile(out / f'{name}.png', dest / f'{name}.png')
        town = points['exited']['audio']['stage']
        self.assertTrue(town)
        self.assertNotIn('M_JOB_GUIDE', town)
        for name in ('first', 'playing', 'replay'):
            self.assertEqual(points[name]['audio']['stage'], ['M_JOB_GUIDE'])
        for name in ('skipped', 'replayed', 'finished'):
            self.assertEqual(points[name]['audio']['stage'], town)
        for name in ('first', 'playing'):
            controls = points[name]['control_names']
            self.assertIn('quest-video:frame', controls)
            self.assertIn('quest-video:hint', controls)
            self.assertNotIn('npc-dialog:body', controls)
        for name in ('skipped', 'replayed', 'finished'):
            controls = points[name]['control_names']
            self.assertIn('quest-video:replay', controls)
            self.assertIn('npc-dialog:body', controls)
            self.assertNotIn('quest-video:frame', controls)
        self.assertIn('quest-video:frame', points['replay']['control_names'])
        self.assertNotIn('quest-video:hint', points['replay']['control_names'])
        self.assertIn('npc-dialog:body', points['replay']['control_names'])
        self.assertNotEqual(pixels('first'), pixels('playing'))
        self.assertEqual(pixels('first'), pixels('replay'))
        self.assertIn('quest:accept', points['exited']['control_names'])
        self.assertFalse(any(n.startswith('quest-video:') for n in result['control_names']))
        with closing(mysql_database.Session(path)) as db:
            self.assertIsNone(db.execute('SELECT quest_id FROM character_quests WHERE quest_id=804').fetchone())
