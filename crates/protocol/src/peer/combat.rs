//! 102B2B0 对等消息表。UDP 帧、序号和确认由公共 NUDP 层负责。
use crate::{Reader, nudp::PeerMessage};
use anyhow::{Result, ensure};
use serde::Serialize;

pub const SET_ACTIVE_STATUS: u16 = 0x0e;
pub const CHANGE_ATTACK_BONUS_RATE: u16 = 0x11;
pub const ADD_ATTACK_ACTIVE_STATUS: u16 = 0x12;
pub const HP_DAMAGE: u16 = 0x14;
pub const INPUT_SHAKE: u16 = 0x21;
pub const CHANGE_SKILL_EFFECT: u16 = 0x1a;
pub const PAUSE_OBJECT: u16 = 0x1b;

/// 945DD6..945E0E 按对象逐个读双标识、暂停类别和毫秒数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectPause {
    pub identity: [u16; 2],
    pub kind: u8,
    pub duration: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PauseObjectPacket(pub Vec<ObjectPause>);

impl PauseObjectPacket {
    /// 786170..786229 写入可靠通知，长度以对象数表示。
    pub fn message(&self) -> Result<PeerMessage> {
        let mut body = u16::try_from(self.0.len())?.to_le_bytes().to_vec();
        for row in &self.0 {
            for id in row.identity {
                body.extend(id.to_le_bytes());
            }
            body.push(row.kind);
            body.extend(row.duration.to_le_bytes());
        }
        Ok(PeerMessage { kind: 2, opcode: PAUSE_OBJECT, body })
    }

    /// 945DA4 先核对完整长度，避免截短的消息引起部分对象暂停。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let count = usize::from(r.u16()?);
        ensure!(body.len() == 2 + count * 9, "invalid pause object length");
        let mut rows = Vec::with_capacity(count);
        for _ in 0..count {
            rows.push(ObjectPause {
                identity: identity(&mut r)?,
                kind: r.u8()?,
                duration: r.u32()?,
            });
        }
        Ok(Self(rows))
    }
}

/// 4E2407、94427E。UDPPACKET_CHANGE_ATTACK_BONUS_RATE 只携带对象双标识和有符号增量。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeAttackBonusRatePacket {
    pub identity: [u16; 2],
    pub rate: i16,
}

impl ChangeAttackBonusRatePacket {
    /// 4E2429、4E2438、4E2444 依次写入三个短整数。
    pub fn message(self) -> PeerMessage {
        let mut body = ids(&[self.identity]);
        body.extend(self.rate.to_le_bytes());
        PeerMessage { kind: 2, opcode: CHANGE_ATTACK_BONUS_RATE, body }
    }

    /// 9442F2 仅最后一项进行符号扩展。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        ensure!(body.len() == 6, "invalid attack bonus length");
        let mut r = Reader::new(body);
        Ok(Self { identity: identity(&mut r)?, rate: r.u16()? as i16 })
    }
}

/// 5C37C0 → 4F8E50。角色技能使用自身双标识，技能号后为带长度的附加数据。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillEffectPacket<const N:usize> {
    pub identity: [u16;2],
    pub skill: u8,
    pub data: [u8;N],
}
impl<const N:usize> SkillEffectPacket<N> {
    /// 写入 1A，不将技能数据混入物件 15 的参数。
    pub fn message(self)->PeerMessage {
        self.message_with_data(&self.data)
    }

    /// 4F8E50 的附加区有固定和变长两类，统一用实际字节数书写外层长度。
    fn message_with_data(&self, data:&[u8])->PeerMessage {
        let mut body=ids(&[self.identity]);
        body.push(self.skill);
        body.extend((data.len() as u32).to_le_bytes());
        body.extend(data);
        PeerMessage{kind:2,opcode:CHANGE_SKILL_EFFECT,body}
    }

    /// 945CFC 读取外层数据，945D8B 交由指定角色的 +2B0 解读。
    pub fn decode_body(body:&[u8])->Result<Self>{
        let (header,data)=SkillEffectPacket::<0>::decode_data(body)?;
        ensure!(data.len()==N,"invalid skill effect length");
        Ok(header.with_data(data.try_into()?))
    }
}

impl SkillEffectPacket<0> {
    /// 保留 945CFC 已读的双标识和技能号，按实际附加区宽度交给对应的职业入口。
    pub fn with_data<const N: usize>(self, data: [u8; N]) -> SkillEffectPacket<N> {
        SkillEffectPacket { identity: self.identity, skill: self.skill, data }
    }

    /// 707904 将 69 的一字节数量和一组从 1 开始的射击序号交给 4F8E50。
    pub fn shot_numbers(&self,numbers:&[u8])->Result<PeerMessage>{
        let mut data=vec![u8::try_from(numbers.len())?];
        data.extend(numbers);
        Ok(self.message_with_data(&data))
    }

    /// 同时验证 DWORD 长度、内部的 BYTE 数量和原发送顺序。
    pub fn decode_shot_numbers(body:&[u8])->Result<(Self,&[u8])>{
        let (header,data)=Self::decode_data(body)?;
        let Some((&count,numbers))=data.split_first() else{anyhow::bail!("missing shot count")};
        ensure!(count!=0 && numbers.len()==usize::from(count) && numbers[0]!=0 &&
            numbers.windows(2).all(|a|a[0]<a[1]),"invalid shot numbers");
        Ok((header,numbers))
    }

