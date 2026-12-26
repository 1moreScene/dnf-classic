//! 69B240 非 CNMage 来源的五个 WORD，保留第一项但只消费后四项。
use super::*;

pub(crate) struct Parameters {
    pub data: [u8; 10],
    pub(super) path: Arc<ParticleDocument>,
    pub(super) scale: f32,
    pub explosion: [u8; 4],
    contacts: Vec<[i32; 6]>,
}

impl Parameters {
    /// 69ADA0 的初速 320 与 PTL 相同。69AE5E 先乘单精度常量再向零截断。
    pub(crate) fn load(
        pvf: &Archive,
        def: &ObjectDefinition,
        words: [u16; 5],
    ) -> Result<Arc<Self>> {
        let mut path =
            (*moving::load_motion(pvf, "character/mage/particle/launchjol.ptl")?).clone();
        path.life = Some(words[1].into());
        let mut data = [0; 10];
        for (pair, v) in data.chunks_exact_mut(2).zip(words) {
            pair.copy_from_slice(&v.to_le_bytes());
        }
        let explosion = explosion_data(words[4], words[2]);
        let factory::Class::LaunchJol { moving, .. } = &def.class else {
            anyhow::bail!("missing CNLaunchJOL motion")
        };
        let scale = f32::from(words[3]) * 0.001;
        let mut clip = (*moving.clip).clone();
        clip.scale_boxes(scale);
        // 69B0B0 允许弹心，69B030 允许移动 ANI 的命中交集中心。只保留不同的局部框。
        let mut contacts = vec![[0; 6]];
        for bounds in clip.frames.into_iter().flat_map(|frame| frame.attack_boxes) {
            if !contacts.contains(&bounds) {
                contacts.push(bounds);
            }
        }
        Ok(Arc::new(Self {
            data,
            path: Arc::new(path),
            scale,
            explosion,
            contacts,
        }))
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
}

impl PassiveObject {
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

    /// 69B0B0 在运动终止时以当前位置补发，两个入口共用 +894。
    pub(crate) fn take_jol_explosion(&mut self) -> Option<Explosion> {
        let spec = self.jol.as_ref()?;
        if !self.native_controls() || self.contact_created || self.particle.is_none() {
            return None;
        }
        let position = self
            .jol_contact
            .take()
            .or_else(|| self.dead.then(|| self.position()))?;
        let factory::Class::LaunchJol { explosion, .. } = &self.definition.class else {
            return None;
        };
        self.contact_created = true;
        Some(Explosion {
            position,
            right: self.motion.right,
            definition: explosion.clone(),
            data: spec.explosion,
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
