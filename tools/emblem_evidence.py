"""核对本地 Citris 60 的徽章窗口、消息正文、穿戴属性和参考服务端，仅读取原始材料。"""
import argparse
import collections
import hashlib
import json
import re
import struct
from pathlib import Path

from equipment_evidence import Archive, TOKEN_RE, decode
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH
from version_manifest import load_sources, sha256

RANGES = {
    'avatar right release': (0x968850, 0x96895D),
    'select page': (0x968520, 0x96859C),
    'register image': (0x4404E8, 0x4409B0),
    'factory': (0x99230D, 0x99237D),
    'CNRDUseEmblemWindow': (0x995840, 0x9958C9),
    'CNRDUseEmblemConfirmWindow': (0x995950, 0x9959D9),
    'popup layout': (0x990FC0, 0x99109C),
    'socket frame': (0xA29850, 0xA298BC),
    'hover and drop': (0xA29900, 0xA29B40),
    'pending slots': (0xA29B40, 0xA29CD1),
    'USE_AVATAR_EMBLEM': (0xA29CE0, 0xA29F6C),
    'overwrite': (0xA29F70, 0xA2A07C),
    'draw': (0xA2A080, 0xA2A521),
    'alpha': (0x4A2510, 0x4A2566),
    'preview': (0xA2A530, 0xA2A5ED),
    'buttons and item info': (0xA2A5F0, 0xA2A7CC),
    'copy and open': (0xA2A7D0, 0xA2AB6A),
    'return and deposit': (0xA2AB70, 0xA2AD41),
    'left button down': (0xBC9480, 0xBC94B0),
    'left button up': (0xBC94B0, 0xBC94E0),
    'item count': (0x483660, 0x48374C),
    'stack limit': (0x8D8DA3, 0x8D8DE1),
    'default stack limit': (0x8E6665, 0x8E6670),
    'count images': (0x484B91, 0x484C22),
    'number set': (0xBB6930, 0xBB69AC),
    'right aligned digits': (0xBB6F39, 0xBB7023),
    'mouse release': (0xA2AD50, 0xA2AF7C),
    'close and create': (0xA2AF80, 0xA2B1C8),
    'confirm': (0x9B40D0, 0x9B4360),
    'reply': (0x414F38, 0x415056),
    'drill use': (0x58B87D, 0x58BC8B),
    'drill press': (0x9693BD, 0x96949D),
    'drill release': (0x969C32, 0x969C94),
    'drill target': (0x952980, 0x952A0C),
    'drill grade': (0x8DB65D, 0x8DB680),
    'drill sockets': (0x45A3D0, 0x45A409),
    'drill find tool': (0x486370, 0x48641F),
    'CNRDAddAvatarSocketConfirmWindow': (0x995A60, 0x995AE2),
    'CNRDAddAvatarSocketResultWindow': (0x995B70, 0x995BF2),
    'drill confirm': (0x9A0DF0, 0x9A1466),
    'ADD_AVATAR_SOCKET': (0x9A1470, 0x9A15BC),
    'drill reply': (0x415313, 0x41547E),
    'drill result': (0x9A15C0, 0x9A18E0),
    'colors': (0x9C0C00, 0x9C0C6C),
    'socket names': (0x9C1420, 0x9C16FC),
    'avatar info': (0x9CA2CF, 0x9CA42C),
    'emblem info': (0x9CE085, 0x9CE83E),
    'avatar jewel target type': (0x8D9BC0, 0x8D9CB0),
    'socket mask': (0x8CFD70, 0x8CFE31),
    'ability': (0x46B7D0, 0x46BBED),
    'skill level': (0x4F129B, 0x4F13D0),
    'attack': (0x46B550, 0x46B7D0),
}
OUTPUT = ROOT / 'docs/pvf-script/evidence/emblem-exe.json'


