"""导出同版本正式角色身份、游戏正文、NUDPCore、中继及 NAT 的可复核指令。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
from exe_disasm import ROOT,export

EXE_HASH='93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
RANGES=[(0x405010,0x405065),(0x408880,0x408920),(0x4df48b,0x4df4a7),
        (0x51f090,0x51f380),(0x51cc50,0x51cce0),(0x42ca80,0x42cad0),
        (0x92b510,0x92b5a0),(0x92b770,0x92b890),(0x93fd00,0x93ff80),
        (0x942550,0x9425ff),(0x9427e0,0x9429d4),
        (0xb3c7f0,0xb3c820),(0xb3e350,0xb3e470),(0xcfd550,0xcfd590),
        (0xcfd5f0,0xcfd610),(0xcfb8f0,0xcfb906),
        (0xbe1b80,0xbe24d0),(0xbe24d0,0xbe2680),(0xbe2980,0xbe2d00),
        (0xbe4c10,0xbe4d90),(0xbe5530,0xbe57d0),(0xbe59a0,0xbe5af0),
        (0xbdf9b0,0xbdfa80),(0xbdfb60,0xbdfda0),(0xbdfda0,0xbdfed0),
        (0xbdf010,0xbdf380),(0xbdf380,0xbdf590),(0xcfdac0,0xcfdb00),
        (0xbdee70,0xbdee93),(0x941360,0x941617),
        (0x93e5e0,0x93e7b0),(0x93e7b0,0x93e9c0),(0x93ec90,0x93f200)]
REFERENCES=['Net/ChannelCodec.cs','Net/PeerAddress.cs','Net/PeerRelayServer.cs','Net/NatProbeServer.cs',
            'Proto/PacketIds.cs','Proto/Core/RequestPackets.cs','Proto/Core/CitrisCompat.cs',
            'Handlers/Core/AccountHandlers.cs','Handlers/PartyPvp/PeerNetworkHandlers.cs','Session/PartyPvp/PartyRegistry.cs']


def digest(path):
    """摘要真实文件字节，来源缺失或漂移必须可见。"""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def select_rea(source,destination):
    """保留相关原始 REA 记录及现有依赖，不改写工具正文或消除其局限。"""
    document=json.loads(source.read_text(encoding='utf-8'));records=document['records']
    selected=set()
    for record in records:
        procedure=record.get('parameters',{}).get('procedure','')
        try:address=int(procedure,0)
        except (TypeError,ValueError):continue
        if any(start<=address<end for start,end in RANGES):selected.add(record['evidence_id'])
    indexed={record['evidence_id']:record for record in records}
    while True:
        dependencies={link for key in selected for link in indexed[key].get('evidence_links',[]) if link in indexed}
        if dependencies<=selected:break
        selected|=dependencies
    document['records']=[record for record in records if record['evidence_id'] in selected]
    missing=sorted({link for record in document['records'] for link in record.get('evidence_links',[]) if link not in selected})
    document['selection_manifest']=dict(source_sha256=digest(source),source_records=len(records),retained_records=len(selected),
        unresolved_source_links=missing,scope='Original exported records retained verbatim; unresolved links were not supplied by the source export.')
    destination.write_text(json.dumps(document,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def produce(destination):
    """只读固定 EXE，保存准确指令、版本及本地服务端和先前公共消费者证据摘要。"""
    exe=ROOT/'raw-exe/DNF.exe'
    if digest(exe)!=EXE_HASH:raise ValueError('Citris EXE version differs')
    export(exe,RANGES,destination)
    document=json.loads(destination.read_text(encoding='utf-8'))
    paths=['references/Citris60-Server/src/Citris60.Server/'+path for path in REFERENCES]
    paths+=['docs/resources/evidence/character-session-nudp-rea.json',
            'docs/resources/evidence/character-common-attributes-exe.json',
            'docs/resources/evidence/character-attributes-hp-exe.json',
            'docs/resources/evidence/character-regeneration-exe.json',
            'docs/resources/evidence/game-ui-session-exe.json']
    document['source_hashes']={path:digest(ROOT/path) for path in paths}
    document['chains']={
        'identity':'51F090 / 51CC50 register and locate (u16 type,u16 UID); 4DF48B installs type 0x111 and character UID; town virtual characters use a different type.',
        'body':'93FD00 -> B3C7F0/B3E3F0 custom CRC polynomial 0x4DB89129; protected zero seed -> 92B770/92B830 low16 0x7304; 942550 -> 92B510 decode before checksum.',
        'queues':'BDF380/BDF510 reliable length aggregation -> BE1E70 -> BE5D70 pending; BE2980 dispatch -> BE4C10 ordered receive -> BE55D0 ACK -> BE5530 remove; BDF010 -> BE24D0 -> BE59A0 strict unsigned sent+600 < now.',
        'mtu':'93E7B0 ICMP classifies local+1A4; 9415A1 min(local MTU,peer+0C) -> BDEE70 -> per-slot aggregate+80C; BDF510 caps at1024 and excludes the new u16 prefix from admission size.',
        'transport':'BDF9B0 account registration; BDFDA0 relay send header12; BE2CD0 strips12 then BE2980; 9427E0 opcode0 stage0/1/2 selects inner/outer/relay; NAT 93EC90/93EE80 uses the same UDP socket.'}
    document['limitations']=[
        'Static instructions and isolated original-machine-code probes are not an end-to-end run of the original desktop client.',
        'Native ACK queue lookups, system socket writes and several container boundaries are fixture interfaces; their stubs are explicit in tests/reference_nudp_exe.py.',
        'Full party/PVP/dungeon gameplay ownership, remote world-object creation and skill/hit settlement are not implemented by transport. PARTY9 four-seat notifications and an eight-seat owner API supply membership.',
        'NAT hosts use declared order; original random host selection is not reproduced. Non-Windows ICMP uses the observed DLL-unavailable fallback740 and has not been runtime-tested.',
        'Oversize reliable messages return an error rather than reproducing the native repeated-flush loop. No unsupported application fragmentation is invented.',
        'Relay service additionally binds data source to its authenticated account; reference source does not enforce that extra check. Equipment attribute additions are excluded.']
    destination.write_text(json.dumps(document,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """生成证据或逐字节复核已提交证据，不启动原客户端或访问互联网。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');parser.add_argument('--rea',type=Path)
    args=parser.parse_args();destination=ROOT/'docs/resources/evidence/character-session-nudp-exe.json'
    if args.rea:select_rea(args.rea,destination.with_name('character-session-nudp-rea.json'))
    if args.check:
        with tempfile.TemporaryDirectory() as temporary:
            output=Path(temporary)/destination.name;produce(output)
            for suffix in ['.json','.txt']:
                if output.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError('session evidence differs: '+suffix)
        print('character session evidence matches')
    else:produce(destination)


if __name__=='__main__':main()
