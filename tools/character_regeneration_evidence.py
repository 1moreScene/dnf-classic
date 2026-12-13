"""固定 Citris-60 公共自动恢复、时钟、HP/MP 请求及 MP 通知的可复核证据。"""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
import tempfile
from pathlib import Path
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES = [
    (0x4bca10, 0x4bcc21), (0x4da920, 0x4da95f),
    (0x4cbfeb, 0x4cc0a0), (0x4bdb60, 0x4bdc90),
    (0x4a7890, 0x4a7960), (0x4a7960, 0x4a7c49),
    (0x408250, 0x4082ba), (0x405070, 0x405130),
    (0xbc3b90, 0xbc3f70), (0x4106c0, 0x410786),
    (0x438b60, 0x438bf0), (0x46f2f0, 0x46f361), (0x46f410, 0x46f481),
    (0x44abc0, 0x44ac70), (0xb18980, 0xb18a50), (0x43fbb0, 0x43fbd0),
    (0x4bec30, 0x4bed80), (0x4bf320, 0x4bf3e0), (0x943d2a, 0x943dc0),
]


def produce(destination):
    """逐字节导出相关原指令，记录常量精度、发送/接收边界及验证范围。"""
    source = ROOT/'raw-exe/DNF.exe'
    if hashlib.sha256(source.read_bytes()).hexdigest() != EXE_HASH:
        raise ValueError('original EXE version differs')
    export(source, RANGES, destination)
    raw, _, _, offset = load_pe(source)
    data = json.loads(destination.read_text(encoding='utf-8'))
    data['scope'] = 'Intrinsic HP/MP automatic regeneration, MP 0D codec, receive and delayed notification. Full 4DA920 -> 4BCA10 CPU comparison, original 4CC05C..4CC0A0 flush block and 943D2A..943DAD receive branch with full 4BF320; native active clocks and real Rust actor notification integration. No live original-client, online battle, scene-scaling implementation or equipment acceptance.'
    data['constants'] = [dict(va=f'0x{va:08X}', format=kind, bytes=raw[offset(va):offset(va)+struct.calcsize(kind)].hex(), value=struct.unpack_from(kind, raw, offset(va))[0])
                         for va, kind in [(0xd255fc, '<f'), (0xd255f8, '<f'), (0xd161c0, '<f'), (0xd20120, '<d'), (0xd16e78, '<f')]]
    data['fields'] = {'actor+80': 'active recovery clock; only full pause >=2 stops it',
                      'actor+1E60': 'i32 previous recovery clock sample',
                      'actor+1E70': 'f32 HP fraction', 'actor+1E68': 'f32 MP fraction',
                      'actor+1E78': 'HP pending notification clock sample', 'actor+1E80': 'MP pending notification clock sample',
                      'attributes+208/+210': 'HP integer base / f32 multiplier',
                      'attributes+218/+220': 'MP integer base / f32 multiplier'}
    data['chain'] = ['408250 -> 405070 constructs actor+80; 4A8260 -> 4A7890 starts actor+20/+50/+80 at zero',
                     '4C0570 clears previous sample and HP/MP fractions; 4BDB60 stores current actor+80 sample and clears fractions',
                     '4CBD70 +59C -> 4DA920 -> 4BCA10; PVP non-AI skips only when match clock >120000',
                     '4BCA10 reads actor+80 twice, stores second sample, then HP attribute -> f32 amount -> optional 44ABC0(actor,2) -> f32 fraction -> integer HP request',
                     'MP attributes are selected again after HP request; MP uses its own coefficient and fraction',
                     'integer fraction is consumed after request even when request is rejected, clamped or leaves HP/MP unchanged',
                     '4CBD70 flushes HP then MP when original actor+20 sample is strictly greater than pending+1000',
                     '4BEC30 writes notification 0D: u16 network, u16 object, i32 MP; 942550 case 0D reads them and calls +418(value,1)']
    previous = ['docs/resources/evidence/character-common-attributes-exe.json',
                'docs/resources/evidence/character-attributes-hp-exe.json',
                'docs/resources/evidence/character-runtime-exe.json']
    data['prior_evidence'] = [dict(path=p, sha256=hashlib.sha256((ROOT/p).read_bytes()).hexdigest()) for p in previous]
    paths = ['references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs',
             'references/Citris60-Server/src/Citris60.Server/Handlers/PartyPvp/PeerNetworkHandlers.cs']
    data['server_references'] = [dict(path=p, sha256=hashlib.sha256((ROOT/p).read_bytes()).hexdigest()) for p in paths]
    data['limitations'] = ['HP/MP request consumers are covered by retained native HP/MP tests; regeneration CPU comparisons expose requests as external boundaries.',
                           'Clock comparisons execute original BC3BF0/BC3B90/BC3DC0/BC3E40. Full 4A7960 object side effects are not executed by that clock fixture.',
                           'Active runtime supports partial hit pause. The recovery clock full-pause API is compared, but no new whole-object full-pause mechanism is inferred.',
                           'Runtime currently has no scene configuration; 44ABC0/B18980 no-scene fallback 1 is proven. PVP and configured scene scale enter through explicit owner inputs, not a new PVP/dungeon rule implementation.',
                           'MP receive comparisons execute the original case 0D from 943D2A through the +418 call. Packet reader and scene object lookup are external interfaces; the actual MP assignment is original 4BF320.',
                           'Sender body comparisons capture original typed writer calls; they do not execute NUDP framing, encryption or actual sockets.',
                           'Unregistered runtime objects cannot request HP or emit MP notifications; no synthetic scene identity is installed by regeneration.']
    data['notification_verification'] = {'sender_bodies':200, 'receiver_cases':384, 'delayed_sequences':21,
        'runtime':'actual regeneration -> MpState delayed flush -> typed MP packet -> eight-byte codec -> other actor same SkillUseState.mp; local replay and malformed/mismatched rejection',
        'object_clock':'actor+20 starts at zero on object creation; no process-absolute timestamp in pending notification state'}
    destination.write_text(json.dumps(data, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')


def main():
    """生成或复核来源证据，来源版本漂移或遗漏输出均明确失败。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    destination = ROOT/'docs/resources/evidence/character-regeneration-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)/destination.name
            produce(output)
            for suffix in ['.json', '.txt']:
                if output.with_suffix(suffix).read_bytes() != destination.with_suffix(suffix).read_bytes():
                    raise ValueError(f'regeneration evidence differs: {suffix}')
        print('character regeneration evidence matches')
    else:
        produce(destination)


if __name__ == '__main__':
    main()
