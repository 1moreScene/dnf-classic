"""原鬼剑士初始化、连段数量与输入窗口经职业接口提供给公共角色。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import struct
import subprocess
import unittest
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_action_control_exe import OriginalActionControl
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_JOB_PROBE', ROOT / 'target/town-review/debug/examples/job_probe.exe'))


class CharacterJobTests(unittest.TestCase):
    """直接执行原职业块及完整 77EA80/781950，不以 Rust 常量生成期待值。"""
    def test_swordman_constructor_and_all_combo_contexts(self):
        """三段普通攻击只有两次转换；上挑无后续转换，另两套表仍保留原武器差异。"""
        original=OriginalActionControl()
        original.reset()
        frame=0x200e000
        original.cpu.reg_write(UC_X86_REG_EBP,frame)
        original.cpu.reg_write(UC_X86_REG_ESI,original.actor)
        original.cpu.reg_write(UC_X86_REG_ESP,frame-0x400)
        original.cpu.emu_start(0x784232,0x7842ed,count=10000)
        jumps=dict(zip(('start','fall','landing'),[original.read_i(original.actor+field) for field in (0x2010,0x2014,0x2018)]))
        original.cpu.mem_write(original.code+0x2c00,b'\x8b\x81'+struct.pack('<I',0x4020)+b'\xc3')
        original.write_i(original.actor_table+0x644,original.code+0x2c00)
        cases=[dict(context=dict(attack_skill=skill,weapon_kind=weapon,alternate_combo=alternate),attack_index=index)
               for skill,weapon,alternate,index in itertools.product((-1,0,46,67,255),range(6),(False,True),range(-1,5))]
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=20)
        self.assertEqual(process.returncode,0,process.stderr.decode())
        output=json.loads(process.stdout);self.assertEqual(len(cases),len(output))
        for case,actual in zip(cases,output):
            context=case['context'];index=case['attack_index']
            original.protect(original.actor+0x333c,context['attack_skill'])
            original.write_i(original.actor+0x4020,context['weapon_kind'])
            original.cpu.mem_write(original.actor+0x3924,bytes([context['alternate_combo']]))
            count=original.call(0x77ea80,[],receiver=original.actor)
            expected=original.call(0x781950,[index],receiver=original.actor) if 0<=index<count else None
            with self.subTest(case=case):self.assertEqual(actual,dict(jump_frames=jumps,combo_accept_frame=expected))
