"""固化同版本角色基础属性、当前/最大 HP、重置和控制端通知的原指令证据。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tempfile
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES=[(0x7a3330,0x7a4c5e),(0x7a5180,0x7a51f0),(0x7a6d30,0x7a6de7),
    (0x4dd440,0x4de7bc),(0x4bfd60,0x4bffac),(0x4c3a30,0x4c4020),
    (0x4be060,0x4be22a),(0x4bcc30,0x4bccba),(0x4da080,0x4da134),
    (0x8fe040,0x8fe06e),(0x9120b6,0x9121aa),(0x44a0d0,0x44a17b),
    (0x7a6880,0x7a68a0),(0x7a7110,0x7a7136),(0x943bce,0x943d28),
    (0x4cf2a0,0x4cf327),(0x4ef530,0x4ef80b)]


def produce(destination):
    """独立重建来源摘要及地址范围；未执行完整客户端或声称在线战斗通过。"""
    exe=ROOT/'raw-exe/DNF.exe';raw,_,_,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:raise ValueError('EXE version differs')
    export(exe,RANGES,destination)
    data=json.loads(destination.read_text(encoding='utf-8'))
    data['scope']='Initial six-job CHR base attributes with explicit mode 3, stamina 100 and no equipment/status additions; attribute storage reset; current/maximum HP and basic-character HP assignment. Network request/receive and proportional reset are investigated boundaries, not implemented or accepted as online combat.'
    data['prior_evidence']=[dict(path=path,sha256=hashlib.sha256((ROOT/path).read_bytes()).hexdigest()) for path in ['docs/pvf-script/evidence/chr-exe.json','docs/resources/evidence/character-runtime-rea.json']]
    data['constants']={hex(address):dict(bytes=raw[offset(address):offset(address)+4].hex(),value=struct.unpack_from('<f',raw,offset(address))[0]) for address in [0xdd38a0,0xd2a1f8,0xf14264,0xd16e78,0xd20138]}
    data['vtable']=[dict(slot=hex(slot),entry=hex(0xdf1844+slot),target=hex(struct.unpack_from('<I',raw,offset(0xdf1844+slot))[0])) for slot in [0x240,0x244,0x368,0x380,0x384,0x3fc,0x400,0x40c,0x410,0x414,0x418,0x41c,0x420]]
    data['pvf_sha256']=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
    data['limitations']=['The cleaned local EXE is hash-bound; an unmodified public release identity is not asserted.','Native comparisons execute selected original functions in an isolated x86 CPU with explicit external object contexts.','Growth, awakening, equipment/status additions, stamina changes, mode-dependent HP scaling, HP regeneration, proportional mode reset, death actions, HUD and online settlement are outside the installed initial-attribute consumer.','4C3A30 native tests cover basic characters, no HP premodifier, one equipment notification observer, and mode zero. Other mode/object consumers are recorded in REA but not reconstructed by HpState.assign.']
    destination.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """生成证据或逐字节重建核对，禁止静默接受来源漂移。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence/character-attributes-hp-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as temporary:
            output=Path(temporary)/destination.name;produce(output)
            for suffix in ['.json','.txt']:
                if output.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError(f'evidence differs: {suffix}')
        print('character attributes/HP evidence matches')
    else:produce(destination)


if __name__=='__main__':main()
