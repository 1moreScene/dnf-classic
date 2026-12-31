//! CNSunkenRock 的 6BE760/6BE570/6BE4F0，三份 OBJ 共用原类和创建者分派。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::IsBoss;
use super::*;
use native_rtti::Class;

pub(super) struct Resources {
    back: AttachedClip,
    attacks: Vec<AttackInfo>,
    explosion: Arc<ObjectDefinition>,
}

#[derive(Default)]
pub(super) struct Instance {
    selected: bool,
    stone: bool,
    expected: bool,
}

impl ObjectWorld {
    /// 6BE570 的四个静止创建可先于观察者的结束帧或 17 抵达，按原来源和四个坐标各验收一次。
    pub(crate) fn expect_sunken_children(&mut self) {
        for o in &mut self.instances {
            if !o.remote || o.sunken.as_ref().is_none_or(|s| s.expected) {
                continue;
            }
            let Some(parent) = o.native_monster_creator() else {
                continue;
            };
            if native_rtti::sunken_rock(parent.index) != Some(Class::CNMasterDogri)
                || !IsBoss(parent.role)
            {
                continue;
            }
            let Some(network) = o.peer_id.map(|id| id[0]) else {
                continue;
            };
            let factory::Class::CNSunkenRock(r) = &o.definition.class else {
                continue;
            };
            let [x, y, z] = o.position();
            for dz in [30, 60, 90, 120] {
                self.expected_removals.push(lifecycle::RemovalChild::native(
                    Creation {
                        source: parent.identity,
                        definition: r.explosion.clone(),
                        position: [x, y, z + dz],
                        right: o.motion.right,
                        level: 0,
                    },
                    network,
                ));
            }
            o.sunken.as_mut().unwrap().expected = true;
        }
    }
}

pub(crate) struct Creation {
    pub source: Identity,
    pub definition: Arc<ObjectDefinition>,
    pub position: [i32; 3],
    pub right: bool,
    pub level: i32,
}

impl Resources {
    /// 6BE760 挂 ETC 0 的 -101 层；6BE570 从原 ETC ATK 表选择，缺槽保持空攻击。
    pub(super) fn load(
        pvf: &Archive,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            back: AttachedClip::load(
                pvf,
                owner,
                doc.motions.first().context("missing sunken ground")?,
                0,
                -101,
            )?,
            attacks: doc
                .attacks
                .iter()
                .map(|name| {
                    let path = relative(owner, name)?;
                    AttackInfo::from_script(&pvf.read(&path)?).with_context(|| path)
                })
                .collect::<Result<_>>()?,
            explosion: Arc::new(ObjectDefinition::load(pvf, 30056)?),
        }))
    }
}

impl PassiveObject {
    /// 创建参数先经 BC7400 写入本实例攻击力，附层和创建声音各初始化一次。
    pub(super) fn start_sunken(&mut self) -> Result<()> {
        let factory::Class::CNSunkenRock(r) = &self.definition.class else {
            return Ok(());
        };
        self.attached.push(r.back.start(self.motion.spawn.at, 0.)?);
        if let Some(attack) = &mut self.attack {
            SetCurrentAttackPower(
                attack,
                factory::level_value(&self.definition.document.int_data, self.level, 1) as f32,
            );
        }
        self.sunken = Some(Instance::default());
        self.class_sound("DOLL_STONE_READY");
        Ok(())
    }

    /// 第一次 +194 在基类前选择 ATK；6BE570 的三种类型顺序由完整工厂的 RTTI 域提供。
    pub(super) fn prepare_sunken(&mut self) {
        let Some(state) = &self.sunken else { return };
        if state.selected {
            return;
        }
        let parent = self
            .native_monster_creator()
            .and_then(|c| native_rtti::sunken_rock(c.index));
        if let Some(class) = parent {
            let slot = match class {
                Class::CNSteelMaster => 0,
                Class::CNClayMaster => 1,
                Class::CNMasterDogri => 2,
            };
            let factory::Class::CNSunkenRock(r) = &self.definition.class else {
                return;
            };
            self.attack = r.attacks.get(slot).cloned();
            if let Some(attack) = &mut self.attack {
                SetCurrentAttackPower(
                    attack,
                    factory::level_value(&self.definition.document.int_data, self.level, 1) as f32,
                );
            }
        }
        self.sunken.as_mut().unwrap().selected = true;
    }

    /// 6BE570 先推进基类，再检查第六帧之后的声音及结束位；四个爆炸归属原怪物。
    pub(super) fn advance_sunken(&mut self) -> Result<()> {
        let Some(state) = &self.sunken else {
            return Ok(());
        };
        let frame = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a));
        if !state.stone && frame.is_some_and(|f| f > 6) {
            self.sunken.as_mut().unwrap().stone = true;
            self.class_sound("DOLL_STONE");
        }
        if self.dead || !self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            return Ok(());
        }
        let controls = !self.remote || self.peer_id.is_none();
        if controls
            && let Some(parent) = self.native_monster_creator()
            && native_rtti::sunken_rock(parent.index) == Some(Class::CNMasterDogri)
            && IsBoss(parent.role)
        {
            let factory::Class::CNSunkenRock(r) = &self.definition.class else {
                unreachable!()
            };
            let [x, y, z] = self.position();
            for dz in [30, 60, 90, 120] {
                self.native_children.push(Creation {
                    source: parent.identity,
                    definition: r.explosion.clone(),
                    position: [x, y, z + dz],
                    right: self.motion.right,
                    level: 0,
                });
            }
        }
        self.class_sound("TRAP_STONE_BREAK");
        if controls {
            self.destroy()?;
        }
        Ok(())
    }

    /// 6BE4F0 只在前景阶段为 Dogri 的落石另绘一次 50FFFFFF；不复制物件或攻击框。
    pub fn native_overlay(&self) -> Option<[u8; 4]> {
        (self.sunken.is_some()
            && self
                .native_monster_creator()
                .is_some_and(|c| native_rtti::sunken_rock(c.index) == Some(Class::CNMasterDogri)))
        .then_some([255, 255, 255, 80])
    }
}
