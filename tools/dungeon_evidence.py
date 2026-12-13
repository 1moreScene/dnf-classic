"""重算 Citris-60 地下城脚本、地图与进图分派证据，绝不启动目标程序。"""
import argparse
import hashlib
import json
import re
import struct

from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH

# 左闭右开，仅覆盖调用点和数据流，不把结束地址当作函数边界。
RANGES = {
    "object_pass_type": [
        (0x90DB90, 0x90DBB8), (0x9006B9, 0x900825), (0xE9B9D8, 0xE9BAE0),
        (0x4AC7B9, 0x4AC858), (0x4A9DE0, 0x4A9E19), (0x51FC34, 0x52006E),
        (0x51F200, 0x51F34D), (0x490D00, 0x490F26), (0x4F6D30, 0x4F6F05),
        (0xDF02AC, 0xDF0540), (0x520B50, 0x520F57), (0x4BAB40, 0x4BAB51),
        (0x4BF0C0, 0x4BF1D7), (0x4F81E0, 0x4F8315), (0x51C640, 0x51C6DA),
        (0x4FBA80, 0x4FBC00), (0x4FB560, 0x4FB5A9), (0x4FC910, 0x4FC964),
        (0x4FBC00, 0x4FBC6A), (0x4F8700, 0x4F8784), (0x43E580, 0x43E640),
        (0x43E3E0, 0x43E438), (0x43ED10, 0x43ED17), (0x4905E0, 0x4908BF),
        (0x4C8A70, 0x4C8AC1), (0x4F9130, 0x4F9173)],
    "transparent_on_meet_player": [
        (0x901819, 0x901869), (0x90DD53, 0x90DD66), (0x6106B0, 0x610710),
        (0x610710, 0x61A050), (0x61A050, 0x61B000), (0x5EDFF0, 0x5EE012),
        (0x49C040, 0x49C14B), (0x4AC130, 0x4AC1DE), (0x4ADF60, 0x4ADFB7),
        (0x4AC6E0, 0x4AC73C), (0x4ACED0, 0x4ACF2C), (0x4ABD50, 0x4ABD55),
        (0x4AB760, 0x4ABA3E), (0xD4CB04, 0xD4CE64), (0x4083F0, 0x4083F7),
        (0x4A5CA0, 0x4A5CC0), (0x4A6B90, 0x4A6B97), (0x4F8790, 0x4F8A0A),
        (0xAD61F0, 0xAD6380), (0xAD79D0, 0xAD7A32), (0xAD95A4, 0xAD95B3),
        (0xAD5C70, 0xAD5D64)],
    "packet": [(0xBC8180, 0xBC82E1), (0xB3CA20, 0xB3CBB6)],
    "DGN": [(0x8AB68C, 0x8ADAD0), (0x8AE150, 0x8AE1EB), (0x495F3F, 0x496594)],
    "MAP": [(0x8EE0E0, 0x8EFCA0), (0x8EDBA0, 0x8EDFA0), (0x8EB5F0, 0x8EB730)],
    "greed": [(0xCFA640, 0xCFA834), (0x44BD48, 0x44BD9C), (0x919694, 0x9196BC)],
    "SELECT_DUNGEON": [(0xB23760, 0xB23954), (0x41229A, 0x41270B)],
    "selection_input": [(0xB26150, 0xB26399), (0xB22DF0, 0xB22E90), (0xB23520, 0xB23590),
                        (0x51BDC0, 0x51BDD6), (0xBC9A1E, 0xBC9CB6), (0xBCF705, 0xBCF7E6),
                        (0xB22660, 0xB226A5), (0xB25C9E, 0xB25DB9)],
    "cutscene": [(0x495EB0, 0x4960ED), (0x496C90, 0x496D00), (0xB22920, 0xB22A65),
                 (0xB25F45, 0xB26145), (0xB23590, 0xB23610), (0x9566D6, 0x956720),
                 (0x94FC34, 0x94FD36), (0xBC7400, 0xBC742A), (0xC5C294, 0xC5C309)],
    "DUNGEON_INFO": [(0x429CC4, 0x429EB0), (0x494280, 0x494380), (0x9F6816, 0x9F6897)],
    "START_MAP": [(0x42A34B, 0x42A941), (0x4053C0, 0x4053F2), (0x43CF80, 0x43D000),
                  (0xB22880, 0xB22A70), (0xB18730, 0xB18C44), (0xB26340, 0xB2667D),
                  (0x494520, 0x495DE1), (0x497480, 0x4974C9), (0x49C630, 0x49C707),
                  (0x491630, 0x49167F), (0x4910B0, 0x49162E), (0x48FB40, 0x48FBD0)],
    "first_room": [(0x48F520, 0x48F660), (0x48F7B0, 0x48F818), (0x48F8D0, 0x48FB40),
                   (0x4903C0, 0x4905E0), (0x4A61A0, 0x4A646A), (0x51BE50, 0x51BEA0),
                   (0x51F090, 0x51F150), (0x549870, 0x5499B0), (0x5504B0, 0x550F30),
                   (0x6223F0, 0x622930), (0x92B830, 0x92B880)],
    "loading_values": [(0x56AB50, 0x56AB90), (0x92AEF0, 0x92AF69), (0xB3D1C6, 0xB3D287),
                       (0xBD3C60, 0xBD3C90)],
    "FINISH_LOADING": [(0xB2667D, 0xB266CF), (0xB18C49, 0xB18C9B), (0x936050, 0x936602),
                       (0x42B2A3, 0x42B3B1),
                       (0xB22600, 0xB2265A), (0xB18EE0, 0xB18FD0)],
}


