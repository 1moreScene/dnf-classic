//! 5F9220 CNElementalShower。落下、着地、爆炸共用一个网络对象和两套独立判定。
use crate::global::animation::{GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use crate::global::attack::{SetCurrentAttackPower, SetCurrentAttackeDamageAct};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetZPos;
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

impl ObjectWorld {
    /// 7502FD 在准备阶段重置本客户端的交替位。单独运行的角色也拥有自己的时钟。
    pub(crate) fn reset_shower_shake(&mut self) {
        self.shower_shake
            .get_or_insert_with(Default::default)
            .store(true, Ordering::Relaxed);
    }

    /// 5F957B 与 5F95C9 读写同一字节。首个本地角色与同屏其他角色、APC 共用，独立回放分开。
    pub(crate) fn share_shower_shake(&mut self, other: &mut Self) {
        let gate = self.shower_shake.get_or_insert_with(Default::default);
        if let Some(active) = &other.shower_shake {
            if Arc::ptr_eq(gate, active) {
                return;
            }
            if active.load(Ordering::Relaxed) {
                gate.store(true, Ordering::Relaxed);
            }
        }
        other.shower_shake = Some(gate.clone());
    }
}

pub(in crate::passive_object) struct ShowerDefinition {
    drop: AttachedClip,
    explosion: AttachedClip,
    glow: AttachedClip,
    attack: AttackInfo,
}

pub(in crate::passive_object) struct Shower {
    pub(super) finisher: bool,
    scale: f32,
    damage: u32,
    shake: Option<[i32; 2]>,
    landed: bool,
    exploded: bool,
    trails: Vec<Trail>,
}

struct Trail {
    offset: [i32; 2],
    image: usize,
    delay: i32,
}

impl ShowerDefinition {
    /// 5F9650 切换 ETC1 主体和 ETC2 光效，落下时附带 ETC0，攻击来自 ETC ATK0。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Arc<Self>> {
        ensure!(
            d.motions.len() == 3 && d.attacks.len() == 1,
            "invalid ElementalShower slots"
        );
        let clip = |n: usize, layer| AttachedClip::load(a, owner, &d.motions[n], 0, layer);
        let attack = ResourceCheck {
            strict: true,
            ..Default::default()
        }
        .attack(a, &relative(owner, &d.attacks[0])?)?
        .context("missing ElementalShower ATK")?;
        Ok(Arc::new(Self {
            drop: clip(0, -1)?,
            explosion: clip(1, 0)?,
            glow: clip(2, -1)?,
            attack,
        }))
    }
}

impl PassiveObject {
    /// 5F9780 接收 DWORD、WORD、BYTE。四个 ANI 按同一比例放大，末轮只把爆炸改为倒地。
    pub(in crate::passive_object) fn install_shower(
        &mut self,
        data: &[u8],
        shake: Option<[i32; 2]>,
    ) -> Result<()> {
        let factory::Class::CNElementalShower(d) = &self.definition.class else {
            return Ok(());
        };
        let mut bytes = dnf_protocol::Reader::new(data);
        let damage = bytes.u32()?;
        let scale = f32::from(bytes.u16()?) * 0.01;
        let flag = bytes.u8()?;
        bytes.finish()?;
        ensure!(flag <= 1 && scale > 0., "invalid ElementalShower data");
        let mut layer = d.drop.start(self.motion.spawn.at, 0.)?;
        // 5ECACF 不自动卸下，5F963A 将其取回并按 5F96C0 再次安装。
        layer.clock.detach_on_finish = false;
        layer.scale = scale;
        self.attached.push(layer);
        self.attack
            .as_mut()
            .context("missing ElementalShower attack")?
            .damage = self.level as f32;
        self.scale_motion(scale)?;
        self.mage_shower = Some(Box::new(Shower {
            finisher: flag == 1,
            scale,
            damage,
            shake,
            landed: false,
            exploded: false,
            trails: Vec::new(),
        }));
        Ok(())
    }

    /// 5F993A..5F99EF 按创建时画质抽取 0、2 或 4 个虚影，格号经 1、3、2、0 映射。
    pub(crate) fn shower_trails(
        &mut self,
        quality: usize,
        mut random: impl FnMut() -> u32,
        mut choose: impl FnMut(u32) -> usize,
    ) {
        let Some(state) = self.mage_shower.as_mut().filter(|s| !s.finisher) else {
            return;
        };
        for _ in 0..[0, 2, 4][quality.min(2)] {
            let offset = [(random() % 200) as i32 - 100, (random() % 100) as i32 - 50];
            let image = [1, 3, 2, 0][choose(random())];
            state.trails.push(Trail {
                offset,
                image,
                delay: (random() % 1000) as i32,
            });
        }
    }

