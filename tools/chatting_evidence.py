"""从固定客户端重建 CNRDChatting 的静态指令、类别跳表、配置键和资源证据。"""
import hashlib
import json
import struct

from exe_disasm import ROOT, export, load_pe
from npk_img_probe import EXE_HASH, filename_key, read_index
from version_manifest import load_sources

RANGES = [
    (0x40E274, 0x40E28E), (0x4263BC, 0x426439), (0x426554, 0x42658C),
    (0x427114, 0x4272F2), (0x441A70, 0x441AA3), (0x9517F0, 0x951966),
    (0x951AEC, 0x951BB0), (0x95CF3B, 0x95CF51), (0xA58F20, 0xA58F34),
    (0xA59100, 0xA59156), (0xA592B0, 0xA5933E), (0xA5A9B0, 0xA5AC74),
    (0xA5B770, 0xA5B875), (0xA5B8F0, 0xA5BCE2), (0xA5BD20, 0xA5C11A),
    (0xA5C7B0, 0xA5CA48), (0xA5D4F0, 0xA5D520), (0xA62A60, 0xA62E70),
    (0xA66CC0, 0xA66DEE), (0xA66E90, 0xA67196), (0xA674F0, 0xA677BD),
    (0xA67DF0, 0xA68046), (0xA682C0, 0xA68432), (0xA68E10, 0xA69187),
    (0xA691A0, 0xA69DFD), (0xA69E00, 0xA69F55), (0xA6A28C, 0xA6A2E1),
    # 组队本地系统消息，区分普通类别 22、被请出本人的弹窗与聊天回显。
    (0x425C5E, 0x425CB3), (0x4264F5, 0x42652C), (0x4266A0, 0x42673E),
    (0x42683B, 0x426901), (0x426C24, 0x426D1E), (0x571318, 0x571367),
    (0xB20C9C, 0xB20D1A),
    # 保护时钟、正文比较、场景分派、角色对象及普通气泡的排版、更新与绘制。
    (0xBC3B90, 0xBC3CA0), (0x4106C0, 0x410745), (0xC5BBED, 0xC5BC20),
    (0xA62850, 0xA62A2F), (0x4086E0, 0x4086E7), (0x4404E8, 0x440606),
    (0x4A5CA0, 0x4A5CB7), (0x4A6E70, 0x4A72F4), (0x4A7760, 0x4A77CC),
    (0x4A8B71, 0x4A8B99), (0x4A90B0, 0x4A910B), (0x4B2600, 0x4B26AE),
    (0x4B41EE, 0x4B420A), (0x4B65A0, 0x4B65E3), (0x4C057C, 0x4C0586),
    (0x539370, 0x539429), (0x539430, 0x53971D), (0x539720, 0x539853),
    (0x539860, 0x539972), (0x539980, 0x5399B6), (0x5399C0, 0x539A67),
    (0x539A70, 0x539D7B), (0x539E00, 0x539E69), (0xC5CF80, 0xC5D09C),
    # 发言控件、提交与发包、菜单命中、频道切换、字体分行和 CNEdit 初始化。
    (0x985320, 0x9853DC), (0xA58DD0, 0xA58F02), (0xA593A0, 0xA594BA),
    (0xA5A6B0, 0xA5A9AA), (0xA5CAE0, 0xA5D100), (0xA62E80, 0xA6382D),
    (0xA63830, 0xA644EC), (0xA66E00, 0xA66E4B), (0xA671A0, 0xA671F7),
    (0xA677C0, 0xA67DCD), (0xA68050, 0xA68297), (0xA6A1C0, 0xA6A3EF),
    (0xBA2730, 0xBA27B5), (0xBA7770, 0xBA7819), (0xBCA8F0, 0xBCAAB4),
    # A63B6C 直接调用 A5D170。后两组调试指令单列，不能由字符串认定入口可达。
    (0x401AD0, 0x401C70), (0x40E870, 0x40E88E), (0xA5C130, 0xA5C7A8),
    # 两处地图出生点复位、CNRDItemObject 的类型检查和物品触发概率覆盖。
    (0x4DE7C0, 0x4DE8DA), (0x4E3C90, 0x4E3E06), (0x4640DE, 0x464377),
    (0xA5D170, 0xA5D34F), (0xA5D530, 0xA6284A), (0xA64500, 0xA65B50),
    (0xB2C5A0, 0xB2C610), (0xB2DAB0, 0xB2DB06), (0xB2DD30, 0xB2DDB6),
    (0xB3E4A0, 0xB3E533), (0xB3E570, 0xB3E5FF), (0xBC1FD0, 0xBC240A),
    (0xBC25E0, 0xBC26E0), (0xBC2930, 0xBC2A90), (0xBC2E60, 0xBC2EB6),
]


def main():
    """限定同版本 EXE，逐项比对已挂载的 IMG 正文和来源，并留存可重读反汇编。"""
    exe = ROOT / "raw-exe/DNF.exe"
    raw, _, _, offset = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH

    def word(va):
        """按固定映像的虚拟地址读取小端指针。"""
        return struct.unpack_from("<I", raw, offset(va))[0]

    def string(va):
        """只解码以零结尾的宽字符串。"""
        return raw[offset(va):offset(va)+128].decode("utf-16le").split("\0")[0]

    def targets(base, selector, count):
        """按原字节选择表和地址表解析各类别的实际跳转落点。"""
        return [hex(word(base + raw[offset(selector + i)] * 4)) for i in range(count)]

    key = filename_key(exe)
    path = string(0xEBBFE0)

    def verify_image(image, stem):
        """原包与当前挂载包按 IMG 正文字节核对，不提取或改写素材。"""
        hashes = {}
        for root, name in [(load_sources()["client"], stem + ".NPK"),
                           (ROOT / "dnf-client", "ui_" + stem + ".npk")]:
            pack = root / "ImagePacks2" / name
            with pack.open("rb") as stream:
                entries = read_index(stream, pack.stat().st_size, key)
                entry, = [e for e in entries if e["path"].lower() == image.lower()]
                stream.seek(entry["offset"])
                hashes[name] = hashlib.sha256(stream.read(entry["bytes"])).hexdigest()
        assert len(set(hashes.values())) == 1
        return hashes

    hashes = verify_image("sprite/" + path, "sprite_interface_chatting")
    popup = string(word(0x4405F7))
    folder = ROOT / "artifacts/chat"
    export(exe, RANGES, folder / "chatting-exe.json")
    tables = dict(img=path, img_sha256=hashes, section=string(0xECC86C),
                  command_prefix=string(0xEBC438), command_separator=string(0xD180D0),
                  balloon_getter=hex(word(0xD0A8C4 + 0x50)),
                  balloon_popup=popup, balloon_popup_sha256=verify_image(popup, "sprite_interface1"),
                  balloon_special=string(0xD2EA6C),
                  balloon_column_factor=struct.unpack_from("<f", raw, offset(0xD2EB04))[0],
                  walkout_targets=targets(0x43880C, 0x438818, 10),
                  key=string(word(0x1076BF0 + 23*4)),
                  input_shortcuts=[string(va) for va in range(0xEBC430, 0xEBC3D7, -8)],
                  input_menu=[hex(word(0xA671F8 + 4*i)) for i in range(4)],
                  font_wrap=hex(word(0xEE5E9C + 0x30)),
                  font_fit=hex(word(0xEE5E9C + 0x2C)),
                  category=targets(0xA5BCE4, 0xA5BD04, 16),
                  color=targets(0xA59158, 0xA59178, 32))
    (folder / "tables.json").write_text(json.dumps(tables, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()
