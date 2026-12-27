"""离屏回放按桌面 16∶9 画幅取整。游戏事件仍使用居中界面原点。"""
from pathlib import Path
import struct

HEIGHT = 480
WIDTH = (HEIGHT * 16 + 8) // 9
SIZE = WIDTH, HEIGHT
UI_WIDTH = 640
INSET = (WIDTH - UI_WIDTH) // 2


def check_frame(path, size=SIZE):
    """检查游戏截图的 PNG 签名、首个数据块和宽屏尺寸。"""
    with Path(path).open('rb') as stream:
        header = stream.read(24)
    if not header.startswith(b'\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR') or len(header) != 24:
        raise AssertionError(f'{path} 缺少 PNG 文件头')
    actual = struct.unpack_from('>II', header, 16)
    if actual != size or actual[0] * 3 <= actual[1] * 4:
        raise AssertionError(f'{path} 需要宽屏 {size}，实际为 {actual}')


def camera_x(x, span, panel=0, width=WIDTH):
    """独立换算可见画面首列的世界坐标，考虑短地图居中及固定面板占据的宽度。"""
    end = span - width
    last = span - UI_WIDTH
    if panel and last > 0:
        return (min(max(x, 0), last) * max(0, end + panel) + last // 2) // last
    if end < 0:
        return end // 2
    return min(max(x - (width - UI_WIDTH) // 2, 0), end)
