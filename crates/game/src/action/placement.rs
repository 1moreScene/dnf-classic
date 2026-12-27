//! ACT 的坐标段。对象坐标和发起动作的坐标在选中其他对象时并不相同。
use super::*;
use crate::character::movement::MovementDirection;

#[derive(Debug, Clone)]
struct Jump {
    values: [Number; 3],
    directions: [Option<MovementDirection>; 2],
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JumpOut {
    pub values: [i16; 3],
    pub directions: [MovementDirection; 2],
}
impl Jump {
    /// AF5674..AF5815 先读取三个独立表达式，再分别读取水平、垂直方向。
    fn parse(d: &Declaration, fields: &[Declaration], i: &mut usize) -> Result<Self> {
        use MovementDirection::*;
        let values = vector(d, fields, i)?;
        let mut directions = [None; 2];
        for (axis, value) in directions.iter_mut().enumerate() {
            *value = match (axis, next(fields, i)?.tag.as_str()) {
                (0, "[LEFT]") => Some(Left),
                (0, "[RIGHT]") => Some(Right),
                (1, "[UP]") => Some(Up),
                (1, "[DOWN]") => Some(Down),
                (_, "[NEUTRAL]") => Some(Stopped),
                (_, "[RANDOM]") => None,
                _ => bail!("invalid JUMP OUT direction"),
            }
        }
        Ok(Self { values, directions })
    }
    /// AEBE26..AEBEE4 写三个低字和两个字节。随机方向各自独立取一次。
    fn draw(self, rng: &mut SeededRandom) -> JumpOut {
        use MovementDirection::*;
        let values = self.values.map(|n| n.draw(rng) as i16);
        let directions = std::array::from_fn(|i| {
            self.directions[i]
                .unwrap_or_else(|| [[Left, Right], [Up, Down]][i][(rng.next_value() & 1) as usize])
        });
        JumpOut { values, directions }
    }
}
impl JumpOut {
    /// 500BC4 只接受完整的八字节块。沿用小端序，不依赖 Rust 结构体布局。
    pub fn encode(self) -> [u8; 8] {
        let mut bytes = [0; 8];
        for (slot, n) in bytes[..6].chunks_exact_mut(2).zip(self.values) {
            slot.copy_from_slice(&n.to_le_bytes());
        }
        bytes[6..].copy_from_slice(&self.directions.map(|d| d as u8));
        bytes
    }
    /// 每个轴只接受执行端支持的方向，发送方在构造参数时已解析随机方向。
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        use MovementDirection::*;
        ensure!(bytes.len() == 8, "invalid JUMP OUT data length");
        let values = std::array::from_fn(|i| i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]));
        let directions = [
            match bytes[6] {
                0 => Left,
                1 => Right,
                4 => Stopped,
                _ => bail!("invalid horizontal direction"),
            },
            match bytes[7] {
                2 => Up,
                3 => Down,
                4 => Stopped,
                _ => bail!("invalid vertical direction"),
            },
        ];
        Ok(Self { values, directions })
    }
}

use dnf_pvf::summon::Kind as SummonKind;

