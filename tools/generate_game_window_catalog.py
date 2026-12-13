"""从已复核 RTTI 和工厂证据生成 Rust 类型清单与完整窗口编号文档。"""
from __future__ import annotations
import argparse
import json
from pathlib import Path
from game_window_evidence import ROOT
from exe_disasm import load_pe
from capstone import Cs, CS_ARCH_X86, CS_MODE_32
import struct
import subprocess


def display(name: str) -> str:
    """仅还原本清单中的简单 MSVC 类名和命名空间，不猜测函数符号。"""
    words = name.removeprefix('.?AV').removeprefix('.?AU').removesuffix('@@').split('@')
    return '::'.join(reversed(words))


def produce() -> dict[Path, str]:
    """保持原编号、空工厂分支、池容量和 RTTI 名称，生成物不代表业务已实现。"""
    evidence=json.loads((ROOT/'docs/resources/evidence/game-window-rtti.json').read_text(encoding='utf-8'))
    popup_names={row['name'] for row in evidence['classes'] if '.?AVIRDPopupWindow@@' in row['bases']}
    resident_names={row['name'] for row in evidence['classes'] if '.?AVIRDWindow@@' in row['bases']}
    code=['//! 自动生成的固定版本窗口类型目录；由 tools/generate_game_window_catalog.py 维护。',
          'use super::WindowTypeInfo;', 'pub const POPUP_TYPES: [WindowTypeInfo; 191] = [']
    rows=['# 固定版本游戏窗口类型清单','',
          '来源为 `game-window-rtti.json` 的 PE32 RTTI、完整对象定位器、继承表、虚函数表、构造写入和工厂跳转表。',
          f"EXE SHA-256：`{evidence['exe_sha256']}`。仅对这个文件中的静态类型集合完整，不代表每类在当前流程可达，亦不代表这些业务均已实现。",'',
          '## 常驻窗口数组','',
          '`0x009555B0` 构造，管理器 `+0x70..+0xCC` 共 24 槽。空槽或间接初始化不凭名称补齐。', '',
          '| 编号 | 原 RTTI 类 | 写入地址 |','| --- | --- | --- |']
    for item in evidence['resident_window_slots']:
        names=[x['name'] for x in (item.get('type_evidence') or {}).get('vtable_assignments',[]) if x['name'] in resident_names]
        rows.append(f"| {item['id']} | {' / '.join('`'+display(n)+'`' for n in names) or '入口未直接写入类型'} | {item.get('store_va','—')} |")
    rows.extend(['','## 弹窗工厂','',
                 '`0x00991E10` 使用 `0x009946D8` 的 191 项跳转表，容量来自 `0x00EAF280`。185 个分支有构造类型，6 个跳到空分支 `0x009946C6`。', '',
                 '| 编号 | 原 RTTI 类 | 同类活动容量 | 工厂分支 |','| --- | --- | --- | --- |'])
    for item in evidence['popup_factory']['types']:
        names=list(dict.fromkeys(x['name'] for call in item['calls'] for x in call['vtable_assignments'] if x['name'] in popup_names))
        if item['allocation_bytes'] is not None and not names:
            raise ValueError(f"unresolved allocated popup {item['id']}")
        name=display(names[-1]) if names else None
        code.append(f"    WindowTypeInfo {{ id: {item['id']}, class_name: {('Some('+json.dumps(name)+')') if name else 'None'}, capacity: {item['capacity']} }},")
        rows.append(f"| {item['id']} | {('`'+name+'`') if name else '空工厂分支'} | {item['capacity']} | {item['branch']} |")
    code.append('];')
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    engine=Cs(CS_ARCH_X86,CS_MODE_32)
    main=list(engine.disasm_lite(raw[offset(0x9555B0):offset(0x9566F0)],0x9555B0))
    sides=[]
    for item in evidence['resident_window_slots']:
        detail=item.get('type_evidence') or {}
        if not detail:
            sides.append(None);continue
        if 'constructor' in detail:
            start=int(detail['constructor'],16)
            body=list(engine.disasm_lite(raw[offset(start):offset(start)+160],start))
        else:
            body=[i for i in main if i[0]<int(item['store_va'],16)]
        at=next((i for i in range(len(body)-1,-1,-1) if body[i][2:] == ('call','0x959f60')),None)
        if at is None:raise ValueError(f"resident side constructor missing: {item['id']}")
        pushes=[(i,v[3]) for i,v in enumerate(body[:at]) if v[2]=='push']
        index,operand=pushes[-2]
        if operand in ['0','1']:
            side=int(operand)
        elif any(v[2:] == ('xor',f'{operand}, {operand}') for v in body[max(0,index-5):index]):
            side=0
        else:raise ValueError(f"unresolved resident side {item['id']}: {operand}")
        sides.append(side)
    code.append('pub const RESIDENT_SIDES: [Option<usize>; 24] = ['+', '.join('None' if i is None else f'Some({i})' for i in sides)+'];')
    instructions=list(engine.disasm_lite(raw[offset(0xA07430):offset(0xA095F7)],0xA07430))
    labels=[]
    for index,(_,_,mnemonic,operands) in enumerate(instructions):
        if mnemonic=='call' and operands=='0xb2eb90':
            previous=next((item for item in reversed(instructions[max(0,index-6):index])
                           if item[2]=='push' and item[3].startswith('0x')),None)
            if previous is None:raise ValueError('attribute label has no immediate string ID')
            labels.append(int(previous[3],16))
    if len(labels)!=30:raise ValueError('attribute consumer label count differs')
    code.append('pub const PERSONAL_ATTRIBUTE_STRINGS: [i32; 30] = '+str(labels)+';')
    descriptions=[]
    for address in struct.unpack_from('<30I',raw,offset(0xA05ED4)):
        target=list(engine.disasm_lite(raw[offset(address):offset(address)+5],address))
        if len(target)!=1 or target[0][2]!='mov' or not target[0][3].startswith('eax, 0x'):
            raise ValueError('attribute description switch differs')
        descriptions.append(int(target[0][3].split(', ')[1],16))
    code.append('pub const PERSONAL_ATTRIBUTE_DESCRIPTIONS: [i32; 30] = '+str(descriptions)+';')
    for name,address,count in [('PERSONAL_ATTRIBUTE_Y',0xEB7168,8),('PERSONAL_ATTRIBUTE_X',0xEB7188,2),
                               ('PERSONAL_EQUIPMENT_X',0xEB7010,23),('PERSONAL_EQUIPMENT_Y',0xEB7070,23),
                               ('INVENTORY_EQUIPMENT_X',0xEAE990,10),('INVENTORY_EQUIPMENT_Y',0xEAE9B8,10)]:
        values=list(struct.unpack_from('<'+str(count)+'i',raw,offset(address)))
        code.append(f'pub const {name}: [i32; {count}] = {values};')
    rows.extend(['','## 其余命名候选','',
                 '完整 RTTI 附表还记录名称含 Window/Interface/Menu/Frame 的候选。Botan 等第三方类型不因名字含 Window 被归为游戏窗口；无 RTTI 的非多态对象不能由本扫描证明不存在。', '',
                 '当前运行客户端的 M 键窗口已通过截图与类型池 27 的虚表对应，类名为 `CNRDNewMyInfoPopUpWindow`；常驻槽 6 的 `CNRDStatusWindow` 作为保留类型记录，不代替当前个人信息窗口。'])
    formatted=subprocess.run(['rustfmt','--edition','2024','--emit','stdout'],input='\n'.join(code)+'\n',text=True,encoding='utf-8',capture_output=True,check=True).stdout
    return {ROOT/'crates/client/src/game_ui/catalog.rs':formatted,
            ROOT/'docs/resources/game-window-types.md':'\n'.join(rows)+'\n'}


def main() -> None:
    """生成可审阅目录，检查模式只逐字节核对，不改写运行时状态。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    for path,body in produce().items():
        if args.check:
            if path.read_text(encoding='utf-8')!=body:raise ValueError(f'generated catalog differs: {path}')
        else:path.parent.mkdir(parents=True,exist_ok=True);path.write_text(body,encoding='utf-8')
    print(json.dumps(dict(checked=args.check)))


if __name__=='__main__':main()