    /// 945CFC 只接受一个完整的 1A 正文，附加数据不复制。
    pub fn decode_data(body:&[u8])->Result<(Self,&[u8])>{
        let mut r=Reader::new(body);
        let identity=identity(&mut r)?;
        let skill=r.u8()?;
        let n=r.u32()? as usize;
        let data=r.take(n)?;
        r.finish()?;
        Ok((Self{identity,skill,data:[]},data))
    }
}

/// 4EA40F 先写目标数，再逐个写网络号和对象号。
fn write_skill_targets(body: &mut Vec<u8>, targets: &[[u16; 2]]) -> Result<()> {
    body.extend(u16::try_from(targets.len())?.to_le_bytes());
    body.extend(ids(targets));
    Ok(())
}

/// 4EA520 按双标识查找活动对象，完整校验附加数据后才交给技能处理。
fn read_skill_targets(bytes: &[u8]) -> Result<Vec<[u16; 2]>> {
    let mut r = Reader::new(bytes);
    let count = usize::from(r.u16()?);
    ensure!(bytes.len() == 2 + count * 4, "invalid skill target count");
    (0..count).map(|_| identity(&mut r)).collect()
}

/// 79EEF9 直接把 4EA230 生成的目标表作为 1A 的附加数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillTargetPacket {
    pub identity: [u16; 2],
    pub skill: u8,
    pub targets: Vec<[u16; 2]>,
}

impl SkillTargetPacket {
    /// 771C0A、764D98、76A3A5。圣愈之风在名单前加阶段字节和 728C60 的内部长度，结束仅写阶段。
    pub fn heal_wind_message(&self, phase:u8) -> Result<PeerMessage> {
        ensure!(self.skill==26 && phase<=2 && (phase!=2 || self.targets.is_empty()), "invalid HealWind phase");
        let mut data = vec![phase];
        if phase < 2 {
            data.extend((2 + 4*u32::from(u16::try_from(self.targets.len())?)).to_le_bytes());
            write_skill_targets(&mut data, &self.targets)?;
        }
        Ok(SkillEffectPacket {identity:self.identity, skill:self.skill, data:[]}.message_with_data(&data))
    }

    /// 7603ED → 6FD400 → 4EA520。先校验整个分段，任何长度或目标对不完整都不能交付。
    pub fn decode_heal_wind(body:&[u8])->Result<(Self,u8)> {
        let (header,data)=SkillEffectPacket::<0>::decode_data(body)?;
        let mut r=Reader::new(data);
        let phase=r.u8()?;
        ensure!(header.skill==26 && phase<=2,"invalid HealWind effect");
        let targets=if phase<2 {
            let length=r.u32()? as usize;
            read_skill_targets(r.take(length)?)?
        }else{Vec::new()};
        r.finish()?;
        Ok((Self{identity:header.identity,skill:header.skill,targets},phase))
    }

    /// 717FCF…718018 先由 728C60 写目标区字节数及内容，随后 5C42C0 追加两个有符号世界坐标。
    pub fn detonation_message(&self, point: [i32;2]) -> Result<PeerMessage> {
        ensure!(self.skill==50,"invalid detonation skill");
        let mut data=Vec::new();
        data.extend((2+4*u32::from(u16::try_from(self.targets.len())?)).to_le_bytes());
        write_skill_targets(&mut data,&self.targets)?;
        for v in point {data.extend(v.to_le_bytes());}
        Ok(SkillEffectPacket{identity:self.identity,skill:self.skill,data:[]}.message_with_data(&data))
    }

    /// 7085C3 在 4EA520 前读出内层块，禁止截断、溢出和尾随数据。
    pub fn decode_detonation(body:&[u8])->Result<(Self,[i32;2])>{
        let (header,bytes)=SkillEffectPacket::<0>::decode_data(body)?;
        ensure!(header.skill==50,"invalid detonation skill");
        let mut r=Reader::new(bytes);
        let length=r.u32()? as usize;
        let targets=read_skill_targets(r.take(length)?)?;
        let point=[r.u32()? as i32,r.u32()? as i32];
        r.finish()?;
        Ok((Self{identity:header.identity,skill:header.skill,targets},point))
    }

    /// 690AD5、690D1C 通过同一 4F8E50 发出，内层数量只有一字节。
    pub fn byte_count_message(&self) -> Result<PeerMessage> {
        let count = u8::try_from(self.targets.len())?;
        let mut body = ids(&[self.identity]);
        body.push(self.skill);
        body.extend((1 + u32::from(count) * 4).to_le_bytes());
        body.push(count);
        body.extend(ids(&self.targets));
        Ok(PeerMessage { kind: 2, opcode: CHANGE_SKILL_EFFECT, body })
    }
    /// 692730 依次解析 BYTE 与 DWORD，必须先验证完整附加区，拒绝截断或块后多余标识。
    pub fn decode_byte_count(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let identity = identity(&mut r)?;
        let skill = r.u8()?;
        let length = r.u32()? as usize;
        let count = usize::from(r.u8()?);
        ensure!(length == 1 + count * 4 && body.len() == length + 9, "invalid object target count");
        let targets = (0..count).map(|_| self::identity(&mut r)).collect::<Result<_>>()?;
        Ok(Self { identity, skill, targets })
    }
    /// 5C37C0 只发送施法者、技能号和目标表，属性值由两端各自查表。
    pub fn message(&self) -> Result<PeerMessage> {
        let mut body = ids(&[self.identity]);
        body.push(self.skill);
        body.extend((2 + u32::from(u16::try_from(self.targets.len())?) * 4).to_le_bytes());
        write_skill_targets(&mut body, &self.targets)?;
        Ok(PeerMessage { kind: 2, opcode: CHANGE_SKILL_EFFECT, body })
    }
    /// 945CFC 先读 1A 的外层长度，内层数量和双标识以 4EA520 的顺序解码。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let identity = identity(&mut r)?;
        let skill = r.u8()?;
        ensure!(r.u32()? as usize == body.len()-9, "invalid target effect length");
        Ok(Self {identity, skill, targets: read_skill_targets(&body[9..])?})
    }
}