#[derive(Debug, Clone)]
pub struct Placement {
    offsets: [Number; 3],
    base: bool,
    direction: bool,
    absolute: bool,
    ignore_direction: bool,
    inherit_z: bool,
    pub move_me: bool,
}
impl Placement {
    /// AEC271、AEBEE9 的修饰符按动作种类分别解释。
    fn flag(&mut self, d: &Declaration, teleport: bool, reader: Reader) -> Result<()> {
        match d.tag.as_str() {
            "[USE MY BASEPOS]" => self.base = true,
            "[USE MY DIRECTION]" => self.direction = true,
            "[NOT USE OBJECT DIRECTION]" => self.ignore_direction = true,
            "[USE MAP POS]" => self.absolute = true,
            "[USE OBJECT ZPOS]" if !teleport => self.inherit_z = true,
            "[MOVE ME]" if teleport => self.move_me = true,
            "[MOVE TARGET]" if teleport => self.move_me = false,
            _ if reader == Reader::Playback => {} // AF5958、AF5B65 继续读下一项
            _ => bail!("{}: unsupported ACT placement {}", d.line, d.tag),
        }
        Ok(())
    }
    /// POS 的三个参数支持独立区间、列表或常数。
    fn parse(d: &Declaration, fields: &[Declaration], i: &mut usize) -> Result<Self> {
        ensure!(d.tag == "[POS]", "missing ACT position");
        Ok(Self {
            offsets: vector(d, fields, i)?,
            base: false,
            direction: false,
            absolute: false,
            ignore_direction: false,
            inherit_z: false,
            move_me: false,
        })
    }
    /// AEC319、AEC3CB 分离参照对象和实际移动对象。
    pub(super) fn teleport(fields: &[Declaration], i: &mut usize, reader: Reader) -> Result<Self> {
        let mut pos = Self::parse(next(fields, i)?, fields, i)?;
        loop {
            let d = next(fields, i)?;
            if d.tag == "[/TELEPORT]" {
                return Ok(pos);
            }
            pos.flag(d, true, reader)?;
        }
    }
    /// AEC051 的地图坐标不叠加基准点。召唤怪物仅在显式指定时叠加 Z。
    pub(crate) fn resolve(
        &self,
        me: Candidate,
        target: Candidate,
        rng: &mut SeededRandom,
        kind: Option<SummonKind>,
    ) -> ([i32; 3], bool) {
        let base = if self.base { me } else { target };
        let right = if self.direction {
            me.right
        } else {
            self.ignore_direction || target.right
        };
        let mut p = self.offsets.each_ref().map(|n| n.draw(rng));
        if !self.absolute {
            if !right {
                p[0] = p[0].wrapping_neg()
            }
            p[0] = p[0].wrapping_add(base.position[0]);
            if kind != Some(SummonKind::Apc) {
                p[1] = p[1].wrapping_add(base.position[1]);
            }
            if kind.is_none() || self.inherit_z {
                p[2] = p[2].wrapping_add(base.position[2]);
            }
        }
        if kind == Some(SummonKind::Apc) {
            p[1] = p[1].wrapping_add(target.position[1]);
        }
        (p, right)
    }
}

#[derive(Debug, Clone)]
pub struct Summon {
    kind: SummonKind,
    index: Number,
    level: i32,
    pos: Placement,
    duration: i32,
    team: Option<i32>,
    target_team: bool,
    circle: bool,
    jump: Option<Jump>,
}

impl Summon {
    /// USE MAP POS固定三轴；普通POS的XY和显式继承Z轴由控制端当时的位置决定。
    pub(crate) fn fixed_position_axes(&self)->[bool;3] {[self.pos.absolute,self.pos.absolute,self.pos.absolute || !self.pos.inherit_z]}
    /// 4FAB70 只接收怪物，APC 另走 4F8420。
    pub(crate) fn is_monster(&self) -> bool {
        self.kind == SummonKind::Monster
    }

    /// 创建与收包共用队伍选择。没有 TEAM 声明时继承来源，地图上没有来源队伍时才用 200。
    fn summon_team(&self, source: Option<i32>, target: Option<i32>) -> i32 {
        (if self.target_team { target } else { self.team.or(source) }).unwrap_or(200)
    }

    /// AF186D 地图行以自身为目标。2E 提交抽样结果，不在接收端重新消费 RANDOM SELECT。
    pub(crate) fn declares_map_apc(&self, at: [i32; 3], team: Option<i32>, p: &dnf_protocol::peer::SummonActorPacket) -> bool {
        let mut offsets = p.position.map(i32::from);
        if !self.pos.absolute {
            offsets[0] -= at[0];
            if self.pos.inherit_z {
                offsets[2] -= at[2];
            }
        }
        offsets[1] -= at[1];
        self.kind == SummonKind::Apc && !self.circle && !self.target_team
            && self.summon_team(team, team) == i32::from(p.team) && self.index.contains(i32::from(p.index))
            && self.level.max(1) == i32::from(p.level)
            && p.options == dnf_protocol::peer::SummonOptions::action(self.duration, false)
            && self.pos.offsets.iter().zip(offsets).all(|(n, v)| n.contains(v))
    }

    /// 召唤阵到达时只检查声明，不重新抽取随机参数。
    pub(crate) fn declares_circle(
        &self,
        source: Candidate,
        data: dnf_protocol::peer::SummonCircleData,
        position: [i16; 3],
        right: bool,
    ) -> bool {
        let mut offsets = position.map(i32::from);
        if !self.pos.absolute {
            for (axis, offset) in offsets.iter_mut().enumerate() {
                if axis < 2 || self.pos.inherit_z {
                    *offset = offset.wrapping_sub(source.position[axis]);
                }
            }
            if !right {
                offsets[0] = offsets[0].wrapping_neg();
            }
        }
        self.is_monster() && self.circle && self.index.contains(i32::from(data.index))
            && self.level.wrapping_add(source.level).max(1) == i32::from(data.level)
            && self.duration == data.options.duration
            && self.pos.offsets.iter().zip(offsets).all(|(n, v)| n.contains(v))
    }

