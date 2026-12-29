//! AFD5A0、946928 的动作行为和 4A5DD0、9459A1 的对象回收。
use crate::{Reader, nudp::PeerMessage};
use anyhow::{Result, ensure};
pub const DO_BEHAVIOR: u16 = 0x33;
use super::DESTROY_OBJECT;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorPacket {
    pub source: [u16; 2],
    pub action: [u16; 2],
    pub trigger: u16,
    pub behavior: u16,
    pub targets: Vec<[u16; 2]>,
}
impl BehaviorPacket {
    /// 数量是对象对的个数，动作种类与 ACT 下标各占一个字。
    pub fn message(&self) -> Result<PeerMessage> {
        ensure!(!self.targets.is_empty(), "empty ACT recipient list");
        let mut body = vec![];
        for n in self
            .source
            .into_iter()
            .chain(self.action)
            .chain([self.trigger, self.behavior, self.targets.len().try_into()?])
            .chain(self.targets.iter().flatten().copied())
        {
            body.extend(n.to_le_bytes());
        }
        Ok(PeerMessage {
            kind: if self.trigger == u16::MAX { 2 } else { 1 },
            opcode: DO_BEHAVIOR,
            body,
        })
    }
    /// 先核对完整长度再分配列表，防止部分目标提前执行。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let source = [r.u16()?, r.u16()?];
        let action = [r.u16()?, r.u16()?];
        let trigger = r.u16()?;
        let behavior = r.u16()?;
        let count = usize::from(r.u16()?);
        ensure!(
            count > 0 && body.len() == 14 + count * 4,
            "invalid ACT recipient count"
        );
        let targets = (0..count)
            .map(|_| Ok([r.u16()?, r.u16()?]))
            .collect::<Result<Vec<_>>>()?;
        r.finish()?;
        Ok(Self {
            source,
            action,
            trigger,
            behavior,
            targets,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DestroyObjectPacket(pub [u16; 2]);
impl DestroyObjectPacket {
    /// 0x17 不附加状态或销毁原因。
    pub fn message(self) -> PeerMessage {
        PeerMessage {
            kind: 2,
            opcode: DESTROY_OBJECT,
            body: self.0.into_iter().flat_map(u16::to_le_bytes).collect(),
        }
    }
    /// 读取并完整消费对象标识。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self([r.u16()?, r.u16()?]);
        r.finish()?;
        Ok(packet)
    }
}

/// 4FA5CA、4FA89E 写入比例存在标志和单精度数。普通创建包末字节已经预留零标志。
pub(super) fn append_scale(body: &mut Vec<u8>, scale: f32) -> Result<()> {
    ensure!(scale.is_finite() && body.last() == Some(&0), "invalid creation scale");
    body.pop();
    body.push(1);
    body.extend(scale.to_le_bytes());
    Ok(())
}

/// 945030..94505D。只剥去调用者已核对的比例，正文仍需完整检查运动、附加数据和末尾选项。
pub(super) fn without_scale(body: &[u8], expected: f32) -> Result<Vec<u8>> {
    ensure!(expected.is_finite(), "invalid creation scale");
    let mut original = body
        .strip_suffix(&expected.to_le_bytes())
        .and_then(|b| b.strip_suffix(&[1]))
        .ok_or_else(|| anyhow::anyhow!("unexpected creation scale"))?
        .to_vec();
    original.push(0);
    Ok(original)
}

/// 6CBE41、6CBE89 总是将 +890 作为最后一个参数交给 4FA610 或 4FA3A0。
pub enum WarningChild {
    Stationary(super::StationaryObjectPacket<0>),
    Additional(super::StationaryObjectPacket<0>, Vec<u8>),
    Rasa(super::StationaryObjectPacket<12>),
    Tracking(super::StationaryObjectPacket<28>),
    Moving(super::PassiveObjectPacket<super::ParticleMovement>),
}
impl WarningChild {
    /// 4FA5CA、4FA89E 在附加字之后写存在标志与四个比例字节。
    pub fn message(&self) -> Result<PeerMessage> {
        let mut msg = match self {
            Self::Stationary(p) => p.message(),
            Self::Additional(p, data) => p.message_with_additional_data(data),
            Self::Rasa(p) => p.message(),
            Self::Tracking(p) => p.message(),
            Self::Moving(p) => {
                PeerMessage {
                    kind: 2,
                    opcode: super::CREATE_PASSIVE_OBJECT,
                    body: p.encode_particle()?,
                }
            }
        };
        append_scale(&mut msg.body, 1.)?;
        Ok(msg)
    }
    /// 945030..94505D。只允许已验证预警的单位比例，其他创建仍使用原有严格读取。
    pub fn decode(body: &[u8]) -> Result<Self> {
        let original = without_scale(body, 1.)?;
        if super::StatusObjectPacket::stationary(&original) {
            if let Ok(p) = super::StationaryObjectPacket::<12>::decode_body(&original)
                && p.index == 20042
            {
                return Ok(Self::Rasa(p));
            }
            if let Ok(p) = super::StationaryObjectPacket::<28>::decode_body(&original) {
                return Ok(Self::Tracking(p));
            }
            if let Ok(p) = Self::additional::<4>(&original)
                .or_else(|_| Self::additional::<2>(&original))
                .or_else(|_| Self::additional::<5>(&original))
                // 717DEB、6865E0 量子爆弹的方向和三个 WORD。
                .or_else(|_| Self::additional::<7>(&original))
                .or_else(|_| Self::additional::<10>(&original))
                .or_else(|_| Self::additional::<17>(&original))
                .or_else(|_| Self::additional::<20>(&original))
            {
                return Ok(p);
            }
            Ok(Self::Stationary(
                super::StationaryObjectPacket::decode_body(&original)?,
            ))
        } else {
            let p = super::PassiveObjectPacket::decode_particle(&original)?;
            Ok(Self::Moving(p))
        }
    }

    /// 6CBE89 原样转交 4FAA40 的附加区。只接受已登记的长度，具体内容交由预警实例核对。
    fn additional<const N: usize>(body: &[u8]) -> Result<Self> {
        let p = super::StationaryObjectPacket::<N>::decode_body(body)?;
        Ok(Self::Additional(super::StationaryObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: p.index,
            parameter: p.parameter,
            position: p.position,
            direction: p.direction,
            data: [],
        }, p.data.to_vec()))
    }
}

/// 4FAA40 固定头部，方向 4 表示继承标记朝向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarningData {
    pub index: u16,
    pub level: i32,
    pub position: [i16; 3],
    pub direction: u8,
    pub speed: i16,
}
impl WarningData {
    /// 4FAAE4 保存实际附加区长度，紧跟可选的完整 PTL 原始块复制字节。
    pub fn with_additional_data(self,motion:Option<&super::ParticleMovement>,additional:&[u8])->Vec<u8> {
        let mut data=self.encode().to_vec();
        data[12]=u8::from(motion.is_some());data[16..20].copy_from_slice(&(additional.len() as u32).to_le_bytes());
        if let Some(motion)=motion {data.extend(motion.raw_block());}
        data.extend_from_slice(additional);data
    }
    /// 63F0D3..63F164 在预警头后附加两个时长和两个对象的双标识。
    pub fn with_rasa(self, data: [u8; 12]) -> [u8; 36] {
        let mut buf = [0; 36];
        buf[..24].copy_from_slice(&self.encode());
        buf[16..20].copy_from_slice(&12i32.to_le_bytes());
        buf[24..].copy_from_slice(&data);
        buf
    }
    /// 4FAAE4、4FAB05 将长度写入头部 +10h，紧跟头部复制七个双字。
    pub fn with_tracking(self, words: [i32; 7]) -> [u8; 52] {
        let mut buf = [0; 52];
        buf[..24].copy_from_slice(&self.encode());
        buf[16..20].copy_from_slice(&28i32.to_le_bytes());
        for (dst, n) in buf[24..].chunks_exact_mut(4).zip(words) {
            dst.copy_from_slice(&n.to_le_bytes());
        }
        buf
    }
    /// 固定头中最后一个浮点数取 4FAA93 的单位比例。
    pub fn encode(self) -> [u8; 24] {
        let mut data = [0; 24];
        data[0..2].copy_from_slice(&self.index.to_le_bytes());
        data[2..6].copy_from_slice(&self.level.to_le_bytes());
        for (pair, v) in data[6..12].chunks_exact_mut(2).zip(self.position) {
            pair.copy_from_slice(&v.to_le_bytes())
        }
        data[13] = self.direction;
        data[14..16].copy_from_slice(&self.speed.to_le_bytes());
        data[20..24].copy_from_slice(&1f32.to_le_bytes());
        data
    }
    /// 4FAAF1 原样复制 25 个双字、一个字和一个字节。此处尚未覆盖创建坐标。
    pub fn with_particle(self, motion: &super::ParticleMovement) -> [u8; 127] {
        let mut out = [0; 127];
        out[..24].copy_from_slice(&self.encode());
        out[12] = 1;
        out[24..].copy_from_slice(&motion.raw_block());
        out
    }
    /// 6CBFE7 先读固定头。运动模板由游戏端与 PVF 的完整 103 字节逐项核对。
    pub fn header<const N: usize>(data: &[u8; N]) -> Result<Self> {
        let header = Self::act_header(data)?;
        ensure!(header.speed >= 0, "invalid warning speed");
        Ok(header)
    }
    /// 6CC058 用 movsx 取 +0Eh 的速度。ACT 接收端还须用原 WARNING MARK 声明逐项核对。
    pub fn act_header<const N: usize>(data: &[u8; N]) -> Result<Self> {
        ensure!(N == 24 || N == 127, "invalid warning size");
        let mut head = [0; 24];
        head.copy_from_slice(&data[..24]);
        ensure!(head[12] == u8::from(N == 127), "wrong warning motion flag");
        head[12] = 0;
        Self::read_header(&head)
    }
    /// 拒绝把携带运动块、额外字节或未知缩放的包当成当前定长分支。
    pub fn decode(data: &[u8; 24]) -> Result<Self> {
        Self::header(data)
    }
    /// 保留有符号速度，方向、附加字节长度和比例仍按公共固定头校验。
    fn read_header(data: &[u8; 24]) -> Result<Self> {
        let mut r = Reader::new(data);
        let index = r.u16()?;
        let level = r.u32()? as i32;
        let position = [r.u16()? as i16, r.u16()? as i16, r.u16()? as i16];
        ensure!(r.u8()? == 0, "warning carries PTL");
        let direction = r.u8()?;
        let speed = r.u16()? as i16;
        ensure!(
            matches!(direction, 0 | 1 | 4 | 5)
                && r.u32()? == 0
                && r.u32()? == 1f32.to_bits(),
            "invalid warning data"
        );
        r.finish()?;
        Ok(Self {
            index,
            level,
            position,
            direction,
            speed,
        })
    }
}