/// 78D28C、79F129 同属 1A 技能 74，模式零更新焰珠速度，模式一传递被拘束者。
#[derive(Clone, Debug, PartialEq)]
pub struct WaveSpinEffect {
    pub identity: [u16; 2],
    pub effect: WaveSpinChange,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaveSpinChange {
    Speed(f32),
    Hold(Vec<[u16; 2]>),
}

impl WaveSpinEffect {
    /// 4EA40F 先写入双字节数量，5DA0E0 复制整个列表至模式字节之后。
    pub fn message(&self) -> Result<PeerMessage> {
        let mut body = ids(&[self.identity]);
        body.push(74);
        match &self.effect {
            WaveSpinChange::Speed(rate) => {
                ensure!(rate.is_finite(), "invalid wave spin speed");
                body.extend(5u32.to_le_bytes());
                body.push(0);
                body.extend(rate.to_le_bytes());
            }
            WaveSpinChange::Hold(targets) => {
                let n = u16::try_from(targets.len())?;
                body.extend((3 + 4 * u32::from(n)).to_le_bytes());
                body.push(1);
                write_skill_targets(&mut body, targets)?;
            }
        }
        Ok(PeerMessage {kind: 2, opcode: CHANGE_SKILL_EFFECT, body})
    }

    /// 786915、4EA520 检查长度和对象数量，避免截断的列表产生部分拘束。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let owner = identity(&mut r)?;
        ensure!(r.u8()? == 74 && r.u32()? as usize == body.len() - 9, "invalid wave spin length");
        let effect = match r.u8()? {
            0 if body.len() == 14 => {
                let rate = f32::from_bits(r.u32()?);
                ensure!(rate.is_finite(), "invalid wave spin speed");
                WaveSpinChange::Speed(rate)
            }
            1 => WaveSpinChange::Hold(read_skill_targets(&body[10..])?),
            _ => anyhow::bail!("invalid wave spin mode"),
        };
        Ok(Self {identity: owner, effect})
    }
}

/// 780FC0 类别零，保留延迟命中的两个标志和可选出血参数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualSwordHitPacket {
    pub identity: [u16; 2],
    pub target: [u16; 2],
    pub center: [u16; 3],
    pub delay: u16,
    pub direction: u8,
    pub follow_owner: bool,
    /// 7812D4 的出血概率位模式、等级、持续时间和伤害。位模式供接收端逐项复核。
    pub bleeding: Option<(u32,u16,i32,i32)>,
}
impl DualSwordHitPacket {
    /// 78131C 指定对象的完整标识。省略缺省的移动标志和异常参数。
    pub fn message(self) -> PeerMessage {
        let mut body = ids(&[self.identity]);
        body.push(0);
        body.extend((if self.bleeding.is_some() { 30u32 } else if self.follow_owner { 15 } else { 13 }).to_le_bytes());
        body.extend(ids(&[self.target]));
        body.extend(self.center.into_iter().flat_map(u16::to_le_bytes));
        body.extend(self.delay.to_le_bytes());
        body.push(self.direction);
        if let Some((chance,level,duration,damage)) = self.bleeding {
            body.extend([0,0,11]);
            body.extend(chance.to_le_bytes());
            body.extend(level.to_le_bytes());
            body.extend(duration.to_le_bytes());
            body.extend(damage.to_le_bytes());
        } else if self.follow_owner {
            body.extend([1, 1]);
        }
        PeerMessage { kind: 2, opcode: CHANGE_SKILL_EFFECT, body }
    }
    /// 945CFC → 63E080。未知长度、标志和方向不进入定时队列。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let id = identity(&mut r)?;
        ensure!(r.u8()? == 0, "invalid dual sword hit type");
        let length = r.u32()?;
        ensure!(matches!(length, 13 | 15 | 30), "invalid dual sword hit payload");
        let mut packet = Self {
            bleeding:None, identity: id, target: identity(&mut r)?,
            center: [r.u16()?, r.u16()?, r.u16()?],
            delay: r.u16()?, direction: r.u8()?, follow_owner: length == 15,
        };
        if length == 30 {
            ensure!(r.take(3)? == [0,0,11] && packet.delay==70, "invalid frenzy hit");
            let chance = r.u32()?;
            ensure!(f32::from_bits(chance).is_finite(), "invalid bleed probability");
            packet.bleeding=Some((chance,r.u16()?,r.u32()? as i32,r.u32()? as i32));
        } else if packet.follow_owner {
            ensure!(r.take(2)? == [1, 1] && packet.delay > 0 && packet.delay % 200 == 0, "invalid rapid move hit");
        } else {
            ensure!(packet.delay == 50, "invalid dual hit delay");
        }
        ensure!(packet.direction <= 2, "invalid dual sword hit");
        r.finish()?;
        Ok(packet)
    }
}

