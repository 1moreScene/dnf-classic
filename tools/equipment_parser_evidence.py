"""只读重建普通装备直接属性读取的原指令证据，复用同版本的装备消费证据。"""
import argparse
import hashlib
import json
import struct
import sys

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_equipment_parser_exe import FIELDS
from reference_pvf import Archive

OUTPUT = ROOT / 'docs/pvf-script/evidence/equipment-parser-exe.json'
METADATA = {
    '[weight]': (0x8DB801, 'integer'), '[price]': (0x8DC137, 'integer'),
    '[value]': (0x8DC15D, 'integer'), '[repair price]': (0x8DC183, 'integer'),
    '[finish point price]': (0x8DC1A9, 'integer'), '[cool time]': (0x8DBAB6, 'integer'),
    '[required skill]': (0x8DBA90, 'integer'), '[creation rate]': (0x8DB7B5, 'integer'),
    '[cash]': (0x8DC1CF, 'integer'), '[medal]': (0x8DC1F5, 'integer'),
    '[expiration date]': (0x8DBDD0, 'integer'), '[usable period]': (0x8DBD9B, 'integer'),
    '[attach type]': (0x8DB71C, 'string'), '[move wav]': (0x8DD932, 'string'),
    '[field image]': (0x8DB8AC, 'icon'), '[icon mark]': (0x8DDDC3, 'icon'),
    '[extra icon]': (0x8DB862, 'icon'),
}


def evidence():
    """逐分支保存原字节摘要、参数读取入口、字段偏移和静态指令；不宣称完整运行时验证。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('原 EXE 版本变化')
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    records = {}
    for tag, (start, target, reader, count) in FIELDS.items():
        instructions = []
        for address, size, mnemonic, operands in engine.disasm_lite(raw[offset(start):offset(start + 512)], start):
            instructions.append(dict(va=hex(address), mnemonic=mnemonic, operands=operands))
            if mnemonic == 'jmp' and operands == '0x8d800d':
                end = address + size
                break
        else:
            raise ValueError(f'原分支没有到达公共出口：{tag}')
        pushed = next(int(row['operands'], 16) for row in instructions
                      if row['mnemonic'] == 'push' and row['operands'].startswith('0x'))
        at, value = offset(pushed), bytearray()
        while raw[at + len(value):at + len(value) + 2] != b'\0\0':
            value += raw[at + len(value):at + len(value) + 2]
        spelling = value.decode('utf-16le')
        if spelling.lower() != tag:
            raise ValueError(f'原标签与分支不匹配：{tag} / {spelling}')
        calls = [int(row['operands'], 16) for row in instructions
                 if row['mnemonic'] == 'call' and row['operands'].startswith('0x')]
        if calls.count(reader) != count:
            raise ValueError(f'参数读取次数不匹配：{tag}')
        records[tag] = dict(spelling=spelling, start=hex(start), end=hex(end),
                            sha256=hashlib.sha256(raw[offset(start):offset(end)]).hexdigest(),
                            object_offset=hex(target), reader=hex(reader), count=count,
                            instructions=instructions)
    pvf = ROOT / 'dnf-client/Script.pvf'
    archive = Archive.open(pvf)
    path = 'equipment/character/swordman/weapon/ssword/sswd_sajinchamsa.equ'
    helper_start, helper_end = 0x899E60, 0x899EA4
    helper = dict(start=hex(helper_start), end=hex(helper_end),
                  sha256=hashlib.sha256(raw[offset(helper_start):offset(helper_end)]).hexdigest(),
                  instructions=[dict(va=hex(a), mnemonic=m, operands=v) for a, _, m, v in engine.disasm_lite(
                      raw[offset(helper_start):offset(helper_end)], helper_start)],
                  constants={hex(a): struct.unpack_from('<d', raw, offset(a))[0]
                             for a in (0xD1BD18, 0xD20120, 0xD431F8)})
    metadata = {}
    for tag, (start, kind) in METADATA.items():
        # 只保存定位附近的声明读取证据；不把后续标签的分支当成本标签的运行时。
        end = start + 170
        instructions = [dict(va=hex(a), mnemonic=m, operands=v) for a, _, m, v in engine.disasm_lite(
            raw[offset(start):offset(end)], start)]
        first = instructions[0]
        if first['mnemonic'] != 'push' or not first['operands'].startswith('0x'):
            raise ValueError(f'元数据入口未从原标签开始：{tag}')
        pointer = offset(int(first['operands'], 16))
        spelling = raw[pointer:pointer + len(tag) * 2].decode('utf-16le')
        if spelling.lower() != tag:
            raise ValueError(f'元数据原标签不匹配：{tag}')
        metadata[tag] = dict(start=hex(start), end=hex(end), kind=kind,
                             sha256=hashlib.sha256(raw[offset(start):offset(end)]).hexdigest(),
                             instructions=instructions)
    return dict(exe_sha256=EXE_HASH, image_base=hex(base), pvf_sha256=hashlib.sha256(pvf.read_bytes()).hexdigest(),
                rounded_float=helper,
                metadata=metadata,
                fields=records, conditional_skill_example=dict(path=path, sha256=hashlib.sha256(archive.read(path)).hexdigest(),
                    scope='then 内使用无方括号职业名的单条 skill levelup；仅保留，不作为常驻技能等级解析或执行'),
                shared_reader='0x8dc296 -> 0x8d3360; STK enchant 复用见 items/evidence.json',
                reused_evidence=['docs/pvf-script/evidence/equipment-stats-exe.json',
                                 'docs/pvf-script/evidence/equipment-exe.json',
                                 'docs/pvf-script/items/evidence.json'],
                scope='静态分支及隔离原对象写入；标签匹配、输入数值词法器为夹具。未动态运行完整原客户端解析器、条件调度或联机交易。')


def main():
    """只写本轮证据，check 模式逐字节复核固定版本结果。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    content = json.dumps(evidence(), ensure_ascii=False, indent=2) + '\n'
    if args.check:
        if OUTPUT.read_text(encoding='utf8') != content:
            raise SystemExit('装备解析证据需要重建')
    else:
        OUTPUT.write_text(content, encoding='utf8', newline='\n')


if __name__ == '__main__':
    main()