impl super::ParticleMovement {
    /// 4FAAF1 和 6BB9EF 都复制同一份未压缩的 PTL 内存，不使用 93CFE0 的省略掩码。
    pub fn raw_block(&self) -> [u8; 103] {
        let motion = self;
        let mut bytes = [0; 103];
        for (i, v) in motion.position.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            bytes[12 + i * 2..14 + i * 2].copy_from_slice(&u16::from(motion.axes[i]).to_le_bytes());
        }
        for (dest, v) in bytes[18..70].chunks_exact_mut(4).zip(
            motion
                .first
                .into_iter()
                .chain(motion.second)
                .flatten()
                .chain([motion.changing_term]),
        ) {
            dest.copy_from_slice(&v.to_le_bytes());
        }
        bytes[70..72].copy_from_slice(&u16::from(motion.changing_type).to_le_bytes());
        for (dest, v) in bytes[72..88]
            .chunks_exact_mut(4)
            .zip([motion.gravity].into_iter().chain(motion.rotation))
        {
            dest.copy_from_slice(&i32::from(v).to_le_bytes());
        }
        bytes[88] = u8::from(!motion.right);
        bytes[89..93].copy_from_slice(&motion.life.to_le_bytes());
        bytes[93..95].copy_from_slice(&u16::from(motion.landing).to_le_bytes());
        bytes[95..99].copy_from_slice(&i32::from(motion.alpha[0]).to_le_bytes());
        bytes[99..103].copy_from_slice(&i32::from(motion.alpha[1]).to_le_bytes());
        bytes
    }
}

pub const SET_PARTICLE: u16 = 9;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetParticlePacket {
    pub identity: [u16; 2],
    pub motion: Option<([u8; 103], i32)>,
}
impl SetParticlePacket {
    /// 6BB99F 先写对象身份和有无运动，存在时追加完整参数和初始经过时间。
    pub fn message(&self) -> PeerMessage {
        let mut body = Vec::new();
        for w in self.identity {
            body.extend(w.to_le_bytes());
        }
        body.push(u8::from(self.motion.is_some()));
        if let Some((motion, elapsed)) = self.motion {
            body.extend(motion);
            body.extend(elapsed.to_le_bytes());
        }
        PeerMessage {
            kind: 2,
            opcode: SET_PARTICLE,
            body,
        }
    }
    /// 943511..943650 对零标志仅解除运动，非零分支读取 103 字节及一个双字。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let identity = [r.u16()?, r.u16()?];
        let motion = if r.u8()? == 0 {
            None
        } else {
            Some((r.take(103)?.try_into()?, r.u32()? as i32))
        };
        r.finish()?;
        Ok(Self { identity, motion })
    }
}