/// 4C8AFA → 9460FD，挣脱通知只携带操作者的两个身份字。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputShakePacket {
    pub identity: [u16; 2],
}
impl InputShakePacket {
    /// 每三个有效按键沿发送一次类型二通知。
    pub fn message(self) -> PeerMessage {
        PeerMessage {
            kind: 2,
            opcode: INPUT_SHAKE,
            body: ids(&[self.identity]),
        }
    }
    /// 不接收对端指定的状态编号、次数或缩短量。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self {
            identity: identity(&mut r)?,
        };
        r.finish()?;
        Ok(packet)
    }
}

/// 4BFB20 → 943DE0。来源为空时写入两个 FFFF，参数按有符号短整数接收。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActiveStatusPacket {
    pub target: [u16; 2],
    pub status: u8,
    pub level: u16,
    pub source: Option<[u16; 2]>,
    pub parent: Option<[u16; 2]>,
    pub duration: u16,
    pub parameters: Vec<i16>,
}

/// 71EE15…71EE4A 的 CNGaebolgPunch。定点物件附加区为两个 WORD 和一个 BYTE。
pub const GAEBOLG_PUNCH: u16 = 22228;
pub const GAEBOLG_DATA_SIZE: usize = 2 * size_of::<u16>() + size_of::<u8>();

/// 661DE0 的受体双标识、爆炸比例及两个减速值各占一个 WORD。
pub const C4_DATA_SIZE: usize = 5 * size_of::<u16>();

/// 944CEE 的弹药专家定点物件编号。只解释本组模板，其他编号由其原有工厂继续处理。
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpitfireObject {
    FlashMine = 22242,
    FlashExplosion = 22243,
    C4Remote = 22244,
    NielScope = 22245,
    NielHit = 22246,
}

impl SpitfireObject {
    /// 在报文边界保留未知编号，不把范围内的任意值默认为某一类物件。
    pub fn from_native(index: u16) -> Option<Self> {
        use SpitfireObject::*;
        [FlashMine, FlashExplosion, C4Remote, NielScope, NielHit]
            .into_iter()
            .find(|&kind| kind as u16 == index)
    }
}

/// 944CEE 的单对象公共前缀。先按同一标识查重，再分别读取运动或方向。
pub struct PassiveObjectHeader {
    pub secondary: [u16; 2],
    pub owner: Option<[u16; 2]>,
    pub index: u16,
    pub parameter: i32,
    pub identity: [u16; 2],
    pub moving: bool,
}
impl PassiveObjectHeader {
    /// 仅供收包前的身份检查。后续仍需用相应类型校验全部数据。
    pub fn decode(body: &[u8]) -> Result<Self> {
        Self::read(&mut Reader::new(body))
    }
    /// 93BAD1 发出同一发射器本批保留的物件数量。单件接收入口仍要求恰为一件。
    pub fn count(body: &[u8]) -> Result<u16> {
        let mut r=Reader::new(body);
        ensure!(r.u8()?==0, "unexpected object source");
        r.take(8)?;
        r.u16()
    }
    /// 读取创建者、固定的空标识、对象数量、编号、参数、身份和运动标记。
    pub(super) fn read(r: &mut Reader<'_>) -> Result<Self> {
        ensure!(r.u8()? == 0, "unexpected object source");
        let owner = optional(r)?;
        let secondary = identity(r)?;
        ensure!(r.u16()? == 1, "invalid object count");
        Self::entry(r, owner, secondary)
    }
    /// 944CEE 之后每项复用同一份来源和第二归属，物件号与运动标志仍独立读取。
    pub(super) fn entry(r: &mut Reader<'_>, owner:Option<[u16;2]>,secondary:[u16;2])->Result<Self>{
        let index = r.u16()?;
        let parameter = r.u32()? as i32;
        let id = identity(r)?;
        let motion = r.u8()?;
        // 783C05 与 70AA53 以受击者为第二归属。648350 和 661DE0 再核对附加区内的双标识。
        if index == SpitfireObject::C4Remote as u16 {
            ensure!(motion == 0 && owner.is_some() && Some(secondary) != owner
                && !secondary.contains(&u16::MAX), "invalid C4 owner");
        } else {
            ensure!(secondary == [u16::MAX, 0] || secondary == [u16::MAX; 2] || Some(secondary) == owner
                || (index == 20021 && motion == 0 && owner.is_some() && secondary[0]!=u16::MAX),
                "invalid object owner");
        }
        ensure!(
            id[1] != u16::MAX && motion <= 1,
            "invalid object identity or motion"
        );
        Ok(Self {
            owner,
            index,
            parameter,
            identity: id,
            secondary,
            moving: motion != 0,
        })
    }
}

/// 两个字组成对象标识，保留非空对象的完整网络号。
fn identity(r: &mut Reader<'_>) -> Result<[u16; 2]> {
    Ok([r.u16()?, r.u16()?])
}

/// 原 943F0C/943F46 只以网络号 FFFF 判断空对象。
fn optional(r: &mut Reader<'_>) -> Result<Option<[u16; 2]>> {
    let value = identity(r)?;
    Ok((value[0] != u16::MAX).then_some(value))
}

/// 按原宽度顺序写入一个或多个对象标识。
fn ids(values: &[[u16; 2]]) -> Vec<u8> {
    values
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}