def evidence():
    """从真实分派表、日志、语言表和 PVF 提取可重算证据。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('EXE version differs')

    def word(va):
        """按虚拟地址读取 PE 中的小端四字节值。"""
        return struct.unpack_from('<I', raw, offset(va))[0]

    def log(va):
        """从 push 指令操作数反查 UTF-16 字面量。"""
        assert raw[offset(va)] == 0x68
        pos = offset(word(va + 1))
        return raw[pos:pos + 512].decode('utf-16le', 'replace').split('\0')[0].strip()

    def span(lo, hi):
        """核对原始范围没有跨越文件映射空洞。"""
        data = raw[offset(lo):offset(hi - 1) + 1]
        assert len(data) == hi - lo
        return dict(start=hex(lo), end=hex(hi), sha256=hashlib.sha256(data).hexdigest())

    def digest(path):
        """仅存档文件摘要，不复制源文件。"""
        return hashlib.sha256((ROOT / path).read_bytes()).hexdigest()

    language = ROOT / 'dnf-client/native/ui-numbered-zh.str'
    strings = dict(re.findall(r'^(\d+)>([^\r\n]*)', language.read_text('gbk'), re.M))
    server = 'references/Citris60-Server/src/Citris60.Server/Proto/PacketIds.cs'
    ids = re.findall(r'^\s*(SELECT_DUNGEON|DUNGEON_INFO|START_MAP|FINISH_LOADING) = (\d+),',
                     (ROOT / server).read_text('utf-8-sig'), re.M)
    reference = 'references/Citris60-Server/'
    return dict(exe_sha256=EXE_HASH, image_base=hex(base), pvf_sha256=digest('dnf-client/Script.pvf'),
                reference_sha256={p: digest(reference + p) for p in
                                  ('src/Citris60.Server/Proto/Core/CitrisCompat.cs',
                                   'tests/test_citris60_e2e.py', 'docs/CITRIS_NATIVE.md')},
                packet_ids_sha256=digest(server), packet_ids=ids,
                language_sha256=digest(language), grid=[strings[str(i)] for i in range(10000, 10016)],
                commands={i: hex(word(0x41FFF0 + raw[offset(0x4202B8+i-1)] * 4)) for i in (16, 40)},
                notifications={i: hex(word(0x438438 + 4*i)) for i in (28, 29, 30, 155, 183)},
                logs={hex(p): log(p) for p in (0x429D99, 0x42A3D9, 0x42A49A, 0x42A617, 0x42A80A)},
                ranges={name: [span(*pair) for pair in spans] for name, spans in RANGES.items()})


def main():
    """按固定格式生成记录，检查模式不修改文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    path = ROOT / 'docs/resources/evidence/dungeon-exe.json'
    value = json.dumps(evidence(), indent=2, ensure_ascii=False) + '\n'
    if parser.parse_args().check:
        if path.read_text('utf8') != value:
            raise ValueError('dungeon evidence differs')
    else:
        path.write_text(value, encoding='utf8', newline='\n')
    print(path)


if __name__ == '__main__':
    main()