    /// 5F92B0 的前后两遍按 Y 符号分组，独立于攻击盒。
    pub fn shower_images(
        &self,
        now: i32,
        front: bool,
    ) -> impl Iterator<Item = (usize, [i32; 2])> + '_ {
        self.mage_shower
            .iter()
            .flat_map(|s| s.trails.iter())
            .filter_map(move |trail| {
                let age = now
                    .wrapping_sub(self.motion.spawn.at)
                    .wrapping_sub(trail.delay);
                if !(0..300).contains(&age) || (trail.offset[1] >= 0) != front {
                    return None;
                }
                let z = GetUniformVelocity(400., 0., age, 300);
                Some((
                    trail.image,
                    [trail.offset[0] - 5, trail.offset[1] - 150 - z],
                ))
            })
    }

    /// 5F9540 以高度零跳到落下第 1 帧，进第 3 帧后改用爆炸物理框，余辉继续原时间线。
    pub(in crate::passive_object) fn advance_shower(
        &mut self,
        now: i32,
        shake_gate: Option<&AtomicBool>,
    ) -> Result<()> {
        let Some(state) = self.mage_shower.as_deref() else {
            return Ok(());
        };
        let factory::Class::CNElementalShower(d) = &self.definition.class else {
            return Ok(());
        };
        if state.exploded {
            if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                self.destroy()?;
            }
            return Ok(());
        }
        let d = d.clone();
        let (finisher, scale, damage) = (state.finisher, state.scale, state.damage);
        if !state.landed && GetZPos(self) == 0 {
            if shake_gate.is_some_and(|gate| gate.fetch_xor(true, Ordering::Relaxed))
                && let Some(shake) = state.shake
            {
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Shake(shake),
                ));
            }
            // 4F87CC、4A6EB1、4A6FF1 会在判交与绘制前采样刚定位的主、附动画。
            let body = self
                .animation
                .as_mut()
                .context("missing ElementalShower body")?;
            body.sample_elapsed(GetFrameStartTime(body, 1), now)?;
            for layer in &mut self.attached {
                layer
                    .clock
                    .sample_elapsed(GetFrameStartTime(&layer.clock, 1), now)?;
            }
            self.mage_shower.as_mut().unwrap().landed = true;
            self.class_sound("R_ASTORM_CRASH");
        }
        if !self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
            .is_some_and(|n| n >= 3)
        {
            return Ok(());
        }
        let mut remnant = self
            .attached
            .pop()
            .context("missing ElementalShower glow")?;
        let mut drop = self
            .animation
            .take()
            .context("missing ElementalShower drop")?;
        let drop_path = self.animation_path().to_owned();
        drop.sample_elapsed(GetFrameStartTime(&drop, 3), now)?;
        remnant
            .clock
            .sample_elapsed(GetFrameStartTime(&remnant.clock, 3), now)?;
        remnant.clock.detach_on_finish = true;
        remnant.layer = -3;
        self.install_motion(
            d.explosion.path.clone(),
            Some(d.explosion.clip.clone()),
            now,
        )?;
        self.scale_motion(scale)?;
        let mut glow = d.glow.start(now, 0.)?;
        glow.scale = scale;
        self.attached.extend([
            glow,
            AttachedAnimation {
                path: drop_path,
                clock: drop,
                offset: [0, 0],
                scale,
                ground: false,
                layer: -2,
            },
            remnant,
        ]);
        let mut attack = d.attack.clone();
        SetCurrentAttackPower(&mut attack, damage as f32);
        if finisher {
            SetCurrentAttackeDamageAct(&mut attack, 2);
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake([5, 500]),
            ));
        }
        self.attack = Some(attack);
        self.history.reset_for_attack();
        self.mage_shower.as_mut().unwrap().exploded = true;
        self.class_sound(
            [
                "ASTORM_EXP_FIRE",
                "ASTORM_EXP_WATER",
                "ASTORM_EXP_DARK",
                "ASTORM_EXP_LIGHT",
            ][(self.definition.index - 23033) as usize],
        );
        Ok(())
    }
}