def scripts():
    """按两个编号清单独立统计带孔销售行和徽章目标色，不用文件名推断颜色。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def registered(folder, marker):
        """先从归档筛选，再按同版词法区分引用字符串和外层标签。"""
        index = decode(pvf.read(f'{folder}/{folder}.lst'))[1]
        for number, path in re.findall(r'(\d+)\s+`([^`]+)`', index):
            body = pvf.read(folder + '/' + path.lower().replace('\\', '/'))
            if marker not in body.lower():
                continue
            text = decode(body)[1]
            tokens = [m.group().lower() for m in TOKEN_RE.finditer(text)
                      if m.lastgroup in ('tag', 'quoted', 'atom')]
            yield int(number), tokens

    def colors(tokens):
        """保留孔位顺序和重复次数。"""
        return ''.join(t[2].upper() for t in tokens if re.fullmatch(r'`\[[abcds] socket\]`', t))

    plans, jewels = collections.Counter(), collections.Counter()
    conditional, restore, repeated = [], [], []
    for _, tokens in registered('equipment', b' socket]'):
        if '[avatar type select]' not in tokens:
            continue
        for i, token in enumerate(tokens):
            if token == '[avatar type select]':
                end = tokens.index('[/avatar type select]', i)
                row = tokens[i+1:end]
                for j, field in enumerate(row):
                    if not field.endswith(' socket]`') or (j and row[j-1].endswith(' socket]`')):
                        continue
                    size = int(row[j-1])
                    plan = colors(row[j:j+size])
                    assert len(plan) == size
                    plans[plan] += 1
    for number, tokens in registered('stackable', b'[avatar jewel]'):
        if '`[avatar jewel]`' not in tokens:
            continue
        start = tokens.index('[avatar jewel target type]') + 1
        mask = colors(tokens[start:tokens.index('[/avatar jewel target type]', start)])
        assert mask
        if len(set(mask)) < len(mask):
            repeated.append(number)
        jewels[mask] += 1
        if '[if]' in tokens:
            conditional.append(number)
        if '[restore]' in tokens:
            restore.append(number)
    return dict(socket_rows=dict(sorted(plans.items())), target_types=dict(sorted(jewels.items())),
                repeated_target=sorted(repeated), conditional=sorted(conditional), restore=sorted(restore))


def report(server):
    """按原地址展开窗口虚表、两张孔色跳转表、214、219 读写入口和素材来源。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH

    def word(address):
        """按映像地址读取原始小端双字。"""
        return struct.unpack_from('<I', raw, offset(address))[0]

    def table(start, size):
        """保留每个槽相对字节偏移，方便从间接调用反查实际函数。"""
        return {hex(i): hex(word(start + i)) for i in range(0, size, 4)}

    def case(selector, targets, key):
        """先查字节索引，再取跳转目的地址。"""
        return word(targets + raw[offset(selector + key - 1)] * 4)

    def wide(address):
        """读取 EXE 内直接引用的宽字符串，不使用路径猜测。"""
        return raw[offset(address):offset(address)+128].decode('utf-16le', 'replace').split('\0')[0]

    branches = {}
    for mask in (1, 2, 4, 8, 16):
        frame = case(0xA298AC, 0xA29894, mask)
        text = case(0xA2AF6C, 0xA2AF54, mask)
        color = case(0x9C0C5C, 0x9C0C44, mask)
        branches[mask] = dict(frame=word(frame + 1), string=hex(word(text + 1)), color=hex(word(color + 1)))
    assert case(0x4202B8, 0x41FFF0, 214) == 0x414F38
    assert word(0xA29EBC) == 214
    assert case(0x4202B8, 0x41FFF0, 219) == 0x415313
    assert word(0x9A1513) == 219
    assert word(0xD29DFC + 0xCC) == 0x45A3D0
    assert all(word(addr + 1) == 7421 for addr in (0x9A10E0, 0x9A10F1, 0x9A1123, 0x9A1491))
    assert wide(word(0x4409A7)).lower() == 'sprite/interface/avatar_inchant.img'
    source = server / 'src/Citris60.Server'
    paths = ('Handlers/Items/AvatarCompoundHandlers.cs', 'Data/Inventory/CharacterStore.Trade.cs',
             'Rules/Items/AvatarRules.cs')
    return dict(exe=EXE_HASH, pvf=sha256(ROOT / 'dnf-client/Script.pvf'),
                language=sha256(ROOT / 'dnf-client/native/ui-numbered-zh.str'),
                reference_server={p: sha256(source / p) for p in paths},
                vtables={'0xeaf9d4': table(0xEAF9D4, 0x68), '0xeafa44': table(0xEAFA44, 0x60),
                         '0xeafaac': table(0xEAFAAC, 0x60), '0xeafb14': table(0xEAFB14, 0x60)},
                scripts=scripts(), sockets=branches, image=wide(word(0x4409A7)),
                count_images=[wide(word(a+1)) for a in (0x4405B6, 0x484BEE)],
                audio=[wide(word(a+1)) for a in (0xA2AB4D, 0xA2AEA8, 0x414FDF, 0x4153C1)],
                ranges={k: [hex(a), hex(z), hashlib.sha256(raw[offset(a):offset(z)]).hexdigest()]
                        for k, (a, z) in RANGES.items()})


def main():
    """可指定完整本地参考服务端目录，复核不依赖机器绝对路径。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--server', type=Path)
    args = parser.parse_args()
    sources = load_sources()
    server = args.server or sources['server']
    if not args.server and not (server / 'src/Citris60.Server/Handlers/Items/AvatarCompoundHandlers.cs').is_file():
        server = sources['client'].parent.parent / 'Citris60-Server'
    text = json.dumps(report(server), indent=2, ensure_ascii=False) + '\n'
    if args.check:
        if OUTPUT.read_text('utf-8') != text:
            raise ValueError('本地证据与记录不一致')
    else:
        OUTPUT.write_text(text, encoding='utf-8', newline='\n')


if __name__ == '__main__':
    main()
