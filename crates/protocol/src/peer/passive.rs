//! 4FA610、944CEE 的单对象通知。这里只接受单轴直线运动和没有可选附加字段的创建。
use crate::Reader;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StraightParticle {
    pub position: [i32; 3],
    pub right: bool,
    pub straight_x: bool,
    pub speed: [i32; 2],
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub life: i32,
    pub alpha: [u8; 2],
}
impl StraightParticle {
    /// 93CFE0 的轴类型在高位。十二个运动参数、变化周期、重力及三轴角度按位省略零值。
    fn encode(&self, body: &mut Vec<u8>) {
        let mut mask = u32::from(self.straight_x) << 26;
        let slot = body.len();
        body.extend([0; 4]);
        for v in self.position {
            body.extend(v.to_le_bytes());
        }
        for (i, v) in self.speed.into_iter().enumerate() {
            if v == 0 {
                mask |= 1 << (21 - i);
            } else {
                body.extend(v.to_le_bytes());
            }
        }
        for bit in (5..=19).rev() {
            let angle = match bit {
                7 => self.yaw,
                6 => self.pitch,
                5 => self.roll,
                _ => 0,
            };
            if angle != 0 {
                body.extend(angle.to_le_bytes());
            } else {
                mask |= 1 << bit;
            }
        }
        if !self.right {
            mask |= 1 << 4;
        }
        body[slot..slot + 4].copy_from_slice(&mask.to_le_bytes());
        body.extend(self.life.to_le_bytes());
        body.extend(self.alpha);
    }
    /// 93CDB0 按字段宽度读取，拒绝非直线轴和未经支持的可变参数。
    fn decode(reader: &mut Reader<'_>) -> Result<Self> {
        let mask = reader.u32()?;
        let required = (1u32 << 20) - (1 << 8);
        ensure!(
            matches!(mask >> 22, 0 | 16) && mask & required == required && mask & 15 == 0,
            "unsupported particle mask"
        );
        let position = [
            reader.u32()? as i32,
            reader.u32()? as i32,
            reader.u32()? as i32,
        ];
        let mut speed = [0; 2];
        for (i, v) in speed.iter_mut().enumerate() {
            if mask & (1 << (21 - i)) == 0 {
                *v = reader.u32()? as i32;
            }
        }
        let mut angles = [0; 3];
        for (n, value) in angles.iter_mut().enumerate() {
            if mask & (1 << (7 - n)) == 0 {
                *value = reader.u16()? as i16;
            }
        }
        let [yaw, pitch, roll] = angles;
        Ok(Self {
            position,
            right: mask & (1 << 4) == 0,
            straight_x: mask & (1 << 26) != 0,
            speed,
            yaw,
            pitch,
            roll,
            life: reader.u32()? as i32,
            alpha: [reader.u8()?, reader.u8()?],
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveObjectPacket {
    pub owner: [u16; 2],
    /// 4FA79D 与 93B958 的无第二归属编码分别为 FFFF 0000 和 FFFF FFFF。
    pub secondary: [u16; 2],
    pub index: u16,
    pub parameter: i32,
    pub identity: [u16; 2],
    pub motion: StraightParticle,
    pub data: Vec<u8>,
}
impl PassiveObjectPacket {
    /// 创建源、空的第二归属、数量、工厂参数、运动及 +374 数据按发送顺序编排。
    pub fn encode_body(&self) -> Result<Vec<u8>> {
        ensure!(self.identity[1] != u16::MAX, "invalid passive identity");
        let mut body = vec![0];
        for v in [
            self.owner[0],
            self.owner[1],
            self.secondary[0],
            self.secondary[1],
            1,
            self.index,
        ] {
            body.extend(v.to_le_bytes());
        }
        body.extend(self.parameter.to_le_bytes());
        for v in self.identity {
            body.extend(v.to_le_bytes());
        }
        body.push(1);
        self.motion.encode(&mut body);
        body.extend(0i32.to_le_bytes());
        body.extend(u32::try_from(self.data.len())?.to_le_bytes());
        body.extend_from_slice(&self.data);
        body.extend([0; 3]);
        Ok(body)
    }
    /// 455A80 和 93F750 使用四字节长度，完整读取后才允许场景查找所有者。
    pub fn decode_body(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        ensure!(r.u8()? == 0, "unsupported passive source");
        let owner = [r.u16()?, r.u16()?];
        let secondary = [r.u16()?, r.u16()?];
        ensure!(
            (secondary == [u16::MAX, 0] || secondary == [u16::MAX; 2] || secondary == owner)
                && r.u16()? == 1,
            "invalid passive owners or count"
        );
        let index = r.u16()?;
        let parameter = r.u32()? as i32;
        let identity = [r.u16()?, r.u16()?];
        ensure!(
            identity[1] != u16::MAX && r.u8()? == 1,
            "invalid passive identity or motion"
        );
        let motion = StraightParticle::decode(&mut r)?;
        ensure!(r.u32()? == 0, "unexpected passive motion parameter");
        let len = r.u32()? as usize;
        let data = r.take(len)?.to_vec();
        ensure!(r.u16()? == 0 && r.u8()? == 0, "unexpected passive options");
        r.finish()?;
        Ok(Self {
            owner,
            secondary,
            index,
            parameter,
            identity,
            motion,
            data,
        })
    }
}
