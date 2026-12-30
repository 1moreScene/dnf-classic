//! ISO/IEC 11172-2 附录 B。按码长和同长度的连续码字区间读表，符号位另读。
use anyhow::{Result, bail, ensure};

pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> Bits<'a> {
    /// 每个起始码单独限定长度，不允许截断的切片借用下一包的位。
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, cursor: 0 }
    }

    /// MPEG 比特流按最高位在前排列，末尾补零只供窥视。
    fn peek(&self) -> u32 {
        let tail = &self.bytes[self.cursor / 8..];
        let mut word = [0; 4];
        let len = tail.len().min(4);
        word[..len].copy_from_slice(&tail[..len]);
        u32::from_be_bytes(word) << (self.cursor % 8)
    }

    /// 一次至多取 24 位。
    pub fn read(&mut self, n: u32) -> Result<i32> {
        if n == 0 {
            return Ok(0);
        }
        ensure!(
            n <= 24 && self.cursor + n as usize <= self.bytes.len() * 8,
            "MPEG 位流截断"
        );
        let value = self.peek() >> (32 - n);
        self.cursor += n as usize;
        Ok(value as i32)
    }

    /// 按码长查找区间，同长度的码字以最小值为基址。
    fn symbol(&mut self, groups: &[(u32, u32, &[u8])]) -> Result<u8> {
        let word = self.peek();
        for &(len, base, symbols) in groups {
            let i = (word >> (32 - len)).wrapping_sub(base);
            if let Some(&value) = symbols.get(i as usize) {
                self.cursor += len as usize;
                ensure!(self.cursor <= self.bytes.len() * 8, "MPEG 码字截断");
                return Ok(value);
            }
        }
        bail!("无效 MPEG 码字 {:04x}，位 {}", word >> 16, self.cursor)
    }

    /// 切片尾到下一起始码之间只有对齐零位。
    pub fn end(&self) -> bool {
        self.peek() == 0
            && self.bytes[self.cursor / 8 + usize::from(self.cursor % 8 != 0)..]
                .iter()
                .all(|&b| b == 0)
    }

    /// 跳到下一字节的起始码。
    pub fn align(&mut self) {
        self.cursor = self.cursor.next_multiple_of(8);
    }

    /// 图像头与切片头的 extra_bit 和 extra_information。
    pub fn extra(&mut self) -> Result<()> {
        while self.read(1)? != 0 {
            self.read(8)?;
        }
        Ok(())
    }

    /// B.1，处理填充和连续跳过的宏块。
    pub fn increment(&mut self) -> Result<usize> {
        let mut skipped = 0;
        loop {
            match self.symbol(&[
                (1, 1, &[1]),
                (3, 2, &[3, 2]),
                (4, 2, &[5, 4]),
                (5, 2, &[7, 6]),
                (7, 6, &[9, 8]),
                (8, 6, &[15, 14, 13, 12, 11, 10]),
                (10, 18, &[21, 20, 19, 18, 17, 16]),
                (11, 24, &[33, 32, 31, 30, 29, 28, 27, 26, 25, 24, 23, 22]),
                (11, 8, &[34]),
                (11, 15, &[0]),
            ])? {
                0 => (),
                34 => skipped += 33,
                n => return Ok(skipped + usize::from(n)),
            }
        }
    }

    /// B.2，返回量化、前向运动、编码块模式、帧内四个标志。
    pub fn macroblock(&mut self, intra_picture: bool) -> Result<[bool; 4]> {
        let flags = if intra_picture {
            self.symbol(&[(1, 1, &[1]), (2, 1, &[9])])?
        } else {
            self.symbol(&[
                (1, 1, &[6]),
                (2, 1, &[2]),
                (3, 1, &[4]),
                (5, 1, &[10, 14, 1]),
                (6, 1, &[9]),
            ])?
        };
        Ok([8, 4, 2, 1].map(|mask| flags & mask != 0))
    }

    /// B.3，四个 Y 和两个色差块按高位到低位排列。
    pub fn pattern(&mut self) -> Result<u8> {
        self.symbol(&[
            (3, 7, &[60]),
            (4, 10, &[32, 16, 8, 4]),
            (5, 8, &[62, 2, 61, 1, 56, 52, 44, 28, 40, 20, 48, 12]),
            (6, 12, &[63, 3, 36, 24]),
            (7, 16, &[34, 18, 10, 6, 33, 17, 9, 5]),
            (
                8,
                4,
                &[
                    58, 54, 46, 30, 57, 53, 45, 29, 38, 26, 37, 25, 43, 23, 51, 15, 42, 22, 50, 14,
                    41, 21, 49, 13, 35, 19, 11, 7,
                ],
            ),
            (9, 2, &[39, 27, 59, 55, 47, 31]),
        ])
    }

    /// B.4，运动向量差值附带符号和 f_code 指定的余数。
    pub fn motion(&mut self, previous: i32, shift: u32) -> Result<i32> {
        let code = i32::from(self.symbol(&[
            (1, 1, &[0]),
            (2, 1, &[1]),
            (3, 1, &[2]),
            (4, 1, &[3]),
            (6, 3, &[4]),
            (7, 3, &[7, 6, 5]),
            (9, 9, &[10, 9, 8]),
            (10, 12, &[16, 15, 14, 13, 12, 11]),
        ])?);
        if code == 0 {
            return Ok(previous);
        }
        let sign = self.read(1)?;
        let delta = ((code - 1) << shift) + self.read(shift)? + 1;
        let limit = 16 << shift;
        Ok(
            (previous + if sign == 0 { delta } else { -delta } + limit).rem_euclid(limit * 2)
                - limit,
        )
    }

    /// B.5，直流差值的幅值位首位为零时取负差，亮度与色差各用一棵码表。
    pub fn dc(&mut self, luma: bool) -> Result<i32> {
        let size = if luma {
            self.symbol(&[
                (2, 0, &[1, 2]),
                (3, 4, &[0, 3, 4]),
                (4, 14, &[5]),
                (5, 30, &[6]),
                (6, 62, &[7]),
                (7, 126, &[8, 9]),
            ])?
        } else {
            self.symbol(&[
                (2, 0, &[0, 1, 2]),
                (3, 6, &[3]),
                (4, 14, &[4]),
                (5, 30, &[5]),
                (6, 62, &[6]),
                (7, 126, &[7]),
                (8, 254, &[8, 9]),
            ])?
        };
        let value = self.read(size.into())?;
        Ok(if value * 2 < 1 << size {
            value + 1 - (1 << size)
        } else {
            value
        })
    }

    /// B.5，游程与幅值。首个帧间系数不允许 EOB，转义幅值使用 MPEG-1 的扩展字节。
    pub fn coefficient(&mut self, first: bool) -> Result<Option<(usize, i32)>> {
        let bits = self.peek();
        let (length, run, level) = match bits.leading_zeros() {
            0 if first => (1, 0, 1),
            0 if bits >> 30 == 2 => {
                self.read(2)?;
                return Ok(None);
            }
            0 => (2, 0, 1),
            1 if bits >> 29 == 3 => (3, 1, 1),
            1 => (
                4,
                [0, 2][(bits >> 28 & 1) as usize],
                [2, 1][(bits >> 28 & 1) as usize],
            ),
            2 if bits >> 27 >= 5 => {
                let (run, level) = [(0, 3), (4, 1), (3, 1)][(bits >> 27) as usize - 5];
                (5, run, level)
            }
            2 => {
                let (run, level) = [
                    (13, 1),
                    (0, 6),
                    (12, 1),
                    (11, 1),
                    (3, 2),
                    (1, 3),
                    (0, 5),
                    (10, 1),
                ][(bits >> 24 & 7) as usize];
                (8, run, level)
            }
            3 => {
                let (run, level) = [(7, 1), (6, 1), (1, 2), (5, 1)][(bits >> 26 & 3) as usize];
                (6, run, level)
            }
            4 => {
                let (run, level) = [(2, 2), (9, 1), (0, 4), (8, 1)][(bits >> 25 & 3) as usize];
                (7, run, level)
            }
            5 => {
                self.read(6)?;
                let run = self.read(6)? as usize;
                let level = match self.read(8)? {
                    0 => self.read(8)?,
                    128 => self.read(8)? - 256,
                    v => v as i8 as i32,
                };
                ensure!(level != 0 && level != -256, "非法转义系数");
                return Ok(Some((run, level)));
            }
            6 => {
                let (run, level) = [
                    (16, 1),
                    (5, 2),
                    (0, 7),
                    (2, 3),
                    (1, 4),
                    (15, 1),
                    (14, 1),
                    (4, 2),
                ][(bits >> 22 & 7) as usize];
                (10, run, level)
            }
            zeros @ 7..=11 => {
                let n = ((bits >> (27 - zeros)) & 15) as usize;
                let (run, level) = match zeros {
                    7 => [
                        (0, 11),
                        (8, 2),
                        (4, 3),
                        (0, 10),
                        (2, 4),
                        (7, 2),
                        (21, 1),
                        (20, 1),
                        (0, 9),
                        (19, 1),
                        (18, 1),
                        (1, 5),
                        (3, 3),
                        (0, 8),
                        (6, 2),
                        (17, 1),
                    ][n],
                    8 => [
                        (10, 2),
                        (9, 2),
                        (5, 3),
                        (3, 4),
                        (2, 5),
                        (1, 7),
                        (1, 6),
                        (0, 15),
                        (0, 14),
                        (0, 13),
                        (0, 12),
                        (26, 1),
                        (25, 1),
                        (24, 1),
                        (23, 1),
                        (22, 1),
                    ][n],
                    9 => (0, 31 - n as i32),
                    10 if n < 9 => (0, 40 - n as i32),
                    10 => (1, 23 - n as i32),
                    _ if n <= 3 => (1, 18 - n as i32),
                    _ if n == 4 => (6, 3),
                    _ if n <= 10 => (21 - n, 2),
                    _ => (42 - n, 1),
                };
                (zeros + 5, run, level)
            }
            _ => bail!("非法 DCT 系数，位 {}", self.cursor),
        };
        self.cursor += length as usize;
        ensure!(self.cursor < self.bytes.len() * 8, "DCT 系数截断");
        Ok(Some((run, if self.read(1)? == 0 { level } else { -level })))
    }
}
