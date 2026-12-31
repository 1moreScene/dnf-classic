/// 快捷道具耗尽的APC仍须投影主动技能能力，空道具槽不能使共用附加对象失去消费者。
#[test]
fn noirpera_fighter_empty_items_common_projection()->Result<()> {
    let pvf=crate::test_archive()?;
    let mut p=PlayerCharacter::load_job(&pvf,1,[0.;3],0,0,60,2)?;
    p.runtime.network_identity=Some([0x111,10000]);
    let mut items=QuickItems::default();
    let base=p.runtime.attributes.integer("[jump power]")?;
    p.runtime.common_skills.timed_change(175,0,1000,crate::global::status::CreateChangeStatus(
        8,
        false,
        50.,
    ));
    items.advance(&mut p,100,&pvf,0)?;
    assert_eq!(p.runtime.attributes.integer("[jump power]")?,base+50);
    items.advance(&mut p,100,&pvf,1)?;
    assert_eq!(p.runtime.attributes.integer("[jump power]")?,base+50);
    p.runtime.common_skills.remove_effect(175);
    items.advance(&mut p,100,&pvf,2)?;
    assert_eq!(p.runtime.attributes.integer("[jump power]")?,base);
    Ok(())
}

impl QuickItems {
    /// 核对 APC 表中确实含有投掷动作。
    pub(super) fn throws(&self) -> bool {
        self.slots.iter().flatten().any(|s| s.projectile.as_ref().is_some_and(|o| CastingStyle::from_native(o.style) != CastingStyle::Normal))
    }
}