    /// 只在无随机参数的普通召唤上重建对等端校验资料，不改变真实动作的随机序列。
    pub(crate) fn fixed_monster(&self,me:Candidate)->Result<Option<SpawnSummon>> {
        if self.kind!=SummonKind::Monster || self.circle || self.jump.is_some()
            || !matches!(self.index,Number::Fixed(_)) || !self.pos.offsets.iter().all(|v| matches!(v,Number::Fixed(_))) {
            return Ok(None);
        }
        self.clone().resolve(me,me,&mut SeededRandom{seed:crate::random::INITIAL_GLOBAL_RANDOM_SEED}).map(Some)
    }

    /// AF5435、AF925E 分别读取 MOB 和 AIC 参数。创建模式以后写入的值为准。
    pub(super) fn parse(
        tag: &str,
        fields: &[Declaration],
        i: &mut usize,
        reader: Reader,
    ) -> Result<Self> {
        let kind = if tag == "[SUMMON MONSTER]" {
            SummonKind::Monster
        } else {
            SummonKind::Apc
        };
        let d = next(fields, i)?;
        ensure!(d.tag == "[INDEX]", "missing summon index");
        let [index] = vector(d, fields, i)?;
        let d = next(fields, i)?;
        ensure!(d.tag == "[LEVEL]", "missing summon level");
        let level = d.integer(0)?;
        let pos = Placement::parse(next(fields, i)?, fields, i)?;
        let mut s = Self {
            kind,
            index,
            level,
            pos,
            duration: 0,
            team: None,
            target_team: false,
            circle: kind == SummonKind::Monster,
            jump: None,
        };
        let end = tag.replacen('[', "[/", 1);
        while reader == Reader::Strict || *i < fields.len() {
            let d = next(fields, i)?;
            match d.tag.as_str() {
                "[TEAM]" => s.team = Some(d.integer(0)?).filter(|n| *n >= 0),
                "[USE TARGET TEAM]" => s.target_team = true,
                "[SUMMON TIME]" => s.duration = d.integer(0)?,
                "[NO EFFECT]" | "[MAGIC CIRCLE]" => {
                    s.jump = None;
                    s.circle = kind == SummonKind::Monster && d.tag == "[MAGIC CIRCLE]";
                }
                "[JUMP OUT]" => {
                    let jump = Jump::parse(d, fields, i)?;
                    if kind == SummonKind::Monster {
                        s.jump = Some(jump);
                        s.circle = false;
                    }
                }
                // AF9431 写 8，AF173F 直接到下一项；AF1944..46 创建模式和附加块均为零。
                "[FOLLOW SUMMONER]" if kind == SummonKind::Apc => {}
                other if other == end => return Ok(s),
                _ => s.pos.flag(d, false, reader)?,
            }
        }
        // AF596D 在文件尾仍提交当前召唤。
        Ok(s)
    }
    /// AEC00D、AF186D 对被动对象用声明等级；其他对象以当前等级为基准。
    pub fn resolve(
        self,
        me: Candidate,
        target: Candidate,
        rng: &mut SeededRandom,
    ) -> Result<SpawnSummon> {
        let index = self.index.draw(rng).try_into()?;
        let delta = if matches!(target.kind, Kind::Passive(_)) {
            0
        } else {
            target.level
        };
        let level = match self.kind {
            SummonKind::Monster => self.level.wrapping_add(delta).max(1),
            SummonKind::Apc => self.level.max(1).wrapping_add(delta),
        };
        let team = self.summon_team(me.team, target.team);
        let (position, right) = self.pos.resolve(me, target, rng, Some(self.kind));
        Ok(SpawnSummon {
            index,
            level,
            kind: self.kind,
            team,
            duration: self.duration,
            circle: self.circle,
            jump: self.jump.map(|j| j.draw(rng)),
            position,
            right,
        })
    }
}

#[derive(Debug, Clone)]
pub struct SpawnSummon {
    pub index: u32,
    pub level: i32,
    pub kind: SummonKind,
    pub team: i32,
    pub duration: i32,
    pub circle: bool,
    pub jump: Option<JumpOut>,
    pub position: [i32; 3],
    pub right: bool,
}
