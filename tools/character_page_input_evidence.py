"""复核创建页滚动与 CNRDCharacterDeleteConfirmWindow 的固定版本输入、绘制和协议链。"""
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
    (0x9961C0, 0x996234), (0x9A30A0, 0x9A377D),
    (0x41104C, 0x41115A), (0x40FAB0, 0x40FAD0),
    (0x98FDE0, 0x98FE39), (0x990FC0, 0x9911ED),
    (0x991360, 0x991457), (0xBC3060, 0xBC30AF), (0xBC3310, 0xBC338E),
    (0xB16485, 0xB1653D), (0xB157F5, 0xB1583C),
    (0xB14394, 0xB143F9), (0xB11EC0, 0xB11F42),
    (0x423C7C, 0x423D05), (0xB12CB0, 0xB12DB0),
    (0xB13290, 0xB13358),
]


def produce(path: Path):
    """保存原始区间、RTTI、分派表与本地服务端摘要，限制结论为当前固定版本。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, base, _, offset = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    export(exe, RANGES, path)
    report = json.loads(path.read_text(encoding='utf-8'))
    assert all(i['mnemonic'] != '.byte' for r in report['ranges'] for i in r['instructions'])
    report['scope'] = '固定 Citris 本地 EXE 的静态链；Python 隔离 x86 测试另执行删除输入消费者。未运行官方客户端，不宣称全屏逐像素官方验收。'

    def word(va):
        """读取原始 PE32 指针，不按符号名猜测表项。"""
        return struct.unpack_from('<I', raw, offset(va))[0]

    def string(va):
        """从原始指针提取完整 UTF-16LE 资源字符串。"""
        start = end = offset(va)
        while raw[end:end+2] != b'\0\0':
            end += 2
        return raw[start:end].decode('utf-16le')

    assert raw[offset(0x1034058)+8:].startswith(b'.?AVCNRDCharacterDeleteConfirmWindow@@\0')
    assert word(0xEAFDE8) == 0xF3E560
    command = word(0x41FFF0 + 4 * raw[offset(0x4202B8 + 6 - 1)])
    assert command == 0x41104C
    report['window'] = dict(type=46, rtti='0x01034058', locator='0x00F3E560',
                            vtable='0x00EAFDEC', draw=hex(word(0xEAFDEC+4)),
                            update=hex(word(0xEAFDEC+8)), open=hex(word(0xEAFDEC+16)))
    report['resources'] = {hex(va): string(va) for va in (0xEB3E0C, 0xEB3E38, 0xEAC3FC)}
    report['command_6'] = dict(selector='0x004202BD', handler=hex(command),
        success_string=688, dialog_errors={19:690, 22:692, 40:693, 36:25005, 116:7550, 132:13010},
        log_errors={2:689, 21:691})
    report['confirmed'] = [
        'B14394…B143F9：删除按钮必须已有选择、页面已就绪且不在请求中；向 46 号窗口传入 B30C10 姓名与名册序号。',
        '9961C0 → 994CF0：46 号派生窗口；9A35C0 初始化独立姓名和序号，9A30A0 释放 CNEdit。',
        '9A34D0：正文宽 200，公共短确认/取消按钮；985320(10,124) 创建 CNEdit，COLORREF FFABE3FF。',
        '9A3610：保存姓名和名册序号；正文为 917、两个换行和 7620；BC3060/BC3310 登记 7621 的 FF0000FF 关键词颜色。18 列、正文行数加 6 行；98FDE0/98FE10 按 12×13 计算零号窗口主体。',
        '9A36DE…9A3737：x=鼠标x-125、y=鼠标y+31-主体高，主体限定于 640×480；9A30F0 把姓名画在正文上方十像素，Popup02 第 79 帧居中，CNEdit 内缩五像素。',
        '9A3370…9A33AC：只以完整已提交正文等于词条 7621 激活确认按钮；9A33AC…9A3497 消费 CNEdit 提交沿，不匹配时保留编辑焦点。',
        '9A3282…9A332B 和 9A33D2…9A3477：提交前重新比较名册该序号的姓名；DELETE_CHARACTER=6，写一个字节的名册序号及保存的角色姓名；关闭窗口并设置页面+13C等待标记。',
        '41104C：应答先经 40FAB0 清除等待；成功显示词条 688；错误2/21只日志，19/22/40/36/116/132各有独立原词条提示。',
        'USERINFO 子类型2 经423C7C→B12CB0释放旧名册及预览，重建服务器资料。B11EC0切换选择时关闭46号窗口；B13290退出页面时同样清除等待和对象。',
        'B16485…B1653D构造创建页公共滚动条；原 UI 控件证据继续覆盖 CNVScroll、CNVSlider 的拖动与轨道消费者。Rust 页面直接复用 Scene 的滚轮范围和按名称续接捕获。',
    ]
    sources = [
        'docs/resources/evidence/character-pages-exe.json',
        'docs/pvf-script/evidence/ui-controls-exe.json',
        'docs/pvf-script/evidence/ui-edit-skin-exe.json',
        'references/Citris60-Server/src/Citris60.Server/Handlers/Core/CharacterHandlers.cs',
        'references/Citris60-Server/src/Citris60.Server/Data/Character/CharacterStore.Delete.cs',
        'dnf-client/native/ui-numbered-zh.str',
    ]
    report['source_sha256'] = {p: hashlib.sha256((ROOT/p).read_bytes()).hexdigest() for p in sources}
    report['limitations'] = [
        '原 EXE 的完整窗口管理、中文字体光栅和平台 IME 未作官方运行时对照。',
        '参考服务端还检查公会、拍卖、邮件等资料；本次没有增加这些尚未实现的系统，也不把它们当作已完成。现有 Rust 服务的账号归属、名册映射、角色租约、姓名与数据库事务继续验证。',
    ]
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n', encoding='utf-8', newline='\n')


def main():
    """生成记录或在临时目录逐字节核对，不在检查模式覆盖既有证据。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    path = ROOT/'docs/resources/evidence/character-page-input-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as folder:
            temporary = Path(folder)/path.name
            produce(temporary)
            for suffix in ('.json', '.txt'):
                assert temporary.with_suffix(suffix).read_bytes() == path.with_suffix(suffix).read_bytes()
    else:
        produce(path)
    print(json.dumps(dict(ranges=len(RANGES), checked=args.check)))


if __name__ == '__main__':
    main()