impl ActiveStatusPacket {
    /// 参数计数是字节，不能截断向量后继续写余项。
    pub fn message(&self) -> Result<PeerMessage> {
        ensure!(self.status < 18, "invalid active status");
        let mut body = ids(&[self.target]);
        body.push(self.status);
        body.extend(self.level.to_le_bytes());
        body.extend(ids(&[
            self.source.unwrap_or([u16::MAX; 2]),
            self.parent.unwrap_or([u16::MAX; 2]),
        ]));
        body.extend(self.duration.to_le_bytes());
        body.push(self.parameters.len().try_into()?);
        body.extend(self.parameters.iter().flat_map(|v| v.to_le_bytes()));
        Ok(PeerMessage {
            kind: 1,
            opcode: SET_ACTIVE_STATUS,
            body,
        })
    }
    /// 先解完整正文，接收方再查询控制权和对象。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let target = identity(&mut r)?;
        let status = r.u8()?;
        ensure!(status < 18, "invalid active status");
        let level = r.u16()?;
        let source = optional(&mut r)?;
        let parent = optional(&mut r)?;
        let duration = r.u16()?;
        let count = r.u8()?;
        let parameters = (0..count)
            .map(|_| r.u16().map(|v| v as i16))
            .collect::<Result<Vec<_>>>()?;
        r.finish()?;
        Ok(Self {
            target,
            status,
            level,
            source,
            parent,
            duration,
            parameters,
        })
    }
}

/// 94432B 第一空槽追加，概率是百分数的百分之一。报文中没有持续时间。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddAttackActiveStatusPacket {
    pub identity: [u16; 2],
    pub status: u8,
    pub probability: u16,
    pub level: u8,
}
impl AddAttackActiveStatusPacket {
    /// 保留概率的原十六位整数，消费者转浮点。
    pub fn encode_body(&self) -> Vec<u8> {
        let mut body = ids(&[self.identity]);
        body.push(self.status);
        body.extend(self.probability.to_le_bytes());
        body.push(self.level);
        body
    }
    /// 接收前验证编号范围和尾部。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let v = Self {
            identity: identity(&mut r)?,
            status: r.u8()?,
            probability: r.u16()?,
            level: r.u8()?,
        };
        ensure!(v.status < 18, "invalid attack status");
        r.finish()?;
        Ok(v)
    }
}

/// 4BBE00 → 944890，实际 HP 是目标控制端已经完成赋值的值。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HpDamagePacket {
    pub attacker: [u16; 2],
    pub target: [u16; 2],
    pub contact_x_bits: u32,
    pub contact_remaining: [i16; 5],
    pub damage: i32,
    pub applied: i32,
    pub hp: i32,
    pub critical: bool,
    pub additional: i32,
    pub response: u8,
}
impl HpDamagePacket {
    /// 两个对象、接触框、三项整数、暴击、追加量和末字节。
    pub fn message(self) -> PeerMessage {
        let mut body = ids(&[self.attacker, self.target]);
        body.extend(self.contact_x_bits.to_le_bytes());
        body.extend(
            self.contact_remaining
                .into_iter()
                .flat_map(i16::to_le_bytes),
        );
        for value in [self.damage, self.applied, self.hp] {
            body.extend(value.to_le_bytes());
        }
        body.push(self.critical.into());
        body.extend(self.additional.to_le_bytes());
        body.push(self.response);
        PeerMessage {
            kind: 2,
            opcode: HP_DAMAGE,
            body,
        }
    }
    /// 只做正文解释，接收端不会重新掷暴击或重扣伤害。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let attacker = identity(&mut r)?;
        let target = identity(&mut r)?;
        let contact_x_bits = r.u32()?;
        let mut contact_remaining = [0; 5];
        for v in &mut contact_remaining {
            *v = r.u16()? as i16;
        }
        let result = Self {
            attacker,
            target,
            contact_x_bits,
            contact_remaining,
            damage: r.u32()? as i32,
            applied: r.u32()? as i32,
            hp: r.u32()? as i32,
            critical: r.u8()? != 0,
            additional: r.u32()? as i32,
            response: r.u8()?,
        };
        r.finish()?;
        Ok(result)
    }
}

pub const DECREASE_DURABILITY: u16 = 0x1c;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DurabilityPacket {
    pub identity: [u16; 2],
    pub slot: u8,
}
impl DurabilityPacket {
    /// 4180CE 收到频道确认后以可靠类型二发送。
    pub fn message(self) -> PeerMessage {
        let mut body = ids(&[self.identity]);
        body.push(self.slot);
        PeerMessage {
            kind: 2,
            opcode: DECREASE_DURABILITY,
            body,
        }
    }
    /// 945E98 读取两字身份和单字节部位。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self {
            identity: identity(&mut r)?,
            slot: r.u8()?,
        };
        r.finish()?;
        ensure!(
            crate::inventory::equipment_wear_slot(packet.slot),
            "invalid durability slot"
        );
        Ok(packet)
    }
}

