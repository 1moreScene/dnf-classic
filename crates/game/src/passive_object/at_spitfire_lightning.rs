//! 665940 的附加对象 4Eh。22279 与附着目标共用待结算的接触，受体控制席经原 13h 通知执行。
use crate::global::animation::ProcAnimation;
use super::*;
use crate::character::active_status::{ActiveStatuses, StatusLayer};
use crate::combat::direct::DirectContacts;
use std::sync::Weak;

/// 每个 22279 独立持有本次命中资格，受体保存弱引用，注销和换房不会让复用的编号误触发。
#[derive(Default)]
pub(super) struct Lightning {
    pending: Weak<DirectContacts>,
    clip: std::sync::OnceLock<EffectClip>,
}

impl ObjectWorld {
    /// 663760、664396 按实际父、子实例建立引用，先于本批 15h 的网络编号重分配。
    pub(super) fn link_emp_lightning(&mut self, parent: u32, child: u32) -> Result<()> {
        let contacts = Arc::new(DirectContacts::default());
        let link = Arc::new(Lightning { pending: Arc::downgrade(&contacts), ..Default::default() });
        let p = self
            .instances
            .iter_mut()
            .find(|o| o.id == parent && o.definition.index == 22278)
            .context("EMP parent missing")?;
        p.emp_links = Some(link.clone());
        let o = self
            .instances
            .iter_mut()
            .find(|o| o.id == child && o.definition.index == 22279)
            .context("EMP lightning missing")?;
        o.emp_links = Some(link);
        o.direct_contacts = Some(contacts);
        Ok(())
    }
}

impl PassiveObject {
    /// 5D31AC 排除 CNEmpLightningHit 的全部实例。此对象没有普通 ANI 判交。
    pub fn emp_lightning_hit(&self) -> bool {
        matches!(self.definition.class, factory::Class::CNEmpLightningHit(_))
    }

}

pub(crate) struct Attachment {
    source: Weak<Lightning>,
    target: Identity,
    start: i32,
    duration: i32,
    last: i32,
    interval: i32,
    remaining: u8,
    pub(crate) layer: Option<StatusLayer>,
}

impl Drop for Attachment {
    /// 受体死亡、附加到期或换房时撤销尚未发出的直击。
    fn drop(&mut self) {
        if let Some(source) = self.source.upgrade()
            && let Some(pending) = source.pending.upgrade()
        {
            pending.clear(self.target);
        }
    }
}

impl Attachment {
    /// 5D3070、5D30FF 使用受体前景、主体原点和独立动画时钟。
    pub(crate) fn advance(&mut self, a: &Archive, now: i32) -> Result<()> {
        if self.remaining == 0 {
            self.layer = None;
            return Ok(());
        }
        if self.layer.is_none() {
            let Some(source) = self.source.upgrade() else {
                return Ok(());
            };
            // 同一母弹附着多个目标时只解码一次 ANI，每个目标仍有独立的动画时钟。
            if source.clip.get().is_none() {
                let _ = source.clip.set(EffectClip::load(
                    a,
                    "character/gunner/effect/animation/empstorm/effect_emp_lightning.ani",
                )?);
            }
            let clip = source.clip.get().context("missing EMP attachment clip")?;
            self.layer = Some(StatusLayer {
                owner: None,
                path: clip.path.to_owned(),
                animation: clip.start(self.start)?,
                height_rate: None,
                attachment_layer: None,
                back: false,
            });
        }
        if let Some(layer) = &mut self.layer {
            ProcAnimation(&mut layer.animation, now)?;
        }
        Ok(())
    }
    /// 最后一次手动接触仍由受体结算；等待这次 13h 时不再显示动画或接受下一次触发。
    fn alive(&self, now: i32) -> bool {
        now.wrapping_sub(self.start) < self.duration
            && self.source.upgrade().is_some_and(|l| {
                self.remaining > 0 || l.pending.upgrade().is_some_and(|p| p.contains(self.target))
            })
    }
}

impl ActiveStatuses {
    /// 664330…6643EF 只对活动受体附着，等级、间隔和次数均沿用实际出生时的快照。
    pub(crate) fn attach_emp(&mut self, o: &PassiveObject, target: Identity, now: i32) {
        let Some((_, limit, interval, duration)) = o.emp_lightning() else {
            return;
        };
        let Some(link) = &o.emp_links else { return };
        let source = Arc::downgrade(link);
        if !self.emp.iter().any(|e| e.source.ptr_eq(&source)) {
            self.emp.push(Attachment {
                source,
                target,
                start: now,
                duration: duration.into(),
                last: -1,
                interval: interval.into(),
                remaining: limit,
                layer: None,
            });
        }
    }

    /// 5D3170…5D32AF 的 +24 仅对非 STUCK 被动对象触发，排除雷击自身和 46002。
    pub(crate) fn emp_object_hit(
        &mut self,
        index: u32,
        now: i32,
        [x, y, z]: [i32; 3],
        height: i32,
    ) {
        if self.emp.is_empty() || matches!(index, 22279 | 46002) {
            return;
        }
        for e in &mut self.emp {
            let elapsed = now.wrapping_sub(e.start);
            if e.remaining == 0
                || elapsed >= e.duration
                || elapsed < e.last.wrapping_add(e.interval)
            {
                continue;
            }
            if let Some(source) = e.source.upgrade()
                && let Some(pending) = source.pending.upgrade()
            {
                let contact = crate::global::attack::GetActObjectOffsetBoundRect([x, y, z], [0, 0, height / 2]);
                self.direct_requests.push(pending.add(e.target, contact, [false,true]));
                e.last = elapsed;
                e.remaining -= 1;
                if e.remaining == 0 {
                    e.layer = None;
                }
            }
        }
    }

    /// 独立于普通感电的 0E 槽，时长结束或来源销毁后注销。
    pub(crate) fn expire_emp(&mut self, now: i32) {
        self.emp.retain(|e| e.alive(now));
    }
}
