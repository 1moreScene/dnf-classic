"""导出窗口分层、焦点、关闭、拖动及输入消费者的固定版本原始证据。"""
import hashlib
from exe_disasm import ROOT, export
from ui_resources import EXE_HASH


def main():
    """按完整公共函数与明确调用点导出，不以 RTTI 存在性代替运行逻辑。"""
    if hashlib.sha256((ROOT / "raw-exe/DNF.exe").read_bytes()).hexdigest()!=EXE_HASH:
        raise ValueError("EXE version mismatch")
    ranges = [
        (0x94DE10, 0x94DE82), (0x94DEE0, 0x94DF4D),
        (0x94E0E0, 0x94E175), (0x94E330, 0x94E390), (0x94E600, 0x94E6C0),
        (0x94FE50, 0x94FEF6), (0x950ED0, 0x95130E), (0x951320, 0x95182C),
        (0x953440, 0x95353A),
        (0x9558DA, 0x95590F), (0x9559D0, 0x955A44),
        (0x955FBC, 0x956023), (0x956589, 0x9565BE),
        (0x98F2D0, 0x98F32D), (0x98F470, 0x98F5C7), (0x98F750, 0x98F7D0),
        (0xA6A1C0, 0xA6A24F),
        (0xBC95B0, 0xBC9611), (0xBC9630, 0xBC9862),
        (0xBC9870, 0xBC98CA), (0xBC9960, 0xBC9C35), (0xBC9C40, 0xBC9C8F),
    ]
    export(ROOT / "raw-exe/DNF.exe", ranges, ROOT / "docs/resources/evidence/game-window-management-exe.json")


if __name__ == "__main__":
    main()