/// 4FA3A0 的无 PTL 单物件分支，+374 正文由 6BE920 填充，接收入口 6BE9D0。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusObjectPacket {
    /// 6BE920 在附加数据 +10h 写入此标志，为零时 6BE9D0 清除物件 ATK 的受击反应。
    pub keep_damage_reaction: bool,
    pub owner: Option<[u16; 2]>,
    pub identity: [u16; 2],
    pub index: u16,
    pub parameter: i32,
    pub position: [i16; 3],
    pub target: [u16; 2],
    pub contact: [i16; 6],
}
/// AF5216..AF527D 输出的方向编号。创建参数仍保留 4 和 5，不能当成一次左右抽签。
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectDirection {
    Left = 0,
    Right = 1,
    Neutral = 4,
    Random = 5,
}
impl From<bool> for ObjectDirection {
    /// 从角色或父对象当前的左右朝向构造创建方向。
    fn from(right: bool) -> Self {
        if right { Self::Right } else { Self::Left }
    }
}
impl ObjectDirection {
    /// 52265A 初始向右，4A5D90 → 521C80 只在值为 0 或 1 时写入。
    pub fn initial_right(self) -> bool {
        self != Self::Left
    }
    /// AEB9BF 计算无 PTL 的相对横坐标时只把编号 1 当作向右。
    pub fn offset_right(self) -> bool {
        self == Self::Right
    }
    /// 装备、雪及预警的外层创建只具有左右两个有效取值。
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// 4FA3A0 的无 PTL 单对象创建。46DE72 的附加数据为空，立即命中带 18 字节。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StationaryObjectPacket<const N: usize> {
    pub owner: Option<[u16; 2]>,
    pub identity: [u16; 2],
    pub index: u16,
    pub parameter: i32,
    pub direction: ObjectDirection,
    pub position: [i16; 3],
    pub data: [u8; N],
}
impl<const N: usize> StationaryObjectPacket<N> {
    /// 4FA3A0 共用固定头。附加区由各物件创建器单独读取，不改写方向、身份或三轴。
    pub fn header(&self) -> StationaryObjectPacket<0> {
        StationaryObjectPacket {
            owner: self.owner,
            identity: self.identity,
            index: self.index,
            parameter: self.parameter,
            position: self.position,
            direction: self.direction,
            data: [],
        }
    }

    /// 944F66…944FC0 从 15h 读取创建位置和物件身份。这里只比较施放者可以复算的定点物件字段。
    /// 调用方另查席位、编号复用、出手阶段和变长附加区。固定落点或已知父物件的约束仍由各自消费处检查。
    pub fn matches_creation<const M: usize>(&self, expected: &StationaryObjectPacket<M>) -> bool {
        self.owner == expected.owner
            && self.index == expected.index
            && self.parameter == expected.parameter
            && self.direction == expected.direction
            && self.data.as_slice() == expected.data.as_slice()
    }

