//! 銀鷗島與白鷗港「現況逆推生肉 → 家族／師門史 → 銜接公史脈絡點」確定性雙邊歷史引擎。

use std::collections::BTreeMap;

pub use super::harbor_lineage::{
    CURRENT_SOLAR_YEAR, VacantCauseKind, VacantHouseBackstory, WHITE_GULL_VACANT_HOUSES,
    vacant_house_trace_zh,
};
use super::harbor_lineage::{
    EventLayer, PartyStance, concrete_member_craft_role, infer_household_birth_years_and_bonds,
    inject_event_into_actor, natural_age_appearance,
};
use super::types::{IslandWorldDelta, WorldStaticDoc};

fn parse_house_num_suffix(node_id: &str) -> u32 {
    node_id
        .rsplit_once(":h")
        .and_then(|(_, digits)| digits.parse::<u32>().ok())
        .unwrap_or(0)
}

/// 為銀鷗島全體常住居民逆推「年齡輩分、師門原生家系、器物來歷、≥80% 跨戶微歷史與 ≤20% 公史脈絡點」。
/// 嚴格冪等：重複呼叫不會翻倍關係計數或轉折點，不修改任何人的 `copper`，亦絕不觸碰玩家角色。
pub fn apply_island_history_backfill(doc: &WorldStaticDoc, delta: &mut IslandWorldDelta) -> usize {
    let mut hh_members: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (aid, a) in &delta.actors {
        if a.controller_id.is_none()
            && a.alive
            && !a.household_id.is_empty()
            && !a.household_id.contains(":homestead:")
            && a.household_bond != "自立門戶屋主"
            && a.origin_pack != "island_born"
        {
            hh_members
                .entry(a.household_id.clone())
                .or_default()
                .push(aid.clone());
        }
    }

    let mut touched_actors = 0usize;

    // 1. 第一步：以戶長為錨整戶逆推真實生年、單調世代輩分、具體行當與器物祖傳銘記
    //    （若該戶已具備完整輩分且非新擴編／非通用工種，則僅補齊缺漏不改動既定生年！）
    for (hh_id, mem_ids) in &hh_members {
        let is_shop = hh_id.contains(":shop_");
        let is_porter = hh_id.ends_with(":porter");
        let fam_size = mem_ids.len();
        let Some((head_role, head_name, head_race, hh_seed)) = mem_ids
            .first()
            .and_then(|id| delta.actors.get(id))
            .map(|a| {
                (
                    a.role.clone(),
                    a.display_name.clone(),
                    a.race.clone(),
                    a.soul_seed.max(1),
                )
            })
        else {
            continue;
        };

        let hh_needs_schedule = mem_ids.iter().any(|id| {
            delta.actors.get(id).is_some_and(|a| {
                a.birth_year <= 0
                    || a.household_bond.is_empty()
                    || a.household_bond == "一家之主"
                    || a.household_bond == "同戶親族"
                    || a.household_bond == "家中眷屬"
                    || a.origin_pack == "island_v6_expansion"
            })
        });
        let schedule = infer_household_birth_years_and_bonds(
            &head_race, is_shop, is_porter, fam_size, hh_seed,
        );
        let mut member_profiles: Vec<(String, String, String)> = Vec::with_capacity(fam_size);

        for (idx, aid) in mem_ids.iter().enumerate() {
            let Some(ro) = delta.actors.get(aid) else {
                continue;
            };
            let race = ro.race.clone();
            let seed = ro.soul_seed.max(1);
            let (birth_year, bond_str) = if hh_needs_schedule {
                let (by, bd) = schedule
                    .get(idx)
                    .copied()
                    .unwrap_or((CURRENT_SOLAR_YEAR - 25, "同屋親眷"));
                (by, bd.to_string())
            } else {
                (ro.birth_year, ro.household_bond.clone())
            };
            let new_role = if !is_shop
                && !is_porter
                && idx > 0
                && (ro.role == "家眷" || ro.role == "年輕幫手")
            {
                concrete_member_craft_role(&head_role, idx, seed).to_string()
            } else {
                ro.role.clone()
            };
            let anc_note = if !ro.ancestor_note_zh.is_empty()
                && ro.origin_pack != "island_v6_expansion"
            {
                ro.ancestor_note_zh.clone()
            } else if is_shop && idx > 0 {
                format!("拜在{}門下學藝，鋪裡規矩嚴實", head_name)
            } else if is_porter {
                "早年隨遠洋木船在風浪裡討生活，落腳港務碼頭多年".to_string()
            } else if let Some((_, inner_alley_zh, _)) =
                super::population_v6_nodes::wgh_relocated_inner_alley_for_house(&ro.home_node)
            {
                format!(
                    "{}一門原居白鷗港南門外坊，後隨港城增密遷入石牆內{}連排石木宅院安身立業",
                    head_name, inner_alley_zh
                )
            } else if ro.home_node.contains("south_suburb_h_")
                || ro.home_node.contains("wagon_wright_h_")
            {
                format!(
                    "{}一門自太陽曆二七四年東西官道貫通後便在白鷗港南門關廂起屋立業，專伺過嶺車馬與行商貨路",
                    head_name
                )
            } else if ro.home_node.contains("outer_shipyard_h_")
                || ro.home_node.contains("salt_kiln_h_")
            {
                format!(
                    "{}一脈自太陽曆二九六年海峽關稅改制後落腳東灣外港船塢與鹽窯一帶，憑遠洋修船與醃魚手藝安身",
                    head_name
                )
            } else if hh_id.starts_with("hh:burg_") {
                format!("{}一戶世居銀鷗島鄉野村塢，靠田海山林手藝自食其力", head_name)
            } else {
                match race.as_str() {
                    "精靈" => format!("{}一脈自開港早年便在島上林灣定居", head_name),
                    "矮人" => format!("{}家先輩自北林礦脈遷入石牆內傳下爐火手藝", head_name),
                    _ => format!("{}家在島上繁衍數代，靠雙手營生立住門戶", head_name),
                }
            };
            let default_tool_prov = if idx == 0 {
                match race.as_str() {
                    "矮人" => format!("北林封坑遷城後傳下的老傢伙，柄身刻著{}家記號", head_name),
                    "精靈" => format!("{}長年順手養出的舊器，木柄溫潤合手", head_name),
                    _ => format!("{}接手家業時重打整修的隨身吃飯傢伙", head_name),
                }
            } else if is_shop || bond_str == "寄居學徒" {
                format!("入戶拜師時由師父{}親手交下的學藝傢伙", head_name)
            } else {
                format!("由家裡當家{}分派操持活計的隨身器具", head_name)
            };
            let is_inland = hh_id.starts_with("hh:greypine_post:")
                || doc
                    .nodes
                    .get(&ro.home_node)
                    .and_then(|n| doc.cells.get(&n.cell_id.to_string()))
                    .is_some_and(|c| !c.is_coast)
                || doc
                    .households
                    .iter()
                    .find(|h| h.id == *hh_id)
                    .and_then(|h| doc.cells.get(&h.cell_id.to_string()))
                    .is_some_and(|c| !c.is_coast);

            if let Some(actor) = delta.actors.get_mut(aid) {
                actor.birth_year = birth_year;
                actor.household_bond = bond_str.clone();
                actor.role = new_role.clone();
                if actor.appearance.starts_with("常年在島上從事")
                    || actor.appearance.starts_with("常年在海島坊巷從事")
                    || actor.appearance.starts_with("扎根鄉野村塢的")
                    || actor.appearance.starts_with("日常以")
                    || actor.appearance.contains('・')
                    || actor.origin_pack == "island_v6_expansion"
                {
                    actor.appearance =
                        natural_age_appearance(&race, &new_role, birth_year, seed, is_inland);
                } else if is_inland {
                    actor.appearance = actor
                        .appearance
                        .replace("海港濕鹹泥印", "山徑濕冷松泥")
                        .replace("百餘年潮汐", "百餘年山嵐雪線");
                }
                actor.ancestor_note_zh = anc_note;
                if actor.bound_weapon.provenance.is_empty()
                    || actor.bound_weapon.provenance.ends_with("慣用隨身傢伙")
                {
                    actor.bound_weapon.provenance = default_tool_prov;
                }
                actor.rev = actor.rev.saturating_add(1);
                actor.dirty = true;
                touched_actors += 1;
                member_profiles.push((aid.clone(), actor.display_name.clone(), bond_str));
            }
        }

        for (aid_a, _, _) in &member_profiles {
            for (aid_b, name_b, bond_b) in &member_profiles {
                if aid_a == aid_b {
                    continue;
                }
                if let Some(actor_a) = delta.actors.get_mut(aid_a) {
                    let rel_desc = if is_shop {
                        format!("同鋪師門（對方為{}）", bond_b)
                    } else {
                        format!("同屋至親（對方為{}，共撐{}門戶）", bond_b, head_name)
                    };
                    actor_a
                        .mind
                        .seed_historical_social_tie(aid_b, name_b, &rel_desc);
                }
            }
        }
    }

    // 2. 將白鷗港主街 4 大店鋪之年輕學徒連回支巷同族原生家庭（打通「主街師門 ↔ 支巷血親」雙線網）
    let wgh_alley_heads: Vec<(String, String, String, String)> = hh_members
        .iter()
        .filter(|(hh_id, _)| {
            hh_id.starts_with("hh:white_gull_harbor:")
                && !hh_id.contains(":shop_")
                && !hh_id.ends_with(":porter")
        })
        .filter_map(|(hh_id, mems)| {
            let hid = mems.first()?;
            let a = delta.actors.get(hid)?;
            Some((
                hh_id.clone(),
                hid.clone(),
                a.display_name.clone(),
                a.race.clone(),
            ))
        })
        .collect();

    for shop_idx in 0..4usize {
        let app_id = format!("res:white_gull_harbor:shop_{shop_idx}_1");
        let master_id = format!("res:white_gull_harbor:shop_{shop_idx}_0");
        let (Some(app_ro), Some(mas_ro)) =
            (delta.actors.get(&app_id), delta.actors.get(&master_id))
        else {
            continue;
        };
        let app_race = app_ro.race.clone();
        let app_name = app_ro.display_name.clone();
        let master_name = mas_ro.display_name.clone();
        let shop_node = mas_ro.home_node.clone();

        let matching_natal: Vec<_> = wgh_alley_heads
            .iter()
            .filter(|(_, _, _, r)| r == &app_race)
            .collect();
        if let Some((natal_hh_id, natal_head_id, natal_head_name, _)) =
            matching_natal.get(shop_idx % matching_natal.len().max(1))
        {
            let ev_id = format!("hist:wgh:apprentice_kin:{shop_idx}");
            let ev_year = 327 + (shop_idx as i16 % 2);
            let f_cred = format!(
                "{}家託人說項，把晚輩{}送進鋪裡跟著{}學手藝，講好三年出師前照料鋪務",
                natal_head_name, app_name, master_name
            );
            let f_debt = format!(
                "家裡長輩{}湊了束脩禮，送我進{}的鋪子拜師學一門安身手藝",
                natal_head_name, master_name
            );
            inject_event_into_actor(
                delta,
                &master_id,
                &ev_id,
                ev_year,
                &shop_node,
                natal_head_id,
                natal_head_name,
                PartyStance::BenefactorOrCreditor,
                EventLayer::MicroBilateral,
                0xA100 + shop_idx as u64,
                &f_cred,
                &f_debt,
                &f_cred,
                false,
            );
            inject_event_into_actor(
                delta,
                &app_id,
                &ev_id,
                ev_year,
                &shop_node,
                natal_head_id,
                natal_head_name,
                PartyStance::BeneficiaryOrDebtor,
                EventLayer::MicroBilateral,
                0xA200 + shop_idx as u64,
                &f_cred,
                &f_debt,
                &f_debt,
                true,
            );
            inject_event_into_actor(
                delta,
                natal_head_id,
                &ev_id,
                ev_year,
                &shop_node,
                &master_id,
                &master_name,
                PartyStance::BeneficiaryOrDebtor,
                EventLayer::MicroBilateral,
                0xA300 + shop_idx as u64,
                &f_cred,
                &format!(
                    "我們把自家晚輩{}託付給主街的{}學藝，盼他在港裡站穩腳跟",
                    app_name, master_name
                ),
                &f_cred,
                false,
            );
            if let Some(natal_mems) = hh_members.get(natal_hh_id).cloned() {
                for nm_id in &natal_mems {
                    let nm_name = delta
                        .actors
                        .get(nm_id)
                        .map_or_else(String::new, |a| a.display_name.clone());
                    if let Some(nm_mut) = delta.actors.get_mut(nm_id) {
                        nm_mut.mind.seed_historical_social_tie(
                            &app_id,
                            &app_name,
                            &format!("自家送去主街{}鋪裡學藝的晚輩", master_name),
                        );
                    }
                    if !nm_name.is_empty()
                        && let Some(app_mut) = delta.actors.get_mut(&app_id)
                    {
                        app_mut.mind.seed_historical_social_tie(
                            nm_id,
                            &nm_name,
                            "住在支巷老家的同門血親",
                        );
                    }
                }
            }
        }
    }

    // 3. 第二步：逆推白鷗港 6 棟待售空屋之唯一前塵（船疫封門 4 棟 ＋ 二成關稅斷商 2 棟）
    for (v_idx, vh) in WHITE_GULL_VACANT_HOUSES.iter().enumerate() {
        let (shop_name, link_is_porter) = delta
            .actors
            .get(vh.linked_shop_actor_id)
            .map_or(("街口掌櫃".to_string(), false), |a| {
                (a.display_name.clone(), a.household_id.ends_with(":porter"))
            });
        let house_price = doc
            .households
            .iter()
            .find(|h| h.node_id == vh.house_node_id && h.price_copper > 0)
            .map_or(360, |h| h.price_copper);

        let (f_shop, f_neighbor) = match vh.cause_kind {
            VacantCauseKind::SouthCoastPlague => {
                let shop_side = if link_is_porter {
                    format!(
                        "南岸船疫漫進{}那陣子，{}高燒不退，我們幾個碼頭同鄉湊錢請草藥堂熬湯也沒能留住人，屋子封門後交由市政廳掛牌",
                        vh.house_label, vh.former_head_zh
                    )
                } else {
                    format!(
                        "南岸船疫漫進{}時，{}一家高燒不退，鋪裡連夜送去苦艾湯仍沒能留住人，屋子封門後交由市政廳掛牌",
                        vh.house_label, vh.former_head_zh
                    )
                };
                let nb_side = format!(
                    "隔壁{}的{}一家在那場南岸傳來的熱病裡沒熬過去，夜裡衛兵撒石灰封門的動靜整條巷子都聽見了，屋契後來由市政廳作價 {} 枚銅幣掛牌",
                    vh.house_label, vh.former_head_zh, house_price
                );
                (shop_side, nb_side)
            }
            VacantCauseKind::MainlandTariffBankruptcy => {
                if vh.house_node_id.contains(":cooper_ln:") {
                    (
                        format!(
                            "海峽開徵二成防禦關稅後，住{}的{}船桶訂單銳減，結清往來舊帳後把屋契交還市政廳，託驛馬車載著工具西遷離港",
                            vh.house_label, vh.former_head_zh
                        ),
                        format!(
                            "隔壁{}原本住著做{}的{}，因兩岸二成關稅風波斷了船桶大單，把屋契交市政廳作價 {} 枚銅幣掛牌後搭驛馬車西遷",
                            vh.house_label, vh.former_trade, vh.former_head_zh, house_price
                        ),
                    )
                } else {
                    (
                        format!(
                            "兩岸二成關稅風波卡斷舊商路後，住{}的{}貨船壓在港裡周轉不開，結清往來舊帳後把屋契抵給市政廳搭船離了島",
                            vh.house_label, vh.former_head_zh
                        ),
                        format!(
                            "隔壁{}原本住著做{}的{}，被兩岸二成關稅風波卡斷貨路，變賣家當把屋契交市政廳作價 {} 枚銅幣掛牌後遠走他鄉",
                            vh.house_label, vh.former_trade, vh.former_head_zh, house_price
                        ),
                    )
                }
            }
        };

        inject_event_into_actor(
            delta,
            vh.linked_shop_actor_id,
            vh.event_id,
            vh.solar_year,
            vh.alley_node_id,
            &format!("ghost:{}", vh.house_node_id),
            vh.former_head_zh,
            PartyStance::BenefactorOrCreditor,
            EventLayer::PublicSkeleton,
            0xB100 + v_idx as u64,
            &f_shop,
            &f_neighbor,
            &f_shop,
            v_idx == 0,
        );

        let alley_prefix = format!("{}:h", vh.alley_node_id);
        let mut same_alley_hhs: Vec<(u32, &Vec<String>)> = hh_members
            .values()
            .filter_map(|mems| {
                let first_id = mems.first()?;
                let a = delta.actors.get(first_id)?;
                if a.home_node.starts_with(&alley_prefix) {
                    Some((parse_house_num_suffix(&a.home_node), mems))
                } else {
                    None
                }
            })
            .collect();
        same_alley_hhs.sort_by_key(|(num, _)| std::cmp::Reverse(*num));

        for (_, mems) in same_alley_hhs.into_iter().take(2) {
            for nb_aid in mems {
                inject_event_into_actor(
                    delta,
                    nb_aid,
                    vh.event_id,
                    vh.solar_year,
                    vh.alley_node_id,
                    vh.linked_shop_actor_id,
                    &shop_name,
                    PartyStance::WitnessOrPeer,
                    EventLayer::PublicSkeleton,
                    0xB200 + v_idx as u64,
                    &f_shop,
                    &f_neighbor,
                    &f_neighbor,
                    false,
                );
            }
        }
    }

    // 4. 跨戶日常雙邊因果本末已全面升格由 `causal_arcs::apply_gazetteer_v3_upgrade`（`arc:v3:*` 五鎮生態自洽引擎）統一掌管

    // 5. 第四步：按種族壽命、街巷與地理分區，精準銜接銀鷗島五大公史歷史脈絡點（123 開港／238 封坑／274 官道關廂／296 關稅船塢／326 南岸船疫）
    //    嚴守公史 <= 20%、微歷史 >= 80%，避免自我指涉！
    for (hh_id, mems) in &hh_members {
        let Some(head_id) = mems.first() else {
            continue;
        };
        let Some(head_ro) = delta.actors.get(head_id) else {
            continue;
        };
        let race = head_ro.race.clone();
        let role = head_ro.role.clone();
        let home_node = head_ro.home_node.clone();
        let is_wgh = hh_id.starts_with("hh:white_gull_harbor:");
        let is_v6 = head_ro.origin_pack == "island_v6_expansion";
        let home_cell = doc.nodes.get(&home_node).map_or(0, |n| n.cell_id);
        let cell_res = doc
            .cells
            .get(&home_cell.to_string())
            .map_or("", |c| c.resource_slug.as_str());

        if is_wgh {
            // 白鷗港牆內外：238 北林矮人封坑
            if race == "矮人"
                || home_node.contains("iron_anvil_ln")
                || home_node.contains("bal_forge")
            {
                for aid in mems {
                    let stance = if race == "矮人" {
                        PartyStance::BeneficiaryOrDebtor
                    } else {
                        PartyStance::WitnessOrPeer
                    };
                    let (cp_id, cp_name) = if aid == "res:white_gull_harbor:shop_0_0" {
                        ("ghost:north_mine", "北林封坑先輩")
                    } else {
                        ("res:white_gull_harbor:shop_0_0", "鐵砧巴爾")
                    };
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:wgh:epoch_238_mine_seal",
                        238,
                        "oi:white_gull_harbor:smithy_st",
                        cp_id,
                        cp_name,
                        stance,
                        EventLayer::PublicSkeleton,
                        0xE238,
                        "當年北林深坑挖穿荒氣地隙驚出吞石巨蛛，矮人匠師打入重鐵楔封死坑口，入城合築北段八角石牆",
                        "北林老礦坑被迫打入鐵楔封死那年，矮人先輩帶著最後幾爐精鐵退入白鷗港闢出鐵匠街，老坑暗門至今留在灰松斷橋下",
                        "鐵匠街與鐵砧巷的石基，正是太陽曆 238 年北林矮人封坑入城時與港方合龍築起的",
                        aid == "res:white_gull_harbor:shop_0_0",
                    );
                }
            }

            // 白鷗港牆內老戶與長壽精靈：123 開港立寨
            if race != "矮人"
                && !is_v6
                && (race == "精靈"
                    || hh_id.ends_with(":porter")
                    || home_node.contains("old_well_ln")
                    || home_node.contains("south_wall_ln"))
            {
                for aid in mems {
                    let (stance, cp_id, cp_name) = if race == "獸人" {
                        (
                            PartyStance::BeneficiaryOrDebtor,
                            "ghost:first_settlers",
                            "東灣開港船隊",
                        )
                    } else if race == "精靈" {
                        (
                            PartyStance::WitnessOrPeer,
                            "ghost:wild_clan",
                            "灰松林原住散部",
                        )
                    } else {
                        (
                            PartyStance::BenefactorOrCreditor,
                            "ghost:wild_clan",
                            "灰松林原住散部",
                        )
                    };
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:wgh:epoch_123_founding",
                        123,
                        "oi:white_gull_harbor:dock",
                        cp_id,
                        cp_name,
                        stance,
                        EventLayer::PublicSkeleton,
                        0xE123,
                        "先遣船隊在東灣拋錨平荒立寨，靠幾代人聚起百戶煙火才鎮住海岬荒氣",
                        "當年開港征荒把不肯入城的原住散部逼進北面灰松林深谷，如今林裡的灰耳部族便是那時退入山林的遠支",
                        "白鷗港最初只是東灣亂石灘上的木埠哨寨，歷經兩百餘年拋石築堤才成今日規模",
                        false,
                    );
                }
            }

            // 白鷗港南門關廂（車行木匠巷、南關街）：274 東西百五十里官道貫通與南門關廂起市（不含已遷入石牆內老巷之住戶）
            if super::population_v6_nodes::wgh_is_outer_suburb_house(home_node.as_str())
                && (home_node.contains("south_suburb_h_") || home_node.contains("wagon_wright_h_"))
            {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:island:epoch_274_highway",
                        274,
                        "oi:white_gull_harbor:south_suburb_st",
                        "ghost:highway_builders",
                        "東西官道築路工隊",
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE274,
                        "太陽曆二七四年貫通東西百五十里碎石官道並在灰松林設驛換馬後，南門石牆外開始聚起車行與客棧關廂",
                        "當年石牆內屋地已滿，修官道留下的車匠與商戶索性在南門官道口搭起木石關廂，成了進出島心的頭一站",
                        "白鷗港南門關廂正是太陽曆二七四年貫通東西碎石官道後，隨雙馬篷車往來漸漸興起的城外新坊",
                        false,
                    );
                }
            }

            // 白鷗港商巷 ＋ 東灣外港船塢與鹽窯巷：296 海峽二成關稅與深水外港興起
            if home_node.contains("sail_ln")
                || home_node.contains("copper_ln")
                || home_node.contains("cooper_ln")
                || home_node.contains("outer_shipyard_h_")
                || home_node.contains("salt_kiln_h_")
                || role.contains("酒館")
                || role.contains("車行")
            {
                for aid in mems {
                    let (cp_id, cp_name) = if aid == "res:white_gull_harbor:shop_1_0" {
                        ("ghost:harbor_customs", "港務稅司")
                    } else {
                        ("res:white_gull_harbor:shop_1_0", "瑪莎")
                    };
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:wgh:epoch_296_tariff",
                        296,
                        "oi:white_gull_harbor:plaza",
                        cp_id,
                        cp_name,
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE296,
                        "自從對主陸九邦反課二成關稅、改與羅泉等七邦免稅通商後，港裡黑煤與鹽漬魚全改走熟客航線",
                        "海峽那頭九國加稅、本港反課二成關稅後，吃水深的遠洋大船全湧進東灣外港修補船殼，帶旺了城外船塢與鹽窯",
                        "港務公庫靠關稅與路權標金養護防波石堤，只是苦了夾在兩岸稅單中間的小行商",
                        false,
                    );
                }
            }
            continue;
        }

        // 五鎮外其餘四鎮與 29 鄉村：每戶按地緣與種族精準銜接至多 1 樁契合的公史脈絡點
        if hh_id.starts_with("hh:greypine_post:") {
            if home_node.contains("warm_slope_herb") || role.contains("草藥") {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:island:epoch_326_plague",
                        326,
                        "oi:greypine_post:plaza",
                        "ghost:south_quarantine",
                        "南岸防疫封鎖隊",
                        PartyStance::BenefactorOrCreditor,
                        EventLayer::PublicSkeleton,
                        0xE326,
                        "太陽曆三二六年南岸船疫拉起封鎖木欄時，灰松林驛草藥戶連夜上暖坡採焙苦艾裝車送往南線救急",
                        "南岸船疫封村那年林驛山坡的乾苦艾一度採空，各家藥棚連熬三旬藥湯才穩住東西驛道不染疫氣",
                        "三二六年南岸船疫震動全島，幸虧灰松林驛高坡苦艾及時南運才守住中路驛道平安",
                        false,
                    );
                }
            } else if race == "矮人" {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:wgh:epoch_238_mine_seal",
                        238,
                        "oi:greypine_post:plaza",
                        "ghost:north_mine",
                        "北林封坑先輩",
                        PartyStance::BeneficiaryOrDebtor,
                        EventLayer::PublicSkeleton,
                        0xE238,
                        "北林深坑當年鑿穿荒氣地隙驚出吞石巨蛛，矮人匠師以重鐵楔封死坑口後分赴白鷗港與灰松林驛落腳",
                        "老礦坑封死在灰松斷橋深處後，部分矮人先輩不願遠離山林便就近在灰松林驛支起石爐與木工坊",
                        "灰松林北谷至今留著太陽曆二三八年矮人封死礦坑的鐵楔遺址，進山伐木者無不繞道而行",
                        false,
                    );
                }
            } else {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:island:epoch_274_highway",
                        274,
                        "oi:greypine_post:plaza",
                        "ghost:highway_builders",
                        "東西官道築路工隊",
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE274,
                        "東西百五十里碎石官道在太陽曆二七四年貫通，灰松林驛成為單程兩日路途唯一過夜換馬的心臟樞紐",
                        "官道修通前這片林谷只是獵戶歇腳棚，自從雙馬篷車必在此地換馬過夜，驛坊才聚起客棧車棚與鋸木巷",
                        "灰松林驛能從冷杉林間小哨長成百戶山驛，全賴太陽曆二七四年東西官道貫通之功",
                        false,
                    );
                }
            }
        } else if hh_id.starts_with("hh:west_strait_ferry:") {
            for aid in mems {
                inject_event_into_actor(
                    delta,
                    aid,
                    "hist:wgh:epoch_296_tariff",
                    296,
                    "oi:west_strait_ferry:plaza",
                    "ghost:harbor_customs",
                    "海峽稅關與船會",
                    PartyStance::WitnessOrPeer,
                    EventLayer::PublicSkeleton,
                    0xE296,
                    "太陽曆二九六年兩岸互課二成關稅後，西峽渡口憑淺吃水平底渡輪與環島貨駁撐起了西岸短途轉運命脈",
                    "海峽九邦加稅那年舊遠洋商行紛紛收縮，西峽渡口人家改做淺水擺渡與島內陸路接駁才保住滿街煙火",
                    "西峽水淺流急容不下遠洋深船，反倒在二九六年關稅風波後成了靈活的環島貨駁要衝",
                    false,
                );
            }
        } else if hh_id.starts_with("hh:gull_tail_port:") {
            if home_node.contains("south_cape") || home_node.contains("salt_pan") {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:island:epoch_326_plague",
                        326,
                        "oi:gull_tail_port:plaza",
                        "ghost:south_quarantine",
                        "南岸防疫巡船",
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE326,
                        "太陽曆三二六年南岸爆發船疫時，鷗尾南岬漁船嚴守檢疫航道、趕曬防腐粗鹽支援北線才未波及漁港",
                        "那場南岸船疫逼得南岬漁戶整整兩季不敢靠南岸孤礁，全靠外海黑潮魚汛與鹽埕粗鹽撐過來",
                        "鷗尾漁港緊鄰南岸隔離帶邊緣，三二六年船疫之後港裡對陌生靠岸小船查驗格外嚴實",
                        false,
                    );
                }
            } else {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:wgh:epoch_296_tariff",
                        296,
                        "oi:gull_tail_port:plaza",
                        "ghost:harbor_customs",
                        "東灣船行",
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE296,
                    "二九六年改與羅泉等七邦免稅通商後，鷗尾漁港的鹽漬魚桶經白鷗港深水大船遠銷海外，外灣魚市與修船棚連年擴建",
                    "兩岸關稅改制反倒讓黑潮鹽漬魚成了硬通貨，鷗尾外灣修船補網的活計這三十年來一直沒斷過",
                    "鷗尾漁港守著暖寒洋流交會漁場，每逢秋汛魚市連白鷗港商船都要派人下來搶訂鹽魚桶",
                    false,
                );
                }
            }
        } else if hh_id.starts_with("hh:north_cape_beacon:") {
            for aid in mems {
                inject_event_into_actor(
                    delta,
                    aid,
                    "hist:wgh:epoch_123_founding",
                    123,
                    "oi:north_cape_beacon:plaza",
                    "ghost:first_settlers",
                    "北岬燈塔守望先輩",
                    PartyStance::WitnessOrPeer,
                    EventLayer::PublicSkeleton,
                    0xE123,
                    "自開港早年先人在北岬玄武岩斷崖築起鯨油燈塔以來，海風北塢世代替過海商船守住北航道這盞不滅孤火",
                    "寒流霧季裡北岬峭壁暗礁密布，若非開港早年便立下燈塔與背風石塢，遠洋船根本繞不過島北",
                    "海風北塢雖偏遠寒冷，卻是開港兩百年來全島最不能斷火的北航道指路燈塔",
                    false,
                );
            }
        } else if hh_id.starts_with("hh:burg_") {
            // 29 鄉村按資源與區位銜接一樁對應公史（南岸疫區／北礦矮人／官道沿線）
            if matches!(home_cell, 4777 | 4776) || cell_res == "quarantine_wormwood" {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:island:epoch_326_plague",
                        326,
                        &home_node,
                        "ghost:south_quarantine",
                        "南岸防疫木欄",
                        PartyStance::BeneficiaryOrDebtor,
                        EventLayer::PublicSkeleton,
                        0xE326,
                        "太陽曆三二六年南岸船疫封村那年，倖存鄉親靠熬煮苦艾湯與隔欄換糧才熬過最險峻的秋冬",
                        "三二六年封鎖木欄立起後南岸村塢便與主鎮隔絕往來，活下來的人靠採艾與守望鄰里硬是撐住村火",
                        "南岸隔離帶裡留下的村莊都記得三二六年那場船疫，對草藥與潔淨井水看得比銅板還重",
                        false,
                    );
                }
            } else if race == "矮人" || matches!(cell_res, "iron_ore" | "black_coal") {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:wgh:epoch_238_mine_seal",
                        238,
                        &home_node,
                        "ghost:north_mine",
                        "北林封坑先輩",
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE238,
                        "自太陽曆二三八年北林深坑封閉後，全島打鐵所需的黑煤與粗鐵改由外圍淺層礦村分散開採供應五鎮",
                        "北林老礦坑驚出巨蛛封死後，鄉間煤鐵村落便嚴守只挖淺層露天礦脈的老規矩，絕不往荒氣深處掘進",
                        "老一輩採礦人都拿二三八年北林封坑當戒尺，進坑前必先試風驗氣",
                        false,
                    );
                }
            } else if is_v6 {
                for aid in mems {
                    inject_event_into_actor(
                        delta,
                        aid,
                        "hist:island:epoch_274_highway",
                        274,
                        &home_node,
                        "ghost:highway_builders",
                        "東西官道車隊",
                        PartyStance::WitnessOrPeer,
                        EventLayer::PublicSkeleton,
                        0xE274,
                        "太陽曆二七四年東西官道貫通後，鄉野村塢的粗麥、乾魚與林材才有了穩當銷往五鎮的車船活路",
                        "以前鄉下村落過冬全靠自給自足，自從官道篷車與環島貨駁定班往來，村口才陸續添起新屋灶火",
                        "鄉野村塢雖人煙稀疏，但每逢官道篷車或環島貨駁經過總能把山海土產換回粗鹽與農具",
                        false,
                    );
                }
            }
        }
    }

    touched_actors
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::grid::outer_island::dialogue_llm::validate_clean_in_world_reply;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::mind::EvidenceTier;
    use crate::grid::outer_island::sim_tick::seed_genesis_actors_once;

    #[test]
    fn white_gull_harbor_history_backfill_is_idempotent_monotonic_and_refracts_views() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta {
            genesis_total_copper: doc.ledger_genesis.total_conserved_copper,
            municipal_treasury_copper: doc.ledger_genesis.municipal_treasury_copper,
            silver_bank_reserve_copper: doc.ledger_genesis.silver_bank_reserve_copper,
            ..IslandWorldDelta::default()
        };
        seed_genesis_actors_once(&doc, &mut delta, false);

        let ep_count_1: usize = delta
            .actors
            .values()
            .map(|a| a.mind.ltm.episodic.len())
            .sum();
        let tp_count_1: usize = delta
            .actors
            .values()
            .map(|a| a.mind.ltm.turning_points.len())
            .sum();

        // 重複執行第 2 次：驗證完全冪等（不翻倍轉折點與記憶，不污染 broken_pacts）
        apply_island_history_backfill(&doc, &mut delta);
        let ep_count_2: usize = delta
            .actors
            .values()
            .map(|a| a.mind.ltm.episodic.len())
            .sum();
        let tp_count_2: usize = delta
            .actors
            .values()
            .map(|a| a.mind.ltm.turning_points.len())
            .sum();
        assert_eq!(ep_count_1, ep_count_2);
        assert_eq!(tp_count_1, tp_count_2);
        assert_eq!(delta.conservation_diff(&doc), 0);

        let mut wgh_residents = 0usize;
        let mut total_episodes = 0usize;
        let mut skeleton_episodes = 0usize;
        let mut by_hh: BTreeMap<String, Vec<(i16, String)>> = BTreeMap::new();

        for a in delta.actors.values() {
            if a.controller_id.is_none() {
                assert!(a.role != "家眷" && a.role != "年輕幫手");
                assert!(!a.appearance.contains("歲"));
                assert!(a.birth_year > 0 && a.birth_year < CURRENT_SOLAR_YEAR);
                // 零自我指涉社交條目、零誤判背約懲罰
                assert!(!a.mind.ltm.social.contains_key(&a.actor_id));
                assert!(
                    validate_clean_in_world_reply(&a.household_bond).is_some(),
                    "unclean bond: {}",
                    a.household_bond
                );
                assert!(
                    validate_clean_in_world_reply(&a.ancestor_note_zh).is_some(),
                    "unclean ancestor_note: {}",
                    a.ancestor_note_zh
                );
                assert!(
                    validate_clean_in_world_reply(&a.bound_weapon.provenance).is_some(),
                    "unclean provenance: {}",
                    a.bound_weapon.provenance
                );
                for soc in a.mind.ltm.social.values() {
                    assert_eq!(soc.broken_pacts, 0);
                    if !soc.notable_note_zh.is_empty() {
                        assert!(
                            validate_clean_in_world_reply(&soc.notable_note_zh).is_some(),
                            "unclean social note: {}",
                            soc.notable_note_zh
                        );
                    }
                }
                by_hh
                    .entry(a.household_id.clone())
                    .or_default()
                    .push((a.birth_year, a.household_bond.clone()));
            }
            if a.household_id.starts_with("hh:white_gull_harbor:") {
                wgh_residents += 1;
                assert!(!a.mind.ltm.episodic.is_empty());
                for ep in &a.mind.ltm.episodic {
                    assert!(!ep.subject_actor_id.starts_with("ghost:"));
                    assert!(
                        validate_clean_in_world_reply(&ep.subjective_zh).is_some(),
                        "unclean episode text: {}",
                        ep.subjective_zh
                    );
                    total_episodes += 1;
                    if ep.event_id.starts_with("hist:wgh:epoch_")
                        || ep.event_id.starts_with("hist:wgh:vacant:")
                    {
                        skeleton_episodes += 1;
                    }
                    if ep.tier == EvidenceTier::FamilyOral {
                        assert!(ep.credence >= 85 && ep.fidelity < ep.credence);
                    }
                }
            }
        }
        assert_eq!(wgh_residents, 263);
        assert!(skeleton_episodes * 5 <= total_episodes);

        // 驗證每戶世代年齡嚴格單調（長老/老輩出生年 < 當家出生年；當家出生年 <= 大輩出生年 - 18；大輩出生年 < 么輩出生年）
        for (hh_id, list) in &by_hh {
            if hh_id.contains(":shop_") || hh_id.ends_with(":porter") {
                continue;
            }
            let head_by = list[0].0;
            for (by, bond) in &list[1..] {
                if bond.contains("長老") || bond.contains("老輩") {
                    assert!(*by <= head_by - 20, "elder not older in {hh_id}");
                } else if bond == "隨業大輩" {
                    assert!(*by >= head_by + 18, "parent-child gap too small in {hh_id}");
                }
            }
            if list.len() >= 4 {
                assert!(
                    list[3].0 > list[2].0,
                    "younger sibling older than elder in {hh_id}"
                );
            }
        }

        let mut views_by_event: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for a in delta.actors.values() {
            for ep in &a.mind.ltm.episodic {
                if ep.event_id.starts_with("arc:v3:white_gull_harbor:") {
                    views_by_event
                        .entry(ep.event_id.clone())
                        .or_default()
                        .insert(ep.subjective_zh.clone());
                }
            }
        }
        let multi_perspective_cnt = views_by_event.values().filter(|s| s.len() >= 2).count();
        assert!(multi_perspective_cnt >= 50);
    }
}
