//! 69B240 按创建者区分法师的蓄力参数与雕像的五个 WORD，两者共用运动、绘制和爆炸。
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;

pub(crate) struct Parameters {
    pub data: [u8; 10],
    pub(super) path: Arc<ParticleDocument>,
    pub(super) scale: f32,
    pub explosion: [u8; 4],
    pub(super) limits: [i32; 2],
    pub(super) fixed: i32,
    pub(super) mage: bool,
    contacts: Vec<[i32; 6]>,
}

impl Parameters {
    /// 69ADA0 的初速 320 与 PTL 相同。69AE5E 先乘单精度常量再向零截断。
    pub(crate) fn load(
        _pvf: &Archive,
        def: &ObjectDefinition,
        words: [u16; 5],
    ) -> Result<Arc<Self>> {
        let factory::Class::LaunchJol { path, .. } = &def.class else {
            anyhow::bail!("missing CNLaunchJOL motion")
        };
        let mut path = path.as_ref().clone();
        path.life = Some(words[1].into());
        let mut data = [0; 10];
        for (pair, v) in data.chunks_exact_mut(2).zip(words) {
            pair.copy_from_slice(&v.to_le_bytes());
        }
        let explosion = explosion_data(words[4], words[2]);
        Self::new(
            def,
            Self {
                data,
                path: Arc::new(path),
                scale: f32::from(words[3]) * 0.001,
                explosion,
                limits: [15, 0],
                fixed: 0,
                mage: false,
                contacts: Vec::new(),
            },
        )
    }

    /// 从移动 ANI 的实际缩放框建立 09h 运动验证范围，保持原缓存模板不变。
    fn new(def: &ObjectDefinition, mut value: Self) -> Result<Arc<Self>> {
        let factory::Class::LaunchJol { moving, .. } = &def.class else {
            anyhow::bail!("missing CNLaunchJOL motion")
        };
        let scale = value.scale;
        let mut clip = (*moving.clip).clone();
        clip.scale_boxes(scale);
        // 69B0B0 允许弹心，69B030 允许移动 ANI 的命中交集中心。只保留不同的局部框。
        let mut contacts = vec![[0; 6]];
        for bounds in clip.frames.into_iter().flat_map(|frame| frame.attack_boxes) {
            if !contacts.contains(&bounds) {
                contacts.push(bounds);
            }
        }
        value.contacts = contacts;
        Ok(Arc::new(value))
    }

    /// LaunchJOL.ptl 只有匀速 X 轴，09h 水平旋转后各坐标仍单调。沿原 PTL 二分寿命内
    /// 的整数毫秒，要求同一时刻三个轴都能包含爆点，不依赖两席当前的帧差。
    fn reaches(&self, motion: &ParticleMotion, doc: &ParticleDocument, point: [i32; 3]) -> bool {
        let life = doc.life.unwrap_or_default();
        if life <= 0 {
            return false;
        }
        let sample = |age: i32| {
            let mut sample = ParticleMotion::new(motion.spawn, motion.right);
            sample
                .advance(doc, motion.spawn.at.wrapping_add(age))
                .ok()?;
            Some(sample.position.map(round_coordinate))
        };
        let Some(end) = sample(life - 1) else {
            return false;
        };
        let start = motion.spawn.position.map(round_coordinate);
        self.contacts.iter().any(|&bounds| {
            let area =
                crate::collision::CollisionBox::from_bounds(bounds).in_world([0; 3], motion.right);
            let (mut lo, mut hi) = (0, life);
            while lo < hi {
                let age = (lo + hi) / 2;
                let Some(pos) = sample(age) else { return false };
                let outside = (0..3).find_map(|i| {
                    let first = pos[i] + area.origin[i] as i32;
                    let last = first + area.size[i] as i32;
                    (!(first..=last).contains(&point[i]))
                        .then_some((point[i] > last) == (end[i] >= start[i]))
                });
                match outside {
                    Some(true) => lo = age + 1,
                    Some(false) => hi = age,
                    None => return true,
                }
            }
            false
        })
    }
}

/// 69AE40 的爆炸半径与加成由装备和带参数两条路径共用。
pub(super) fn explosion_data(size: u16, bonus: u16) -> [u8; 4] {
    let scale =
        crate::numeric::truncate_i32(f64::from(size) * f64::from(f32::from_bits(0x3d75_c290)))
            as u16;
    let [lo, hi] = scale.to_le_bytes();
    let [a, b] = bonus.to_le_bytes();
    [lo, hi, a, b]
}

pub(crate) struct Explosion {
    pub position: [i32; 3],
    pub right: bool,
    pub definition: Arc<ObjectDefinition>,
    pub data: [u8; 4],
    pub(super) fixed: i32,
    pub(super) mage: bool,
    pub(super) owner: Option<Identity>,
    pub(super) network: Option<u16>,
}

