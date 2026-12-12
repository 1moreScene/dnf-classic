"""固化已实现公共消费者的原指令、常量、类名日志及 CRT 精度初始化链。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tempfile
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES = [
    (0x4EE09B, 0x4EE1CB), (0x7A8050, 0x7A8085),
    (0x4E9116, 0x4E91ED), (0x7A7EC0, 0x7A7F25), (0x72B830, 0x72B840),
    (0x78FF63, 0x790063), (0x7878B2, 0x787967), (0x792D98, 0x792DDA),
    (0x79D05A, 0x79D2AE),
    (0x792EE0, 0x792F31), (0x793E33, 0x793ECE), (0x79D00F, 0x79D05A),
    (0x77EDB0, 0x77EE60), (0x4BDB60, 0x4BDC20),
    (0x4E5380, 0x4E53AB),
    (0x4B1170, 0x4B1250), (0x4B1CC0, 0x4B2110), (0x4B2110, 0x4B2250),
    (0x4B3B20, 0x4B3BE0), (0x4B761E, 0x4B7730),
    (0x5225C0, 0x5226A0), (0x5237C0, 0x523840),
    (0x438A80, 0x438B00), (0x43E410, 0x43E440), (0x449F70, 0x44A0D0),
    (0x4903C0, 0x4908B0), (0x49129D, 0x4912D6), (0x491890, 0x491A40),
    (0x4C8BB0, 0x4C8BF0), (0x4FA010, 0x4FA2E0),
    (0x4E8140, 0x4E84FC),
    (0x4CA1AF, 0x4CA25F), (0x4E9053, 0x4E9116),
    (0x4C8C80, 0x4C8DD1), (0x4DB450, 0x4DB4F0),
    (0x4C9260, 0x4C9380), (0x4CB2BE, 0x4CB354),
    (0x4EDBF1, 0x4EE09B), (0x4E0EA0, 0x4E0F00),
    (0x4CCC8B, 0x4CD007), (0x4CD1E0, 0x4CD2D0),
    (0x4CB393, 0x4CB3CB), (0x4F1CE6, 0x4F1D6B),
    (0x4FC5B0, 0x4FD180), (0x520B50, 0x521020),
    (0x784232, 0x7842ED), (0x77EA80, 0x77EAE5), (0x781950, 0x7819AC),
    (0x8EE930, 0x8EE9C6), (0x92AD50, 0x92ADC0),
    (0x43B330, 0x43BBA6), (0x8A19D0, 0x8A2C7F), (0x477040, 0x4770A7),
    (0x92B8A0, 0x92B900), (0x92AF70, 0x92AF9A),
    (0x9366A0, 0x93678E), (0x936790, 0x9368CB), (0x936960, 0x936AEB),
    (0x937160, 0x9372F7), (0x937300, 0x937346), (0x937390, 0x9373F0),
    (0x459A50, 0x459D00), (0x9373F0, 0x937C61),
    (0x7A6C30, 0x7A6D23), (0x4C43D0, 0x4C44B0), (0x4C45E0, 0x4C4730),
    (0xCFB5A0, 0xCFB5CA),
    (0x44BCB0, 0x44BD28), (0x44C026, 0x44C232), (0x44D0D6, 0x44D1EC),
    (0x531C20, 0x531C67), (0x902DD0, 0x9032E4),
    (0xCF7EB0, 0xCF7ED6), (0x4F2FD0, 0x4F3020),
    (0xCF7F60, 0xCF7F8A), (0xCF6BB0, 0xCF6BDA),
    (0x4FEC00, 0x4FED43), (0x4FC030, 0x4FC0AC), (0x43E6F0, 0x43E743),
    (0x4FD250, 0x4FD290), (0x578520, 0x578590),
    (0x4FED50, 0x4FEF54), (0x4FB700, 0x4FB800),
    (0x4FF2C0, 0x4FF340), (0x4DB170, 0x4DB177), (0x7A7E30, 0x7A7E33),
    (0x4BEC30, 0x4BED77), (0x4BF320, 0x4BF3F0),
    (0x4EE9E0, 0x4EF195), (0x4F3340, 0x4F3420), (0x403EC0, 0x403EE5),
    (0x91DC7C, 0x91DCEF), (0x91E19D, 0x91E381),
    (0x564EAB, 0x564F05), (0x565058, 0x56507F),
    (0x4F6290, 0x4F6D0F),
    (0x521A60, 0x521ACF), (0x522130, 0x522217), (0x522C00, 0x522C80),
    (0x4C8DE0, 0x4C9380), (0x7A7DD0, 0x7A7DF0),
    (0x4DAFB0, 0x4DB0B0), (0x4CC101, 0x4CC19B),
    (0x4CA0D0, 0x4CBD38), (0x4C9380, 0x4C93E0), (0x522B60, 0x522C00),
    (0x561800, 0x5619D0), (0x5619D0, 0x561AB0),
    (0x5650D4, 0x565310), (0x5653BB, 0x5654F5), (0xB472E0, 0xB47326),
    (0x4DC850, 0x4DCACC), (0x4DAB60, 0x4DABA3),
    (0x77D0D0, 0x77D3B8), (0x782170, 0x782863), (0x56ABE0, 0x56ACA0),
    (0x4DE8E0, 0x4DE94C), (0x4F26A0, 0x4F27C0),
    (0x56B2E0, 0x56B710), (0x56B9A0, 0x56BA00), (0x56BA50, 0x56BADE),
    (0x561F10, 0x561F90), (0x4DB550, 0x4DB5C0),
    (0x4E88D0, 0x4E9A90), (0x4E5623, 0x4E5642), (0x78423D, 0x784560),
    (0x561DE0, 0x561F10),
    (0x58D710, 0x58D740),
    (0x92B830, 0x92B8A0), (0x4F8B90, 0x4F8D10), (0x4F9880, 0x4F98F0),
    (0x4FAF50, 0x4FB390), (0x4FF160, 0x4FF1A0), (0x4FF260, 0x4FF2C0),
    (0x43E3C0, 0x43E3D0), (0x43E500, 0x43E540),
    (0x455860, 0x4559C0), (0x4559C0, 0x455A80), (0x455B30, 0x455C00),
    (0x4E1A00, 0x4E211F), (0x46F2F0, 0x46F380), (0x4BD0E0, 0x4BD1EE),
    (0x43E3D0, 0x43E3D8), (0x44D1EC, 0x44D35D), (0xCF7D10, 0xCF7EB0),
    (0x7A68D0, 0x7A6928), (0x4BB450, 0x4BB480),
    (0x4EA990, 0x4EAB40), (0x4F1780, 0x4F1A30), (0x4F1A30, 0x4F1CC0), (0x4CC235, 0x4CC4C2),
    (0xAD6440, 0xAD68B0), (0xAD8630, 0xAD8790),
    (0xADA280, 0xADA3E2), (0xADA970, 0xADABD7),
    (0xAD5C10, 0xAD5CA0), (0xAD6F00, 0xAD6FA0), (0xAD9BC0, 0xAD9D90),
    (0xADABE0, 0xADAFF3), (0xADB2A0, 0xADB2F0), (0xADE170, 0xADE260),
    (0xBC3B90, 0xBC3F90), (0x4106C0, 0x410790),
    (0xB46560, 0xB47940), (0xC5AC90, 0xC5ACB0),
    (0xBCE7B0, 0xBCE890), (0xBCE900, 0xBCEE1C), (0xBCEE80, 0xBCEEE0),
    (0x44A430, 0x44A490), (0x5613A0, 0x5614A0),
    (0x562220, 0x562760), (0x5631F0, 0x563840), (0xBC7400, 0xBC7430),
    (0x91E014, 0x91E080),
    (0xC5C294, 0xC5C320), (0xC5C363, 0xC5C383), (0xC6057A, 0xC60582), (0xC65614, 0xC65626),
]


def wide(raw, offset, address):
    """读取已定位的原 UTF-16 日志，不由 RTTI 基类名称推断当前消费者的类名。"""
    at = offset(address)
    end = at
    while raw[end:end + 2] != b'\0\0':
        end += 2
    return raw[at:end].decode('utf-16le')


def produce(destination):
    """绑定固定 EXE 哈希并输出可独立重建的实际指令与精度、单位常量。"""
    source = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(source)
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('EXE version differs')
    export(source, RANGES, destination)
    data = json.loads(destination.read_text(encoding='utf-8'))
    data['constants'] = {hex(address): dict(bytes=raw[offset(address):offset(address) + size].hex(), value=struct.unpack_from(fmt, raw, offset(address))[0])
                         for address, size, fmt in [(0xD161C0, 4, '<f'), (0xD0A438, 8, '<d'), (0xDE3D58, 4, '<f'),
                                                    (0xD26320, 4, '<f'), (0xD26324, 4, '<f'), (0xD26328, 4, '<f'), (0xD2632C, 4, '<f'),
                                                    (0xD292D4, 4, '<f'), (0xD292D8, 4, '<f'), (0xD292DC, 4, '<f'),
                                                    (0xD15FF4, 4, '<f'), (0xD320C8, 8, '<d'), (0xD2B214, 4, '<f'),
                                                    (0xD2429C, 4, '<f'), (0xD242A0, 4, '<f'), (0xD242A4, 4, '<f'), (0xD242A8, 4, '<f'),
                                                    (0xD200F8, 4, '<f'), (0xD1F8E0, 4, '<f'), (0xDC332C, 4, '<f'),
                                                    (0xD2DC20, 8, '<d'), (0xD20120, 8, '<d'),
                                                    (0xEA86E0, 4, '<f'), (0xEA86DC, 4, '<f'),
                                                    (0xDC5404, 4, '<f'), (0xD2CA38, 4, '<f'),
                                                    (0xD23818,4,'<f'),(0xD16E78,4,'<f'),(0xD1CAE4,4,'<f'),(0xF14264,4,'<f')]}
    data['initial_global_random_seed']=dict(address='0x10285E8',value=struct.unpack_from('<I',raw,offset(0x10285E8))[0])
    data['class_log'] = dict(address='0xEC2BD0', text=wide(raw, offset, 0xEC2BD0))
    data['command_seal_sounds'] = [dict(address=hex(address),text=wide(raw,offset,address)) for address in [0xD32094,0xD320A8]]
    data['parameter_tags'] = [dict(address=hex(address),text=wide(raw,offset,address))
                              for address in [0xD1DA58,0xD1D7CC,0xD1CF80,0xD2D8FC,0xE9C5A8,0xE8AD48,0xD1CDE8,0xD1CD88]]
    data['input_device_rtti'] = [dict(address=hex(address),text=raw[offset(address):raw.index(b'\0',offset(address))].decode('ascii'))
                                 for address in [0x107E6C0,0x107E6EC,0x107E3D4,0x107E404]]
    data['integer_tables'] = {hex(address):list(struct.unpack_from(f'<{count}i',raw,offset(address)))
                              for address,count in [(0xDEA088,24),(0xDEA0E8,6),(0xDEA120,3)]}
    data['swordman_virtual_methods'] = [dict(offset=hex(slot),entry_address=hex(0xDF1844+slot),
                                             target=hex(struct.unpack_from('<I',raw,offset(0xDF1844+slot))[0]))
                                         for slot in [0x4B0,0x4BC,0x4C0,0x4C4,0x4D4,0x5AC,0x5B0,0x5B4,0x680,0x760,0x78C,0x794,0x798]]
    data['udp_module_virtual_methods'] = [dict(offset=hex(slot),entry_address=hex(0xD1CB34+slot),
                                              target=hex(struct.unpack_from('<I',raw,offset(0xD1CB34+slot))[0]))
                                          for slot in [0x20,0x24,0x2C,0x34,0x50,0x54,0x5C,0x64]]
    data['udp_module_rtti'] = dict(vtable='0xD1CB34', complete_object_locator='0xF1FF8C',
                                   type_descriptor='0xFC5EAC',
                                   name=raw[offset(0xFC5EAC)+8:raw.index(b'\0',offset(0xFC5EAC)+8)].decode('ascii'),
                                   locator_bytes=raw[offset(0xF1FF8C):offset(0xF1FF8C)+20].hex())
    data['character_motion_bindings'] = [dict(tag=wide(raw,offset,address),job_field=hex(job_field),
                                               actor_field=hex(actor_field),getter_slot=hex(slot),
                                               getter_address=hex(struct.unpack_from('<I',raw,offset(0xDF1844+slot))[0]))
                                           for address,job_field,actor_field,slot in [
                                               (0xE967D8,0xBEC,0x1AF4,0x394),
                                               (0xE967BC,0xBF0,0x1AF8,0x38C),
                                               (0xE967A0,0xBF4,0x1AFC,0x390)]]
    data['scope'] = 'Selected original instruction ranges for implemented pure consumers. External input drivers, physics attachment lifecycle, full actor states, damage settlement and peer transport remain outside this acceptance.'
    data['precision'] = 'C6057A passes 1 into C5C363, which invokes __fpmath through 10823D8; __fpmath calls C65614, setting __controlfp(0x10000,0x30000), or 53 significant bits. Tests use x87 control word 0x027F. No running original rendering-device state was observed.'
    destination.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def project_rea(source):
    """保留原证据记录及其限制，只排除名称解析时产生的全映像符号清单；显式记录投影范围。"""
    original = source.read_bytes()
    bundle = json.loads(original)
    excluded = [record['evidence_id'] for record in bundle['records'] if record['operation'] == 'list_names']
    bundle['records'] = [record for record in bundle['records'] if record['operation'] != 'list_names']
    bundle['projection'] = dict(source_sha256=hashlib.sha256(original).hexdigest(), excluded_record_ids=excluded,
                                reason='Exclude full-image name inventory used by symbol resolution; retain native observations, pseudocode, links and provider limitations. This is an explicitly partial projection, not the original REA export.')
    destination = ROOT / 'docs/resources/evidence/character-runtime-rea.json'
    destination.write_text(json.dumps(bundle, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def main():
    """生成或独立核对证据，不启动客户端、不修改 PVF 和 NPK。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--rea-source', type=Path)
    args = parser.parse_args()
    destination = ROOT / 'docs/resources/evidence/character-runtime-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='character-runtime-evidence-') as temporary:
            candidate = Path(temporary) / destination.name
            produce(candidate)
            for suffix in ('.json', '.txt'):
                if candidate.with_suffix(suffix).read_bytes() != destination.with_suffix(suffix).read_bytes():
                    raise ValueError('character runtime original evidence differs')
    else:
        produce(destination)
    if args.rea_source:
        project_rea(args.rea_source)
    print(json.dumps(dict(ranges=len(RANGES), checked=args.check)))


if __name__ == '__main__':
    main()
