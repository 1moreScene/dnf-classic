"""以私有 GDI 字体和内存 DC 复核 NPC 对话框的原始字框，不安装系统字体。"""
import ctypes as c
from ctypes.wintypes import BOOL, DWORD, HANDLE, INT, LPCWSTR, LPWSTR, UINT
import hashlib
import json
from pathlib import Path
import sys


class ABC(c.Structure):
    """GetCharABCWidthsW 的三个宽度。"""
    _fields_ = [('a', INT), ('b', UINT), ('c', INT)]


def measure(path):
    """BA7BC7 按 BMP 字符查询 abcB，BA7C26 保存最大值加二后的方形缓存尺寸。"""
    def api(name, result, *args):
        """登记指针和句柄，避免在 64 位 Python 中截断。"""
        fn = getattr(c.windll.gdi32, name)
        fn.restype, fn.argtypes = result, args
        return fn

    add = api('AddFontResourceExW', INT, LPCWSTR, DWORD, HANDLE)
    remove = api('RemoveFontResourceExW', BOOL, LPCWSTR, DWORD, HANDLE)
    create = api('CreateFontW', HANDLE, *([INT] * 5 + [DWORD] * 8 + [LPCWSTR]))
    select = api('SelectObject', HANDLE, HANDLE, HANDLE)
    face = api('GetTextFaceW', INT, HANDLE, INT, LPWSTR)
    widths = api('GetCharABCWidthsW', BOOL, HANDLE, UINT, UINT, c.POINTER(ABC))
    source = str(path.resolve(strict=True))
    family = 'MSungPRC-Xbold'
    if not add(source, 0x10, None):
        raise ValueError('private font load failed')
    dc = font = previous = None
    try:
        dc = api('CreateCompatibleDC', HANDLE, HANDLE)(None)
        # 40D585、BA7A77。字符集用 DEFAULT_CHARSET，避免韩文字符集将指定的中文字体换掉。
        font = create(30, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 4, 0, family)
        previous = select(dc, font)
        name = c.create_unicode_buffer(128)
        if not previous or not face(dc, 128, name) or name.value != family:
            raise ValueError('wrong font selected')
        abc = (ABC * 65536)()
        metrics = (INT * 24)()
        if not widths(dc, 0, 65535, abc) or not api('GetTextMetricsW', BOOL, HANDLE, HANDLE)(dc, metrics):
            raise ValueError('font metrics unavailable')
        maximum = max(min(g.b, 0x26) for g in abc)
        return dict(family=family, sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                    height=metrics[0], ascent=metrics[1], descent=metrics[2], internal_leading=metrics[3],
                    max_abc_b=maximum, first_max=hex(next(i for i, g in enumerate(abc) if g.b >= maximum)))
    finally:
        if previous:
            select(dc, previous)
        if font:
            api('DeleteObject', BOOL, HANDLE)(font)
        if dc:
            api('DeleteDC', BOOL, HANDLE)(dc)
        remove(source, 0x10, None)


if __name__ == '__main__':
    print(json.dumps(measure(Path(sys.argv[1])), indent=2))
