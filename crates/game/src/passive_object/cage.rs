//! 60A0C0 的牢笼。飞行、耐久和删除仍使用被动对象世界。
use crate::global::animation::ProcAnimation;
use super::*;

pub(super) struct Cage {
    back: EffectClip,
    front: AttachedClip,
    durability: [i32; 2],
}

pub(super) struct Binding {
    target: Identity,
    origin: [i32; 3],
}

impl Cage {
    /// 62395D 构造独立背面，OBJ 的第一条 ETC 在捕获后作为前面。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Self> {
        let &[a, b, ..] = d.int_data.as_slice() else {
            anyhow::bail!("missing cage HP")
        };
        Ok(Self {
            back: EffectClip::load(pvf, "passiveobject/mapobject/trap/animation/cageback.ani")?,
            front: AttachedClip::load(
                pvf,
                owner,
                d.motions.first().context("missing cage front")?,
                0,
                0,
            )?,
            durability: [a, b],
        })
    }
}

impl PassiveObject {
    /// 62378C 以等级减一在 98 个区间内插值。零级使用原插值器的下界。
    pub(super) fn cage_max(&self) -> Option<i32> {
        let factory::Class::Cage(p) = &self.definition.class else {
            return None;
        };
        let [a, b] = p.durability;
        Some(crate::random::interpolate_range(a as f32, b as f32, self.level - 1, 98) as i32)
    }
    /// 62376E 取本房间 DGN +B8，15h 的工厂参数仍是零。
    pub(crate) fn set_cage_basis(&mut self, basis: i32) {
        self.level = basis.max(1);
        self.hp = self.cage_max();
    }
    /// 6239CB 每个牢笼只建立一个背面，521B70 的位置差独立于前面的切换。
    pub(crate) fn advance_cage_back(&mut self, now: i32) -> Result<()> {
        let factory::Class::Cage(c) = &self.definition.class else {
            return Ok(());
        };
        let [x, y, z] = self.position();
        if let Some(back) = self.scene_effects.first_mut() {
            back.position = [x, y - 2, z - 2];
            ProcAnimation(&mut back.animation, now)?;
        } else {
            self.scene_effects.push(c.back.CreateDrawOnlyObject(
                now,
                [x, y - 2, z - 2],
                self.motion.right,
            )?);
        }
        Ok(())
    }
    /// 下落时仅开攻击，第一次捕获后再开放受击。
    pub(super) fn start_cage(&mut self) -> Result<()> {
        self.hp = self.cage_max();
        self.damage_box_enabled = false;
        Ok(())
    }
    /// 623830 保存原坐标并撤下攻击，不能在同一帧接纳第二个对象。
    pub(crate) fn bind_cage(
        &mut self,
        target: Identity,
        origin: [i32; 3],
        now: i32,
    ) -> Result<bool> {
        let definition = self.definition.clone();
        let factory::Class::Cage(c) = &definition.class else {
            return Ok(false);
        };
        if self.dead || !self.attack_enabled || self.cage.is_some() {
            return Ok(false);
        }
        self.install_motion(c.front.path.clone(), Some(c.front.clip.clone()), now)?;
        self.attack_enabled = false;
        self.damage_box_enabled = true;
        self.cage = Some(Box::new(Binding { target, origin }));
        Ok(true)
    }
    /// 7FEF50 的占用检查以活动对象身份为单位。
    pub(crate) fn cage_target(&self) -> Option<Identity> {
        self.cage.as_ref().filter(|_| !self.dead).map(|b| b.target)
    }
    /// 623647 在注销时回到捕获位置，延迟到物件世界处理完删除后使用。
    pub(crate) fn cage_origin(&self) -> Option<[i32; 3]> {
        self.cage.as_ref().map(|b| b.origin)
    }
    /// 623A25、623A75 首次保持目标高度，之后只在目标超过笼顶或牢笼落地时校正。
    pub(crate) fn cage_position(&self, current: [i32; 3], first: bool) -> Option<[i32; 3]> {
        let [x, y, h] = self.position();
        if first {
            Some([x, y - 1, current[2]])
        } else if h == 0 || current[2] > h {
            Some([x, y - 1, h])
        } else {
            None
        }
    }
}
