"""从 Citris-60 按窗口初始化路径选择 IMG，复核键名和 SD 来源。"""
import json
import struct
from character_resources import build
from exe_disasm import ROOT, load_pe
from ui_resources import sha, EXE_HASH, write_exact
from reference_pvf import Archive
from version_manifest import load_sources

IMAGES = {'sprite/interface/' + name + '.img' for name in (
    'globalnavigation/systemmenu', 'newwindowui/newoptionwindow',
    'option/option', 'pvp_ranksmall', 'pvp_ranksmallglow')}
SD = 'data/ui/option_extend.sd'


def key_names():
    """从指定版本 107F140 的指针表读取全部按键名称，含未使用的占位项。"""
    data, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if sha(data) != EXE_HASH:
        raise ValueError('EXE mismatch')
    names = []
    for i in range(135):
        at = offset(struct.unpack_from('<I', data, offset(0x107F140 + i * 4))[0])
        names.append(data[at:at + 256].decode('utf-16le', 'surrogatepass').split('\0')[0])
    return names


def prepare():
    """重打包仅被选中的条目，运行时继续直接读取原 PVF。"""
    root = ROOT / 'dnf-client'
    body = Archive.open(root / 'Script.pvf').read(SD)
    scripts = [dict(path=SD, bytes=len(body), sha256=sha(body))]
    report = build(load_sources()['client'], root, IMAGES, 'option-resources.json',
                   scripts, prefix='option', refresh_manifest=True)
    write_exact(root / 'native/keyboard.json',
                (json.dumps(key_names(), ensure_ascii=False, indent=2) + '\n').encode())
    print('已核对', len(report['packages']), '个按需包及按键名称表')


if __name__ == '__main__':
    prepare()
