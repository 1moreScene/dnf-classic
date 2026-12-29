//! 4FA610、944CEE 的单对象通知。直线投射物和 ACT 子对象共用 93CFE0 运动块。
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
/// 93CFE0 按 X、Y、Z 顺序写两个参数表。重力和三个角度按有符号短整数传输。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticleMovement {
    pub position: [i32; 3],
    pub right: bool,
    pub axes: [u8; 3],
    pub first: [[i32; 2]; 3],
    pub second: [[i32; 2]; 3],
    pub changing_term: i32,
    pub changing_type: u8,
    pub gravity: i16,
    pub rotation: [i16; 3],
    pub life: i32,
    pub landing: u8,
    pub alpha: [u8; 2],
}
impl ParticleMovement {
    /// 93D02B..93D24B。位 21 至 5 为省略标记，位 4 表示翻转横向运动。
    fn encode(&self, body: &mut Vec<u8>) -> Result<()> {
        ensure!(
            self.axes.iter().all(|&v| v < 4) && self.changing_type < 3 && self.landing < 4,
            "invalid particle types"
        );
        let mut mask = (u32::from(self.changing_type) << 24)
            | (u32::from(self.landing) << 22)
            | (u32::from(!self.right) << 4);
        for (i, axis) in self.axes.into_iter().enumerate() {
            mask |= u32::from(axis) << (26 + i * 2);
        }
        let slot = body.len();
        body.extend([0; 4]);
        for v in self.position {
            body.extend(v.to_le_bytes());
        }
        let wide = self
            .first
            .into_iter()
            .chain(self.second)
            .flatten()
            .chain([self.changing_term]);
        for (i, v) in wide.enumerate() {
            if v == 0 {
                mask |= 1 << (21 - i);
            } else {
                body.extend(v.to_le_bytes());
            }
        }
        for (i, v) in [self.gravity].into_iter().chain(self.rotation).enumerate() {
            if v == 0 {
                mask |= 1 << (8 - i);
            } else {
                body.extend(v.to_le_bytes());
            }
        }
        body[slot..slot + 4].copy_from_slice(&mask.to_le_bytes());
        body.extend(self.life.to_le_bytes());
        body.extend(self.alpha);
        Ok(())
    }
    /// 93CDB0 对省略的字段补零。最后的寿命和两个透明度即使为零也要读取。
    fn decode(r: &mut Reader<'_>) -> Result<Self> {
        let mask = r.u32()?;
        let changing_type = ((mask >> 24) & 3) as u8;
        ensure!(mask & 15 == 0 && changing_type < 3, "invalid particle mask");
        let position = [r.u32()? as i32, r.u32()? as i32, r.u32()? as i32];
        let mut first = [[0; 2]; 3];
        let mut second = [[0; 2]; 3];
        let mut changing_term = 0;
        let wide = first
            .iter_mut()
            .chain(&mut second)
            .flatten()
            .chain([&mut changing_term]);
        for (i, v) in wide.enumerate() {
            if mask & (1 << (21 - i)) == 0 {
                *v = r.u32()? as i32;
            }
        }
        let mut short = [0; 4];
        for (i, v) in short.iter_mut().enumerate() {
            if mask & (1 << (8 - i)) == 0 {
                *v = r.u16()? as i16;
            }
        }
        let [gravity, x, y, z] = short;
        Ok(Self {
            position,
            right: mask & (1 << 4) == 0,
            axes: std::array::from_fn(|i| ((mask >> (26 + 2 * i)) & 3) as u8),
            first,
            second,
            changing_term,
            changing_type,
            gravity,
            rotation: [x, y, z],
            life: r.u32()? as i32,
            landing: ((mask >> 22) & 3) as u8,
            alpha: [r.u8()?, r.u8()?],
        })
    }
}
impl From<&StraightParticle> for ParticleMovement {
    /// 法师直线投射物只填 X 轴和首个旋转角。
    fn from(v: &StraightParticle) -> Self {
        Self {
            position: v.position,
            right: v.right,
            axes: [v.straight_x.into(), 0, 0],
            first: [v.speed, [0; 2], [0; 2]],
            second: [[0; 2]; 3],
            changing_type: 0,
            changing_term: 0,
            gravity: 0,
            rotation: [v.yaw, v.pitch, v.roll],
            life: v.life,
            landing: 0,
            alpha: v.alpha,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveObjectPacket<M = StraightParticle> {
    pub owner: [u16; 2],
    /// 4FA79D 与 93B958 的无第二归属编码分别为 FFFF 0000 和 FFFF FFFF。
    pub secondary: [u16; 2],
    pub index: u16,
    pub parameter: i32,
    pub identity: [u16; 2],
    pub motion: M,
    pub data: Vec<u8>,
}
impl PassiveObjectPacket {
    /// 技能包维持单轴限制，不能用普通 ACT 的轴类型替换技能运动。
    pub fn encode_body(&self) -> Result<Vec<u8>> {
        self.encode_movement(&ParticleMovement::from(&self.motion))
    }
    /// 还原直线运动前核对所有未使用的掩码位，保留原有的严格形状检查。
    pub fn decode_body(bytes: &[u8]) -> Result<Self> {
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(bytes)?;
        let m = &p.motion;
        let motion = StraightParticle {
            position: m.position,
            right: m.right,
            speed: m.first[0],
            straight_x: m.axes[0] == 1,
            yaw: m.rotation[0],
            pitch: m.rotation[1],
            roll: m.rotation[2],
            life: m.life,
            alpha: m.alpha,
        };
        ensure!(
            *m == ParticleMovement::from(&motion),
            "unsupported particle mask"
        );
        let packet = Self {
            owner: p.owner,
            secondary: p.secondary,
            index: p.index,
            parameter: p.parameter,
            identity: p.identity,
            motion,
            data: p.data,
        };
        ensure!(
            packet.encode_body()? == bytes,
            "noncanonical projectile motion"
        );
        Ok(packet)
    }
}
impl<M> PassiveObjectPacket<M> {
    /// 创建源、空的第二归属、数量、工厂参数、运动及 +374 数据按发送顺序编排。
    fn encode_movement(&self, motion: &ParticleMovement) -> Result<Vec<u8>> {
        self.encode_at(motion,0)
    }
    /// 4FA873 在压缩运动块之后写入已经飞行的毫秒数。
    fn encode_at(&self, motion:&ParticleMovement, elapsed:i32)->Result<Vec<u8>>{
        ensure!(elapsed>=0, "negative passive elapsed");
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
        self.append_entry(&mut body,motion,elapsed)?;
        Ok(body)
    }
    /// 从工厂参数起写单项，压缩运动和附加数据均不跨物件共用。
    fn append_entry(&self,body:&mut Vec<u8>,motion:&ParticleMovement,elapsed:i32)->Result<()> {
        body.extend(self.parameter.to_le_bytes());
        for v in self.identity {
            body.extend(v.to_le_bytes());
        }
        body.push(1);
        motion.encode(body)?;
        body.extend(elapsed.to_le_bytes());
        body.extend(u32::try_from(self.data.len())?.to_le_bytes());
        body.extend_from_slice(&self.data);
        body.extend([0; 3]);
        Ok(())
    }
}
impl PassiveObjectPacket<ParticleMovement> {
    /// 944F0D → 93CDB0 → 521F20 从 15h 取控制席的发射坐标，04h 的角色位置可以滞后。
    /// 调用者先校验席位、出手资格和物件编号。此处核对两组归属、模板、参数、其余 PTL 字段及附加区。
    pub fn matches_creation(&self, expected: &Self) -> bool {
        let mut motion = expected.motion.clone();
        motion.position = self.motion.position;
        self.owner == expected.owner
            && self.secondary == expected.secondary
            && self.index == expected.index
            && self.parameter == expected.parameter
            && self.motion == motion
            && self.data == expected.data
    }

    /// 93BA69..93BC1E 共用来源、第二归属和数量。突发发射时各运动块年龄均为零。
    pub fn encode_burst(batch:&[Self])->Result<Vec<u8>>{
        let Some(first)=batch.first() else{anyhow::bail!("empty particle burst")};
        let mut body=vec![0];
        for v in first.owner.into_iter().chain(first.secondary).chain([u16::try_from(batch.len())?]){
            body.extend(v.to_le_bytes());
        }
        let mut ids=std::collections::BTreeSet::new();
        for p in batch{
            ensure!(p.owner==first.owner && p.secondary==first.secondary && p.identity[1]!=u16::MAX
                && ids.insert(p.identity),"invalid particle burst");
            body.extend(p.index.to_le_bytes());
            p.append_entry(&mut body,&p.motion,0)?;
        }
        Ok(body)
    }

    /// 944CEE 对照发射器的批量布局，完整消费后再向场景提交，拒绝截断、重号和额外尾部。
    pub fn decode_burst(bytes:&[u8])->Result<Vec<Self>>{
        let mut r=Reader::new(bytes);
        ensure!(r.u8()?==0,"unexpected object source");
        let owner=[r.u16()?,r.u16()?];
        let secondary=[r.u16()?,r.u16()?];
        let n=r.u16()?;
        ensure!(n>0 && owner[0]!=u16::MAX,"invalid particle source or count");
        let mut ids=std::collections::BTreeSet::new();
        let mut out=Vec::new();
        for _ in 0..n{
            let header=super::PassiveObjectHeader::entry(&mut r,Some(owner),secondary)?;
            let (p,elapsed)=Self::read_entry(&mut r,header)?;
            ensure!(elapsed==0 && ids.insert(p.identity),"invalid burst age or identity");
            out.push(p);
        }
        r.finish()?;
        Ok(out)
    }
    /// 4FA610 有比例的 PTL 分支。普通投掷仍然没有这四个字节。
    pub fn encode_scaled_particle(&self, scale: f32) -> Result<Vec<u8>> {
        let mut body = self.encode_particle()?;
        super::object_action::append_scale(&mut body, scale)?;
        Ok(body)
    }

    /// 94503B 由已确认的创建者给出预期比例，不能由发送者自行指定伤害。
    pub fn decode_scaled_particle(bytes: &[u8], expected: f32) -> Result<Self> {
        Self::decode_particle(&super::object_action::without_scale(bytes, expected)?)
    }

    /// 4FA848 写入运动块，外层仍是 0x15 单对象创建。
    pub fn encode_particle(&self) -> Result<Vec<u8>> {
        self.encode_movement(&self.motion)
    }
    /// 455A80 和 93F750 使用四字节长度，完整读取后才允许场景查找所有者。
    pub fn decode_particle(bytes: &[u8]) -> Result<Self> {
        let (packet,elapsed)=Self::decode_particle_at(bytes)?;
        ensure!(elapsed==0,"unexpected passive motion parameter");
        Ok(packet)
    }
    /// 7ACECA 反射复制运动块，保留原运动时钟。普通新发射仍要求零值。
    pub fn encode_particle_at(&self,elapsed:i32)->Result<Vec<u8>>{
        self.encode_at(&self.motion,elapsed)
    }
    /// 944F4A 读取已过时间，交给对应物件校验并恢复三轴位置。
    pub fn decode_particle_at(bytes:&[u8])->Result<(Self,i32)> {
        let mut r = Reader::new(bytes);
        let header=super::PassiveObjectHeader::read(&mut r)?;
        let packet=Self::read_entry(&mut r,header)?;
        r.finish()?;
        Ok(packet)
    }
    /// 单对象和批量发射共用 944F4A 的运动、已过时间与尾部选项。
    fn read_entry(r:&mut Reader<'_>,header:super::PassiveObjectHeader)->Result<(Self,i32)> {
        let super::PassiveObjectHeader {
            owner,
            secondary,
            index,
            parameter,
            identity,
            moving,
        } = header;
        ensure!(moving, "invalid passive motion");
        let owner = owner.ok_or_else(|| anyhow::anyhow!("missing passive owner"))?;
        let motion = ParticleMovement::decode(r)?;
        let elapsed=r.u32()? as i32;
        ensure!(elapsed>=0,"negative passive elapsed");
        let len = r.u32()? as usize;
        let data = r.take(len)?.to_vec();
        ensure!(r.u16()? == 0 && r.u8()? == 0, "unexpected passive options");
        Ok((Self {
            owner,
            secondary,
            index,
            parameter,
            identity,
            motion,
            data,
        },elapsed))
    }
}