impl PassiveObject {
    /// 69B240 的角色分支只读 6/10 字节。先以未修正的百分比归一化固定攻击，再应用火属性精通。
    pub(super) fn install_mage_jol(
        &mut self,
        source: &crate::character::runtime::CharacterRuntime,
        modifier: &mut crate::skill::SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        let mut reader = dnf_protocol::Reader::new(data);
        let fraction = i32::from(reader.u16()?);
        let speed = i32::from(reader.u16()?);
        let aim = i32::from(reader.u16()?);
        let pitch = if data.len() == 10 {
            reader.u32()? as i32
        } else {
            0
        };
        reader.finish()?;
        ensure!((0..=1000).contains(&fraction), "invalid LaunchJOL charge");
        let skill = GetSkill(&source.skills, crate::jobs::constants::mage::LAUNCH_JOL).context("missing LaunchJOL")?;
        let rank = self.level;
        let interpolate =
            |a: i32, b: i32| crate::random::interpolate_range(a as f32, b as f32, fraction, 1000);
        let mut level = |col| {
            interpolate(
                GetLevelData(skill, col, rank, Some(modifier)),
                GetLevelData(skill, col + 1, rank, Some(modifier)),
            )
        };
        let scale = (level(4) * f64::from(0.001_f32)) as f32;
        let life = crate::numeric::truncate_i32(level(2));
        let size = crate::numeric::truncate_i32(level(6));
        let mut damage = |col, fixed| {
            crate::numeric::truncate_i32(interpolate(
                skill.damage_data(col, rank, fixed, Some(modifier)),
                skill.damage_data(col + 1, rank, fixed, Some(modifier)),
            ))
        };
        let percent = damage(0, false);
        let fixed = crate::skill::normalized_power(percent, damage(8, true))
            .context("invalid LaunchJOL percentage")?;
        let bonus = crate::skill::SkillSource {
            skills: &source.skills,
            modifier,
        }
        .element_mastery(0, 15, percent.wrapping_sub(100));
        let factory::Class::LaunchJol { path, .. } = &self.definition.class else {
            anyhow::bail!("missing CNLaunchJOL trajectory")
        };
        let mut path = path.as_ref().clone();
        path.life = Some(life);
        crate::global::particle::SetSpeedToMoveParticle(&mut path, 0, speed);
        path.rotation[1] = pitch;
        let spec = Parameters::new(
            &self.definition,
            Parameters {
                data: [0; 10],
                path: Arc::new(path),
                scale,
                fixed,
                mage: true,
                explosion: explosion_data(size as u16, bonus as u16),
                limits: [aim, if pitch == 0 { 0 } else { aim }],
                contacts: Vec::new(),
            },
        )?;
        self.install_jol(spec)?;
        // DC4A54 用于起手，进入移动后 69BA69 重新按实际 PTL 的水平角与俯仰角投影。
        self.rotate_motion(Some(pitch as f32 * f32::from_bits(0x3c8e_e7a7)));
        Ok(())
    }

    /// 94500B 在本体及副本创建后安装参数，不污染缓存的 ANI。
    pub(crate) fn install_jol(&mut self, spec: Arc<Parameters>) -> Result<()> {
        self.scale_motion(spec.scale)?;
        self.jol = Some(spec);
        Ok(())
    }

    /// 69B030 在非 STUCK 时记录实际碰撞中心，后续销毁不能改写。
    pub(crate) fn jol_hit(&mut self, stuck: bool, contact: crate::collision::CollisionBox) {
        if !stuck && self.jol.is_some() && self.native_controls() && !self.contact_created {
            self.jol_contact.get_or_insert(contact.center());
        }
    }

    /// 69B0B0 的 +288 仅在运动碰撞时记录角色弹体坐标，纯寿命耗尽和外部删除不冒充命中。
    pub(super) fn jol_move_collision(&mut self) {
        if self.jol.as_ref().is_some_and(|p| p.mage)
            && self.native_controls()
            && !self.contact_created
        {
            let position = self.position();
            self.jol_contact.get_or_insert(position);
        }
    }

    /// 69AE40 对两个入口共用 +894。雕像继续使用原有的终点处理。
    pub(crate) fn take_jol_explosion(&mut self) -> Option<Explosion> {
        let spec = self.jol.as_ref()?;
        if !self.native_controls() || self.contact_created || self.particle.is_none() {
            return None;
        }
        let position = self
            .jol_contact
            .take()
            .or_else(|| (self.dead && !spec.mage).then(|| self.position()))?;
        let factory::Class::LaunchJol { explosion, .. } = &self.definition.class else {
            return None;
        };
        self.contact_created = true;
        Some(Explosion {
            position,
            right: self.motion.right,
            definition: explosion.clone(),
            data: spec.explosion,
            fixed: spec.fixed,
            mage: spec.mage,
            network: self.peer_id.map(|id| id[0]),
            owner: match self.master {
                Some(Key::Character(id)) => Some(id),
                _ => self.owner,
            },
        })
    }

    /// 只允许未消费的同向父弹在已核对的 09h 轨迹上产生一次爆炸。
    pub(crate) fn accepts_jol_explosion(&self, position: [i32; 3], data: [u8; 4]) -> bool {
        self.remote
            && !self.dead
            && !self.contact_created
            && self
                .jol
                .as_ref()
                .zip(self.particle.as_ref())
                .is_some_and(|(spec, doc)| {
                    spec.explosion == data && spec.reaches(&self.motion, doc, position)
                })
    }
    /// 只有通过发送席和包体检查的子物件才占用父弹的一次机会。
    pub(crate) fn mark_jol_explosion(&mut self) -> Option<Arc<ObjectDefinition>> {
        let factory::Class::LaunchJol { explosion, .. } = &self.definition.class else {
            return None;
        };
        self.contact_created = true;
        Some(explosion.clone())
    }
}
