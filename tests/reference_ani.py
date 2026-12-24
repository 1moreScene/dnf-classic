"""根据固定 EXE 的读取分支独立实现 ANI 二进制读取，用于全量交叉验证。"""
from __future__ import annotations

import struct

TAGS = {0: "[LOOP]", 1: "[SHADOW]", 3: "[COORD]", 7: "[IMAGE RATE]", 8: "[IMAGE ROTATE]",
        9: "[RGBA]", 10: "[INTERPOLATION]", 11: "[GRAPHIC EFFECT]", 12: "[DELAY]",
        13: "[DAMAGE TYPE]", 14: "[DAMAGE BOX]", 15: "[ATTACK BOX]", 16: "[PLAY SOUND]",
        17: "[PRELOAD]", 18: "[SPECTRUM]", 23: "[SET FLAG]", 24: "[FLIP TYPE]",
        25: "[LOOP START]", 26: "[LOOP END]", 27: "[CLIP]"}


def parse(raw: bytes, *, probe_wide_loop_end=False, image_table_only=False) -> dict:
    """逐字段检查原布局。资源收集可单读路径表。仅诊断失败样本时可独立试读四字节循环次数，默认永不回退。"""
    at = 0

    def read(fmt: str):
        """读取小端字段并推进位置，截断时保留错误偏移。"""
        nonlocal at
        size = struct.calcsize("<" + fmt)
        if at + size > len(raw):
            raise ValueError(f"truncated at {at:#x}")
        values = struct.unpack_from("<" + fmt, raw, at)
        at += size
        return values[0] if len(values) == 1 else list(values)

    def count():
        """按 EXE 的有符号短整数读取数量，并拒绝负数。"""
        value = read("h")
        if value < 0:
            raise ValueError(f"negative count at {at - 2:#x}")
        return value

    def string(sound=False):
        """保留长度前缀字符串的全部字节，严格解码仅供显示。"""
        nonlocal at
        declared = read("i")
        size = min(declared, 259) if sound else declared
        if size < 0 or at + size > len(raw):
            raise ValueError(f"invalid string length at {at - 4:#x}")
        value = raw[at:at + size]
        at += size
        try:
            text = value[:259].partition(b"\0")[0].decode("cp949")
        except UnicodeError:
            text = None
        result = dict(bytes=list(value), text=text)
        if size != declared:
            result["declared_length"] = declared
        return result

    def parameter(scope: str):
        """按参数所在区段分派载荷，未知记录立即报错。"""
        offset = at
        code = read("h")
        allowed = {"global": {0, 1, 3, 18}, "box": {14, 15},
                   "frame": {1, 7, 8, 9, 10, 11, 12, 13, 16, 17, 23, 24, 25, 26, 27}}
        if code not in allowed[scope]:
            raise ValueError(f"unsupported {scope} tag {code:#x} at {offset:#x}")
        if code in (0, 1, 10):
            kind, value = "byte", read("B")
        elif code == 26 and probe_wide_loop_end:
            kind, value = "int", read("i")
        elif code in (3, 13, 24, 26):
            kind, value = "short", read("h")
        elif code in (12, 23):
            kind, value = "int", read("i")
        elif code in (7, 8):
            kind = "float_bits"
            value = [read("I") for _ in range(2 if code == 7 else 1)]
        elif code == 9:
            kind, value = "rgba", read("4B")
        elif code == 11:
            mode = read("h")
            if mode == 6:
                raise ValueError(f"GRAPHIC EFFECT 6 rejected by baseline EXE at {offset:#x}")
            kind, value = "graphic_effect", dict(mode=mode, rgb=read("3B") if mode == 5 else None)
        elif code in (14, 15):
            kind, value = "bounds", read("6i")
        elif code == 16:
            kind, value = "string", string(sound=True)
        elif code == 18:
            kind, value = "spectrum", dict(enabled=read("B"), parameters=read("2i"), rgba=read("4B"), effect=read("h"))
        elif code == 27:
            kind, value = "clip", read("4h")
        else:
            return dict(code=code, tag=TAGS[code], offset=offset, value=dict(type="empty"))
        return dict(code=code, tag=TAGS[code], offset=offset, value=dict(type=kind, value=value))

    frame_count = count()
    paths = [string() for _ in range(count())]
    if len(paths) > 255:
        raise ValueError("too many image paths")
    if image_table_only:
        return {"image_paths": paths}
    globals_ = [parameter("global") for _ in range(count())]
    frames = []
    for _ in range(frame_count):
        offset = at
        boxes = [parameter("box") for _ in range(count())]
        image_path_index = read("h")
        if image_path_index == -1:
            image_frame = None
        elif 0 <= image_path_index < len(paths):
            image_frame = read("h")
        else:
            raise ValueError(f"invalid image path index at {at - 2:#x}")
        image_position = read("2i")
        params = [parameter("frame") for _ in range(count())]
        frames.append(dict(offset=offset, boxes=boxes, image_path_index=image_path_index,
                           image_frame=image_frame, image_position=image_position, parameters=params))
    if at != len(raw):
        raise ValueError(f"trailing {len(raw) - at} bytes at {at:#x}")
    return dict(image_paths=paths, global_parameters=globals_, frames=frames)
