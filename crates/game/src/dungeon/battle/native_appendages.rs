//! 86F590、86FC70 的原生范围附加。声明和时钟分开，属性不借用本机角色的装备。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::character::{equipment_effects::AuraActor, native_aura::CNAuraChangeStatusMaster};
use dnf_pvf::equipment::ChangeStatus;

pub(super) struct Parameters {
    radius: i32,
    change: Option<ChangeStatus>,
    motion: Motion,
    pub(super) fire:Option<Arc<super::fire_aura::Definition>>,
}

pub(super) struct Instance {
    aura: Option<CNAuraChangeStatusMaster>,
    layers: AttachedLayers,
    pub(super) fire:Option<super::fire_aura::CNAuraMasterFireResistance>,
}

impl Parameters {
    /// 原工厂的 1051/61426、1052/61427 分别共用 CNVapor 与 CNOvergrowth，不按副本编号分派。
    pub(super) fn load(
        pvf:&Archive,
        id: u16,
        doc: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Option<Box<Self>>> {
        let (radius, change) = match id {
            1050 | 61425 => (300,None),
            1051 | 61426 => (300, Some(crate::global::status::CreateChangeStatus(
                stat::ATTACK_SPEED,
                true,
                doc.field("[int data]")?.integer(0)? as f32,
            ))),
            1052 | 61427 => (doc.field("[int data]")?.integer(7)?, Some(crate::global::status::CreateChangeStatus(
                stat::MP_REGEN,
                false,
                -100.,
            ))),
            _ => return Ok(None),
        };
        let fire=change.is_none();
        Ok(Some(Box::new(Self {
            radius,
            change,
            motion: motion("[etc motion]",if fire{4}else{0})?.context("missing native aura motion")?,
            fire:if fire{Some(super::fire_aura::Definition::load(pvf)?)}else{None},
        })))
    }
}

impl Monster {
    /// +104 的 -2 层属于对象附加，不随主体换招清掉，也不重复借用主体的帧计数。
    pub(super) fn init_native_appendages(&mut self, now: i32) -> Result<()> {
        let Some(p) = &self.data.native_appendages else { return Ok(()) };
        let mut layers = vec![];
        Self::attach_layer(&mut layers, &p.motion, -2, [0; 2], now)?;
        self.native_appendages = Some(Box::new(Instance {
            aura: p.change.clone().map(|change|CNAuraChangeStatusMaster::enemies(p.radius,vec![change])),
            layers,
            fire:p.fire.as_ref().map(|_|Default::default()),
        }));
        Ok(())
    }

    /// 5E4AF0 仅比较队伍；控制席与观察席各自更新范围附加，不另行发送属性变更包。
    pub(super) fn advance_native_appendages(
        &mut self,
        now: i32,
        actors: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        let owner = AuraActor {
            identity: self.identity(),
            position: self.position(),
            team: self.team(),
            excluded: self.hp <= 0 || self.acknowledged,
        };
        if let Some(instance) = &mut self.native_appendages {
            if let Some(aura)=&mut instance.aura {aura.advance(now, owner, actors, out);}
        }
        if let Some(aura) = self.hakudo.as_mut().and_then(|s| s.aura.as_mut()) {aura.advance(now,owner,actors,out);}
        if self.info.monster_index==1042 {self.advance_bishop_aura(now,owner,actors,out);}
    }

    /// 4A8B20 推进独立附层；主体换招不回拨这个时钟。
    pub(super) fn advance_native_appendage_layers(&mut self, now: i32) -> Result<()> {
        if let Some(instance) = &mut self.native_appendages {
            Motion::advance_layers(&mut instance.layers, now)?;
        }
        self.advance_doll_layers(now)?;
        self.advance_contract_layers(now)?;
        Ok(())
    }

    /// 绘制仍消费公共 AttachedAnimation 的锚点、朝向、比例和图层。
    pub fn native_appendage_layers(&self) -> impl Iterator<Item = &(crate::passive_object::AttachedAnimation, [i32; 2])> {
        self.native_appendages.iter().flat_map(|i| &i.layers).chain(self.doll_layers()).chain(self.contract_layers())
    }
}
