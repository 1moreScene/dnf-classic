"""独立读取打包字体的 cmap 与单色 EBDT，不调用 Rust 或系统绘字。"""
from __future__ import annotations

import math
from pathlib import Path
import struct


def outline_cache(glyph):
    """按 BA6850 的十六位覆盖写入重建字形缓存；重叠不混合，中心最后覆盖为白色。"""
    width, height = glyph['ink_width'] + 2, glyph['height'] + 2
    words = [[0] * width for _ in range(height)]
    source = [(x, y) for y, row in enumerate(glyph['mask']) for x in range(glyph['ink_width'])
              if row[glyph['ink_left'] + x]]
    # BA6871..BA689C 只保留各通道高四位；C8000000 写成 C000。
    for dx, dy, word in [(dx, dy, 0xC000) for dy in range(3) for dx in range(3)
                          if (dx, dy) != (1, 1)] + [(1, 1, 0xFFFF)]:
        for x, y in source:
            words[y + dy][x + dx] = word
    return words


class BitmapFont:
    """限定到登记素材使用的 SFNT、cmap4、EBLC1/2/3 和 EBDT1/2/5 格式。"""

    def __init__(self, path: Path, face=0, size=12):
        """解析集合中的字体目录和独立行高度量。"""
        self.raw = path.read_bytes()
        self.size = size
        start = struct.unpack_from('>I', self.raw, 12 + face * 4)[0] if self.raw[:4] == b'ttcf' else 0
        count = struct.unpack_from('>H', self.raw, start + 4)[0]
        self.tables = {struct.unpack_from('>4s', self.raw, start + 12 + i * 16)[0]:
                       struct.unpack_from('>II', self.raw, start + 20 + i * 16) for i in range(count)}
        units = self.u16(self.tables[b'head'][0] + 18)
        ascent, descent = struct.unpack_from('>hh', self.raw, self.tables[b'hhea'][0] + 4)
        self.height = math.ceil((ascent + abs(descent)) * size / units)
        self.baseline = math.floor(ascent * size / units + 0.5)

    def u16(self, at):
        """独立读取大端无符号短整数。"""
        return struct.unpack_from('>H', self.raw, at)[0]

    def u32(self, at):
        """独立读取大端无符号整数。"""
        return struct.unpack_from('>I', self.raw, at)[0]

    def glyph_id(self, char):
        """按 Windows Unicode BMP cmap 分段映射字符，缺字返回零。"""
        cmap = self.tables[b'cmap'][0]
        for i in range(self.u16(cmap + 2)):
            platform, encoding, relative = struct.unpack_from('>HHI', self.raw, cmap + 4 + i * 8)
            at = cmap + relative
            if platform != 3 or encoding != 1 or self.u16(at) != 4:
                continue
            count = self.u16(at + 6) // 2
            ends, starts = at + 14, at + 16 + count * 2
            deltas, offsets = starts + count * 2, starts + count * 4
            code = ord(char)
            for segment in range(count):
                first, last = self.u16(starts + segment * 2), self.u16(ends + segment * 2)
                if not first <= code <= last:
                    continue
                delta = struct.unpack_from('>h', self.raw, deltas + segment * 2)[0]
                relative = self.u16(offsets + segment * 2)
                if not relative:
                    return (code + delta) & 65535
                glyph = self.u16(offsets + segment * 2 + relative + (code - first) * 2)
                return ((glyph + delta) & 65535) if glyph else 0
        return 0

    def glyph(self, char):
        """逐位解开原始单色字形；保留位图缓存格与实际墨迹边界的区别。"""
        glyph = self.glyph_id(char)
        if glyph == 0:
            raise ValueError(f'missing source glyph: {char}')
        loc, data = self.tables[b'EBLC'][0], self.tables[b'EBDT'][0]
        for i in range(self.u32(loc + 4)):
            strike = loc + 8 + 48 * i
            if self.raw[strike + 45] != self.size:
                continue
            assert self.raw[strike + 46] == 1
            array = loc + self.u32(strike)
            for j in range(self.u32(strike + 8)):
                first, last, offset = struct.unpack_from('>HHI', self.raw, array + j * 8)
                if not first <= glyph <= last:
                    continue
                at = array + offset
                index_format, image_format, image_offset = struct.unpack_from('>HHI', self.raw, at)
                if (index_format, image_format) == (2, 5):
                    # SimSun 的等宽汉字在索引表共享度量，字形正文只有定长点阵。
                    height, width, left, top, advance = struct.unpack_from('>BBbbB', self.raw, at + 12)
                    bitmap = data + image_offset + self.u32(at + 8) * (glyph - first)
                else:
                    assert index_format in (1, 3) and image_format in (1, 2), (char, index_format, image_format)
                    relative = (self.u32(at + 8 + (glyph - first) * 4) if index_format == 1
                                else self.u16(at + 8 + (glyph - first) * 2))
                    at = data + image_offset + relative
                    height, width, left, top, advance = struct.unpack_from('>BBbbB', self.raw, at)
                    bitmap = at + 5
                stride = ((width + 7) // 8) * 8 if image_format == 1 else width
                mask = [[(self.raw[bitmap + (y * stride + x) // 8] >> (7 - (y * stride + x) % 8)) & 1
                         for x in range(width)] for y in range(height)]
                ink = [x for row in mask for x, value in enumerate(row) if value]
                return dict(width=width, height=height, top=top, left=left, advance=advance,
                            mask=mask, ink_left=min(ink) if ink else 0,
                            ink_width=max(ink) - min(ink) + 1 if ink else 0)
        raise ValueError(f'exact bitmap missing: {char}')