    /// 原空归属 FFFF、0 与 0E 的空标识约定不同。
    pub fn message(&self) -> PeerMessage {
        self.message_with_secondary([u16::MAX, 0])
    }
    /// 4FA49B 的第二归属由创建者明确指定，突刺激光沿用当前角色。
    pub fn message_with_secondary(&self, secondary: [u16; 2]) -> PeerMessage {
        self.message_with_secondary_and_data(secondary,&self.data)
    }
    /// 4FA3A0 的附加区长度来自调用者，预警等公共创建器原样保留派生类数据。
    pub fn message_with_additional_data(&self,data:&[u8])->PeerMessage {
        self.message_with_secondary_and_data([u16::MAX,0],data)
    }
    /// 所有定宽与运行时附加数据共用同一个 15h 正文写入次序。
    pub fn message_with_secondary_and_data(&self,secondary:[u16;2],data:&[u8])->PeerMessage {
        let mut body = vec![0];
        body.extend(ids(&[
            self.owner.unwrap_or([u16::MAX, 0]),
            secondary,
            [1, self.index],
        ]));
        body.extend(self.parameter.to_le_bytes());
        body.extend(ids(&[self.identity]));
        body.extend([0, self.direction as u8]);
        body.extend(self.position.into_iter().flat_map(i16::to_le_bytes));
        body.extend((data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        body.extend([0; 3]);
        PeerMessage {
            kind: 2,
            opcode: super::CREATE_PASSIVE_OBJECT,
            body,
        }
    }
    /// 944CEE 按附加数据长度选择对象类型，限制方向、归属、数量与可选字段。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        Self::decode_with_secondary(body, [u16::MAX, 0])
    }
    /// 已知对象检查两份归属，其他接收入口仍拒绝非空第二归属。
    pub fn decode_with_secondary(body: &[u8], expected: [u16; 2]) -> Result<Self> {
        let mut r = Reader::new(body);
        let PassiveObjectHeader {
            owner,
            secondary,
            index,
            parameter,
            identity: id,
            moving,
        } = PassiveObjectHeader::read(&mut r)?;
        ensure!(
            !moving && secondary == expected,
            "invalid stationary object"
        );
        let direction = match r.u8()? {
            0 => ObjectDirection::Left,
            1 => ObjectDirection::Right,
            // 67DB90 的地狱烈炎、光子爆弹与 7D4710 人偶爆炸、6874E0 落雷一样以方向四携带一个 WORD。
            4 if N == 2 && matches!(index, 22210 | 22259 | 23038 | 23039 | 23042) => ObjectDirection::Neutral,
            // 5E0C2F…5E0ECA 的 24007 由 4FA3A0 以方向四直接创建，逐击附加 DWORD 和 WORD。
            4 if index == 24007 && parameter > 0 && N >= 13 && (N - 13) % 6 == 0
                && (N - 13) / 6 == parameter as usize => ObjectDirection::Neutral,
            // 763E80、761E93、76242E 的冲击波使用方向四。附加区分别携眩晕与半径、仅半径。
            4 if matches!((index,N),(24015,12)|(24016|24018,2)) => ObjectDirection::Neutral,
            // 695890、696510、696FD0 炉体与抛出的石块按绝对位置、方向四声明三种附加数据。
            4 if matches!((index,N),(23057|23061,2)|(23058,21|23)|(23059|23060,3)) => ObjectDirection::Neutral,
            // 736CCA 以方向 4 创建 23029，736C82 决定是否附加最后两个墙壁伤害字节。
            // 69AA05..69AA47 的冰霜雪人爆炸固定传方向 4，附加数据含首次命中目标。
            // 6E0C1D..6E0C8A 以方向 4 创建 21013，正文为眩晕概率、等级、时间。
            4 if N == 0 || index==21008 && N>=2 && N%2==0 || matches!((index,N),(20059,4) | (30250,4) | (20052,12) | (20038,14) | (21013,12) | (21003|21016,2|4|6|8) | (21012,6) | (21017,21) | (21039|21040,10) | (48028,4) | (23026,22) | (23029,25 | 27)) => ObjectDirection::Neutral,
            5 if N == 0 => ObjectDirection::Random,
            _ => anyhow::bail!("invalid stationary direction"),
        };
        let mut position = [0; 3];
        for v in &mut position {
            *v = r.u16()? as i16;
        }
        ensure!(r.u32()? as usize == N, "invalid object data length");
        let mut data = [0; N];
        data.copy_from_slice(r.take(N)?);
        // 661DE0 读组合标识先取低字对象号，再取高字网络号。
        if index == SpitfireObject::C4Remote as u16 {
            ensure!(N == C4_DATA_SIZE && data[..2] == secondary[1].to_le_bytes()
                && data[2..4] == secondary[0].to_le_bytes(), "mismatched C4 target");
        }
        ensure!(r.u16()? == 0 && r.u8()? == 0, "unexpected object options");
        r.finish()?;
        Ok(Self {
            identity: id,
            index,
            parameter,
            position,
            owner,
            direction,
            data,
        })
    }
}
impl StationaryObjectPacket<0> {
    /// 944CEE 与定长对象使用同一个头。6E66FE 的排除表随受体数变化，借用原消息避免按网络长度分配。
    pub fn decode_stationary_data(body:&[u8])->Result<(Self,&[u8])>{
        let mut r=Reader::new(body);
        let PassiveObjectHeader{owner,secondary,index,parameter,identity,moving}=PassiveObjectHeader::read(&mut r)?;
        ensure!(!moving && secondary==[u16::MAX,0],"invalid stationary object");
        let direction=match r.u8()?{0=>ObjectDirection::Left,1=>ObjectDirection::Right,4=>ObjectDirection::Neutral,_=>anyhow::bail!("invalid stationary direction")};
        let mut position=[0;3];
        for v in &mut position {*v=r.u16()? as i16;}
        let n=r.u32()? as usize;
        let data=r.take(n)?;
        ensure!(r.u16()?==0 && r.u8()?==0,"unexpected object options");
        r.finish()?;
        Ok((Self{owner,index,parameter,identity,direction,position,data:[]},data))
    }
}
impl StatusObjectPacket {
    /// 立即命中数据包含目标、接触区域、标志和对齐字节。
    pub fn message(&self) -> PeerMessage {
        self.directed_message(ObjectDirection::Right)
    }
    /// 6BE920 的十八字节指定目标和接触框在发包前已经用于本地命中。
    pub fn contact_data(&self) -> [u8; 18] {
        let mut data = [0; 18];
        data[..4].copy_from_slice(&ids(&[self.target]));
        data[16] = u8::from(self.keep_damage_reaction);
        for (v, dest) in self
            .contact
            .into_iter()
            .zip(data[4..16].chunks_exact_mut(2))
        {
            dest.copy_from_slice(&v.to_le_bytes());
        }
        data
    }
    /// 4FA578 写入调用者提供的朝向，6BE920 的十八字节正文与朝向无关。
    pub fn directed_message(&self, direction: ObjectDirection) -> PeerMessage {
        StationaryObjectPacket {
            owner: self.owner,
            identity: self.identity,
            index: self.index,
            parameter: self.parameter,
            direction,
            position: self.position,
            data: self.contact_data(),
        }
        .message()
    }
    /// 复用 15 的运动类型字节分派，其他创建仍由 PassiveObjectPacket 解释。
    pub fn stationary(body: &[u8]) -> bool {
        body.get(21) == Some(&0)
    }
    /// 仅接受已确认的单一立即命中物件形状，不放行其它模板和尾随数据。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let (packet, direction) = Self::decode_directed(body)?;
        ensure!(direction == ObjectDirection::Right, "invalid status direction");
        Ok(packet)
    }
    /// 7FFF18 使用来源当前左右朝向，调用者按实际来源核验。
    pub fn decode_directed(body: &[u8]) -> Result<(Self, ObjectDirection)> {
        let StationaryObjectPacket {
            identity: id,
            index,
            parameter,
            position,
            owner,
            direction,
            data,
        } = StationaryObjectPacket::<18>::decode_body(body)?;
        ensure!(direction.horizontal(), "invalid status direction");
        let mut r = Reader::new(&data);
        let target = identity(&mut r)?;
        let mut contact = [0; 6];
        for v in &mut contact {
            *v = r.u16()? as i16;
        }
        let flag = r.u8()?;
        ensure!(flag <= 1, "unexpected object flags");
        r.u8()?;
        r.finish()?;
        Ok((Self {
            keep_damage_reaction: flag != 0,
            identity: id,
            index,
            parameter,
            position,
            owner,
            target,
            contact,
        }, direction))
    }
}

#[cfg(test)]
mod spitfire_napalm;

