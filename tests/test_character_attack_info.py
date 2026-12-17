"""原 ATK 完整安装消费者与公共记录比较，包含缺省、重复、枚举及异常状态槽。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import unittest
from reference_attack_info_exe import OriginalAttackInfo
from reference_pvf import Archive
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_ATTACK_INFO_PROBE',ROOT/'target/town-review/debug/examples/attack_info_probe.exe'))


def f32_tree(value):
    """JSON 只承载浮点十进制，各端重新转为 f32 位模式进行比较。"""
    if isinstance(value,float):return {'f32':struct.unpack('<I',struct.pack('<f',value))[0]}
    if isinstance(value,list):return [f32_tree(item) for item in value]
    if isinstance(value,dict):return {key:f32_tree(item) for key,item in value.items()}
    return value


def source_tokens(raw, *, typed=False):
    """独立抽取已经存在的文本词元；原数值读取器的文件词法不在本安装消费者比较范围。"""
    text=raw.decode('utf-8-sig') if raw.startswith(b'\xef\xbb\xbf') else raw.decode('cp949')
    tokens = []
    pattern = (r'//[^\r\n]*|`[^`]*`|\[[^\]\r\n]*\]|'
               r'[-+]?(?:0[xX][0-9A-Fa-f]+|(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?)')
    for match in re.finditer(pattern, text):
        word = match.group()
        if word.startswith('//'):
            continue
        if word.startswith('`'):
            kind, value = 7, word[1:-1]
        elif word.startswith('['):
            kind, value = 5, word
        elif word.lower().startswith('0x'):
            kind, value = 3, int(word, 16)
            if value >= 0x80000000:
                value -= 0x100000000
        elif any(char in word for char in '.eE'):
            kind, value = 4, struct.unpack('<f', struct.pack('<f', float(word)))[0]
        else:
            kind, value = 2, int(word)
        tokens.append((kind, value) if typed else value)
    return tokens


class CharacterAttackInfoTests(unittest.TestCase):
    """原入口负责缺省值、分派、转换与容器操作，Python 只提供词元和读取实际内存。"""
    @classmethod
    def setUpClass(cls):
        """映射原 EXE、保护池及无系统堆的节点存储。"""
        cls.original=OriginalAttackInfo()
        cls.playback=OriginalAttackInfo(typed=True)

    def compare(self,scripts, *, playback=False):
        """批量运行 Rust 后，逐条调用原 8A19D0；比较实际保护字段及红黑树、参数向量。"""
        scripts=[raw.encode('ascii') if isinstance(raw,str) else raw for raw in scripts]
        original = self.playback if playback else self.original
        process=subprocess.run([str(PROBE)],input=json.dumps([dict(raw=list(raw),playback=playback) for raw in scripts]).encode(),capture_output=True,timeout=90)
        self.assertEqual(process.returncode,0,process.stderr.decode())
        output=json.loads(process.stdout);self.assertEqual(len(scripts),len(output))
        for index,(raw,actual) in enumerate(zip(scripts,output)):
            original.install(source_tokens(raw,typed=playback))
            with self.subTest(index=index,script=raw[:160]):self.assertEqual(f32_tree(actual),f32_tree(original.snapshot()))

    def test_playback_failures(self):
        """原读取器决定缺项、连续错型、额外参数和未知标签之后的安装范围。"""
        self.compare([
            '[damage] 31 12 [lift up] 47',
            '[unknown] [damage] 13',
            '[unknown] 1 [damage] 13',
            '[hit info] `[blood]` 1 2 3 [damage] 10',
            '[hit wav] `WAVE` [attack type] `[magic]` [hit wav] 0 [attack type]',
            '[hit direction] `[magic]` [attack type] 0 [damage] 15',
            '[active status] `[none]` [damage] 12 [push aside] 10',
            '[active status] `[poison]` 1 2 3 4 [active status] `[stun]` 4 5 6 [active status] `[none]`',
        ], playback=True)

    def test_playback_every_source(self):
        """播放入口与原四种读取器逐字段比较，严格诊断文件也必须参与。"""
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        self.compare([archive.read(p) for p in archive.by_path if p.endswith('.atk')], playback=True)

    def test_armor_damage_rates(self):
        """逐一覆盖 FECC90 类别、空表、重复类别和护甲组合。"""
        cases = [[i] for i in range(41)]
        cases.extend(list(v) for n in range(4) for v in itertools.product([0, 18, 19, 20], repeat=n))
        result = subprocess.run([str(PROBE), '--armor'], input=json.dumps(cases).encode(),
                                check=True, capture_output=True, timeout=10)
        self.assertEqual(json.loads(result.stdout), [self.original.armor_rates(v) for v in cases])

    def test_defaults_scalar_conversions_and_ordered_enums(self):
        """整数布尔转换、两个大小写敏感标签、单精度百分比与未知枚举保持既有值。"""
        scripts=['\n']
        for tag,value in itertools.product(('damage bonus','weapon damage apply','attack myself','attack friend','attack enemy','push aside','lift up','stuck prob increase','knuck back','bounce','ignore defense','HP drain','MP drain','ignore super armor','ignore weight','is hit number increasing'),(-1,0,2,17)):
            scripts.append(f'[{tag}] {value}')
        for tag in ('damage','critical hit','stuck','human damage rate','fort damage rate','monster damage rate','human active status rate'):
            scripts += [f'[{tag}] {value}' for value in (-0.1,0,0.17,100.1)]
        scripts += ['[weakness] 1.25 2.5','[hit wav] `TEST_HIT_LONG_SOUND`',
                    '[attack type] `[magic]` [attack type] `unknown` [damage reaction] `[down]` [damage reaction] `unknown`',
                    '[attack direction] `[hit down]` [attack direction] `[hit horizontal]` [hit direction] `[inner]` [hit direction] `unknown`']
        for blood in ('[blood]','[no blood]','unknown'):
            scripts += [f'[hit info] `[cut]` `[blood]` 1 1.5 [hit info] `unknown` `{blood}` 2 2.5']
        self.compare(scripts)

    def test_active_status_reuse_append_and_element_set(self):
        """第三条状态继续使用第二槽，原参数向量追加；未知状态与 weakness 不补造枚举。"""
        scripts=['[elemental property] `[fire element]` [elemental property] `[fire element]` [elemental property] `unknown` [elemental property] `[water element]`']
        records=['[active status] `[slow]` 10 2 300 4 5','[active status] `[poison]` 6 7 800 9',
                 '[active status] `[stun]` 10 11 1200','[active status] `[weakness]` 17 1 33',
                 '[active status] `unknown` 1 2 300','[active status] `[none]` 1 2 300']
        scripts += [' '.join(sequence) for length in (1,2,3) for sequence in itertools.product(records,repeat=length)]
        self.compare(scripts)

    def test_all_source_attack_scripts_installed_by_original(self):
        """全部来源 ATK 均经过原安装入口，不把先前 AST 扫描等同于执行缺省和赋值。"""
        archive=Archive.open(ROOT/'dnf-client/Script.pvf')
        diagnostics=json.loads((ROOT/'docs/pvf-script/evidence/atk-script-diagnostics.json').read_text(encoding='utf-8'))
        invalid={row['path'] for row in diagnostics['diagnostics']}
        self.compare([archive.read(entry['path']) for entry in archive.entries if entry['path'].endswith('.atk') and entry['path'] not in invalid])

    def test_native_case_sensitive_tag_spellings_are_not_silently_accepted(self):
        """原主分派没有识别的大小写不能借内部规范化变成有效标签。"""
        for raw in ('[Damage] 1','[hp drain] 1','[mp drain] 1'):
            process=subprocess.run([str(PROBE)],input=json.dumps([dict(raw=list(raw.encode()))]).encode(),capture_output=True,timeout=5)
            self.assertNotEqual(process.returncode,0)
