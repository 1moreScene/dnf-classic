/// 用两个职业的已学通知和真实图标检验生产入口，不向背包添加第二份设计图。
#[test]
fn common_skill_production_window() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    for (job, recipe) in [(2, 2600149u32), (4, 2600083)] {
        let mut ui = GameUi::default();
        ui.data.current = Some(dnf_protocol::player::CurrentCharacterInfo {
            actor_id: 1,
            job: 0,
            growth: 0,
            level: 60,
            expert_job: job,
            expert_experience: 0,
        });
        let mut body = vec![0, job, 1];
        body.extend(recipe.to_le_bytes());
        ui.data
            .receive(dnf_protocol::enchant::EXPERT_JOB_INFO, &body)?;
        ui.options
            .current
            .keys
            .bind(64, super::options::index("KeyP").unwrap());
        assert!(ui.expert_key("KeyP")?);
        let handle = ui.manager.find(WINDOW).context("missing expert window")?;
        let mut scene = Scene::from_document(
            "expert",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.expert_window(
            &mut scene,
            &mut assets,
            &mut font,
            ui.manager.window(handle)?,
        )?;
        let name = format!("expert:recipe:{recipe}");
        let control = scene.find(&name)?;
        assert_eq!(scene.activation_rects[&control.index()], [79, 223, 216, 21]);
        let idle = window::snapshot(&mut scene, &mut assets, &mut font, &format!("expert-{job}"))?;
        scene.pointer_move(Some([80, 225]), &mut font)?;
        let hover = window::snapshot(
            &mut scene,
            &mut assets,
            &mut font,
            &format!("expert-hover-{job}"),
        )?;
        assert_ne!(idle, hover);
        assert_eq!(scene.hit(), Some((control.index(), 0)));
        scene.pointer_move(Some([80, 245]), &mut font)?;
        assert_ne!(scene.hit(), Some((control.index(), 0)));
        let e = UiEvent {
            control,
            name,
            kind: EventKind::Clicked,
            window_generation: Some(handle.generation),
        };
        assert_eq!(ui.expert_event(&assets, &e)?, Some(Some(recipe)));
        let catalog = assets.equipped_catalog()?;
        let plan =
            dnf_pvf::recipe::CompoundRecipe::expert(&catalog.item_info(&assets.pvf, recipe)?)?;
        let bag = ui.data.inventory.spaces.entry(0).or_default();
        for (id, n) in plan.materials {
            let route = dnf_game::inventory::destination(catalog, &assets.pvf, id)?;
            let slot = (1..=u16::MAX)
                .find(|&v| route.accepts(0, v) && !bag.contains_key(&v))
                .context("missing slot")?;
            bag.insert(
                slot,
                dnf_protocol::inventory::Item {
                    slot,
                    id,
                    additional: 3 * n,
                    ..Default::default()
                },
            );
        }
        bag.insert(
            0,
            dnf_protocol::inventory::Item {
                additional: plan.gold * 3,
                ..Default::default()
            },
        );
        assert_eq!(ui.expert_max(&assets, recipe)?, 3);
        ui.production_events(&assets, &mut scene, &[e.clone()])?;
        let h = ui
            .manager
            .find(WindowKind::Popup(49))
            .context("missing popup")?;
        let mut panel = Scene::from_document(
            "expert",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.inventory_confirmation(&mut panel, &mut assets, &mut font, ui.manager.window(h)?)?;
        panel.find("production:accept")?;
        window::snapshot(
            &mut panel,
            &mut assets,
            &mut font,
            &format!("compound-{job}"),
        )?;
        let click = |name: &str| UiEvent {
            control,
            name: name.into(),
            kind: EventKind::Clicked,
            window_generation: Some(h.generation),
        };
        ui.production_events(&assets, &mut panel, &[click("production:accept")])?;
        let mut panel = Scene::from_document(
            "amount",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.inventory_confirmation(&mut panel, &mut assets, &mut font, ui.manager.window(h)?)?;
        panel.find("stack-number:input")?;
        ui.production_events(
            &assets,
            &mut panel,
            &[click("stack-number:plus-ten"), click("stack-number:ok")],
        )?;
        assert!(matches!(
            ui.npc.recipe,
            Some((
                dnf_protocol::production::Production::Expert { count: 3, .. },
                _
            ))
        ));
        let h = ui
            .manager
            .find(WindowKind::Popup(188))
            .context("missing progress")?;
        assert!(ui.manager.find(WindowKind::Popup(49)).is_none());
        assert!(ui.tick_expert(3999, &mut false)?.is_none());
        let mut panel = Scene::from_document(
            "expert",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        ui.inventory_confirmation(&mut panel, &mut assets, &mut font, ui.manager.window(h)?)?;
        panel.find("expert:bar")?;
        let icon = panel.find("expert:product")?;
        assert!(panel.jitter_images.contains(&icon.index()));
        let origin = panel.states[icon.index()].position;
        assets.particle_random.clock = || 0;
        let mut expected = *assets.particle_random.state.borrow();
        expected.next_value();
        expected.next_value();
        window::snapshot(
            &mut panel,
            &mut assets,
            &mut font,
            &format!("progress-{job}"),
        )?;
        assert_eq!(assets.particle_random.state.borrow().seed, expected.seed);
        assert_eq!(panel.states[icon.index()].position, origin);
        assert!(ui.tick_expert(4000, &mut false)?.is_some());
        assert!(ui.tick_expert(4001, &mut false)?.is_none());
        assert!(ui.expert_key("Escape")?);
        assert!(ui.expert_event(&assets, &e)?.is_none());
    }
    Ok(())
}