#[cfg(test)]
#[path = "combat/spitfire_tactical_test.rs"]
mod spitfire_tactical;

#[cfg(test)]
mod tests {
    use super::*;

    /// 11h 的最后一个短整数有符号，正文不接受尾随字节。
    #[test]
    fn attack_bonus_body() -> Result<()> {
        let packet = ChangeAttackBonusRatePacket { identity: [0xf001, 0x1234], rate: -20 };
        let message = packet.message();
        assert_eq!((message.kind, message.opcode), (2, 0x11));
        assert_eq!(message.body, [1, 0xf0, 0x34, 0x12, 0xec, 0xff]);
        assert_eq!(ChangeAttackBonusRatePacket::decode_body(&message.body)?, packet);
        assert!(ChangeAttackBonusRatePacket::decode_body(&message.body[..5]).is_err());
        assert!(ChangeAttackBonusRatePacket::decode_body(&[0; 7]).is_err());
        Ok(())
    }

    /// 固定字节检查读写双方不能同时把字段宽度或顺序改错。
    #[test]
    fn shake_body() -> Result<()> {
        let packet = InputShakePacket {
            identity: [0x111, 0x321],
        };
        let msg = packet.message();
        assert_eq!((msg.kind, msg.opcode), (2, 0x21));
        assert_eq!(msg.body, [0x11, 1, 0x21, 3]);
        assert_eq!(InputShakePacket::decode_body(&msg.body)?, packet);
        assert!(InputShakePacket::decode_body(&msg.body[..3]).is_err());
        assert!(InputShakePacket::decode_body(&[0; 5]).is_err());
        Ok(())
    }
    /// 逐字节核对异常状态正文和长度边界。
    #[test]
    fn active_status_body() -> Result<()> {
        let p = ActiveStatusPacket {
            target: [0x111, 3],
            status: 9,
            level: 5,
            source: Some([0xf002, 10]),
            parent: None,
            duration: 7000,
            parameters: vec![-1, 120, 1, 3000],
        };
        let message = p.message()?;
        assert_eq!((message.kind, message.opcode), (1, 14));
        assert_eq!(
            message.body,
            [
                17, 1, 3, 0, 9, 5, 0, 2, 240, 10, 0, 255, 255, 255, 255, 88, 27, 4, 255, 255, 120,
                0, 1, 0, 184, 11
            ]
        );
        assert_eq!(ActiveStatusPacket::decode_body(&message.body)?, p);
        for n in 0..message.body.len() {
            assert!(ActiveStatusPacket::decode_body(&message.body[..n]).is_err());
        }
        let mut extra = message.body;
        extra.push(0);
        assert!(ActiveStatusPacket::decode_body(&extra).is_err());
        extra.pop();
        extra[4] = 18;
        assert!(ActiveStatusPacket::decode_body(&extra).is_err());
        Ok(())
    }

    /// 三条附加通知和伤害物件的可选正文均有单独宽度。
    #[test]
    fn combat_bodies() -> Result<()> {
        let attack = AddAttackActiveStatusPacket {
            identity: [0x111, 1],
            status: 2,
            probability: 7500,
            level: 5,
        };
        assert_eq!(attack.encode_body(), [17, 1, 1, 0, 2, 76, 29, 5]);
        assert_eq!(
            AddAttackActiveStatusPacket::decode_body(&attack.encode_body())?,
            attack
        );
        let wear = DurabilityPacket {
            identity: [0x111, 2],
            slot: 9,
        };
        assert_eq!(wear.message().body, [17, 1, 2, 0, 9]);
        assert_eq!(DurabilityPacket::decode_body(&wear.message().body)?, wear);
        for slot in 0..=u8::MAX {
            let decoded = DurabilityPacket::decode_body(&[17, 1, 2, 0, slot]);
            assert_eq!(decoded.is_ok(), (9..=18).contains(&slot));
        }
        let damage = HpDamagePacket {
            attacker: [0xf001, 8],
            target: [0x111, 9],
            contact_x_bits: (-1.5f32).to_bits(),
            contact_remaining: [-2, 3, 4, 5, 6],
            damage: 16,
            applied: 12,
            hp: 0,
            critical: true,
            additional: 4,
            response: 1,
        };
        let m = damage.message();
        assert_eq!((m.kind, m.opcode, m.body.len()), (2, 20, 40));
        assert_eq!(HpDamagePacket::decode_body(&m.body)?, damage);
        let mut packet = StatusObjectPacket {
            keep_damage_reaction: false,
            owner: None,
            identity: damage.attacker,
            target: damage.target,
            index: 48039,
            parameter: 10,
            position: [0; 3],
            contact: [-1, -2, 3, 4, 5, 6],
        };
        let object = packet.message();
        assert_eq!((object.kind, object.opcode, object.body.len()), (2, 21, 54));
        assert!(StatusObjectPacket::stationary(&object.body));
        // 33 字节创建头后是 18 字节附加数据，末尾另有三个选项字节。
        let flag = 33 + 16;
        assert_eq!(&object.body[flag..], &[0, 0, 0, 0, 0]);
        assert_eq!(StatusObjectPacket::decode_body(&object.body)?, packet);
        packet.keep_damage_reaction = true;
        let mut body = packet.message().body;
        assert_eq!(&body[flag..], &[1, 0, 0, 0, 0]);
        assert_eq!(StatusObjectPacket::decode_body(&body)?, packet);
        body[flag] = 2;
        assert!(StatusObjectPacket::decode_body(&body).is_err());
        Ok(())
    }
}
