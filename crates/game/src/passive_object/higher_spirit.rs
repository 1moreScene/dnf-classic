//! 608A30 / 608950。精灵的雷击与冰柱分别持有独立的主体时钟，特效不参与命中。
use crate::global::object::GetZPos;
use super::*;
use factory::Class;

pub(super) struct Thunder {
    phases: [AttachedClip; 3],
    splash: EffectClip,
}

pub(super) struct Ice {
    pub(super) appear: AttachedClip,
    body: AttachedClip,
    glow: AttachedClip,
    falling: Arc<ParticleDocument>,
    shards: [EffectClip; 2],
}

impl Thunder {
    /// D9A45C +194 按 ETC 原序号替换三次主体，DCE178 为独立地面闪光。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let [a, b, c, ..] = doc.motions.as_slice() else {
            anyhow::bail!("missing CNSpriitHigherLightThunder motions")
        };
        Ok(Box::new(Self {
            phases: [
                AttachedClip::load(pvf, owner, a, 0, 0)?,
                AttachedClip::load(pvf, owner, b, 0, 0)?,
                AttachedClip::load(pvf, owner, c, 0, 0)?,
            ],
            splash: EffectClip::load(
                pvf,
                "passiveobject/monster/spirit/animation/magelighthigherspiritthundersplash.ani",
            )?,
        }))
    }
}

impl Ice {
    /// 6D0420、6D0717 分别安装出现和下落阶段。DCE120 的运动块只在主动画结束时启动。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let [appear, body, glow, ..] = doc.motions.as_slice() else {
            anyhow::bail!("missing CNSpiritHigherWaterIce motions")
        };
        Ok(Box::new(Self {
            appear: AttachedClip::load(pvf, owner, appear, 0, 1)?,
            body: AttachedClip::load(pvf, owner, body, 0, 0)?,
            glow: AttachedClip::load(pvf, owner, glow, 0, 1)?,
            falling: load_motion(
                pvf,
                &relative(owner, "Particle/water_spirit_higher_ice_move.ptl")?,
            )?,
            shards: [
                EffectClip::load(
                    pvf,
                    "passiveobject/monster/spirit/animation/element_water_ice_break_ldodge.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "passiveobject/monster/spirit/animation/element_water_ice_break_none.ani",
                )?,
            ],
        }))
    }
}

impl PassiveObject {
    /// 6CFC20 的浮点加成和 S9 周期；6CF930 立即首发，长帧按实际检查时刻重置。
    pub(crate) fn spike_king_wave(&mut self,bonus:i32,interval:u16,now:i32)->Result<()> {
        ensure!(self.definition.index==30553 && interval>0,"invalid SpikeKing wave");
        self.attack.as_mut().context("missing SpikeKing wave attack")?.damage_bonus=bonus;
        self.hit_reset=Some((now,i32::from(interval),0));
        Ok(())
    }

    /// 6D08EF、6D0A1D 只复制登记时的位置和方向，后续由场景推进，原攻击体可随即注销。
    fn spirit_effect(&self, clip: &EffectClip, now: i32) -> Result<WorldAnimation> {
        let [x, y, _] = self.position();
        let reference = Some(GraphicReference {
            object: GraphicObject::Network(self.local_identity()),
            before: false,
        });
        clip.referenced(now, [x, y, 0], self.motion.right, reference)
    }

    /// 6D0970、6D06D0 均在 4AAE90 之后运行，不重置命中记录或根据释放者重复创建。
    pub(super) fn advance_higher_spirit(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
        finished: bool,
    ) -> Result<()> {
        let definition = self.definition.clone();
        match &definition.class {
            Class::CNSpriitHigherLightThunder(thunder) => {
                if !self.class_emitted {
                    effects.push(self.spirit_effect(&thunder.splash, now)?);
                    self.class_emitted = true;
                }
                if let Some(next) = thunder.phases.get(self.visual_index) {
                    if finished {
                        self.install_motion(next.path.clone(), Some(next.clip.clone()), now)?;
                        self.visual_index += 1;
                    }
                } else if self.native_controls() {
                    // 6D0AAE 只检查活动位和控制权，切进最后一段后的下次更新即申请销毁。
                    self.destroy()?;
                }
            }
            Class::CNSpiritHigherWaterIce(ice) if finished => {
                if !self.class_emitted {
                    self.install_motion(ice.body.path.clone(), Some(ice.body.clip.clone()), now)?;
                    self.attached.push(ice.glow.start(now, 0.)?);
                    let motion =
                        moving::movement(&ice.falling, self.position(), self.motion.right)?;
                    self.install_particle_motion(ice.falling.clone(), &motion, 0, now)?;
                    self.class_emitted = true;
                } else if GetZPos(self) <= 0 {
                    for clip in &ice.shards {
                        effects.push(self.spirit_effect(clip, now)?);
                    }
                    if self.native_controls() {
                        self.destroy()?;
                    }
                    // 6D0952 两端均清活动位，接收席不再提交 17h。
                    self.deactivate();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// +374 在两端消费同一段创建数据，沿用已经安装的 ATK，仅覆盖原对象实际写入的字段。
    pub(super) fn install_warning_data(&mut self, id: u32, data: &[u8]) -> Result<()> {
        let child = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing warning child")?;
        let scalar = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
        let params = match (&child.definition.class, data.len()) {
            // 6CADF0 写定额，6C2170 写伤害加成。精灵王 7F407C 的扩展标记为零。
            (Class::CNIcePillar,2)=>{
                child.attack.get_or_insert_default().damage=f32::from(u16::from_le_bytes(data.try_into()?));
                return Ok(())
            }
            (Class::CNDarkSteelLightning(_),5) if data[4]==0=>{
                child.attack.get_or_insert_default().damage_bonus=scalar(&data[..4]) as i32;
                return Ok(())
            }
            // D9A0C4 +374 → 6D0380、D9A45C +374 → 6D0470，首 DWORD 转为伤害加成。
            (Class::CNSpiritHigherWaterIce(_), 4) | (Class::CNSpriitHigherLightThunder(_), 20) => {
                child
                    .attack
                    .get_or_insert_with(AttackInfo::default)
                    .damage_bonus = scalar(&data[..4]) as i32;
                &data[4..]
            }
            // D50E0C +374 → 6BF0E0，首字节零跳过角色身份和技能引用段。
            (Class::ThunderBolt(_), 17) if data[0] == 0 => &data[1..],
            _ => {
                child.pending_source_parameters = Some(data.to_vec());
                return Ok(());
            }
        };
        if !params.is_empty() {
            // 6D052C…6D0675、6BF205…6BF347 依次重写首异常槽以及清空后重新写入的单个参数。
            let status = &mut child
                .attack
                .get_or_insert_with(AttackInfo::default)
                .active_status[0];
            status.probability = scalar(&params[..4]);
            status.level = scalar(&params[4..8]) as i32;
            status.duration = scalar(&params[8..12]) as i32;
            status.parameters = vec![scalar(&params[12..]) as i32];
        }
        Ok(())
    }
}
