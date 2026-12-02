//! 街道細緻生活物件（市集魚穀木秤、城門更籌巡防亭、街巷古井水桶與常駐鹽灶風乾架）
//! 與玩家 ≡ NPC 共用之實物結算原語（市集過秤賣魚麥、城門巡防打卡、古井汲水歇氣）。

use serde_json::{Value, json};

use super::clock_and_lang::SolarClockSnapshot;
use super::desire_helpers::{
    FORAGED_SELLABLE_SLUGS, find_real_foraged_buyer, is_raw_food_market_slug, node_settlement_slug,
};
use super::household_economy::find_town_tavern_and_keeper;
use super::live_commodities::count_tavern_ration_stock;
use super::live_tide::derive_tide_clock_details;
use super::movement::{add_carry_item, push_breath, take_carry_item};
use super::real_livelihood::{
    FRESH_FISH_SLUG, SHELLFISH_SLUG, convert_delivered_food_to_shop_rations,
    execute_patrol_beat_settlement, is_fish_curing_node, quote_market_fish_copper,
};
use super::types::{IslandWorldDelta, SpatialNodeDef, UnifiedMindBody, WorldStaticDoc};

pub fn is_market_scale_node(node: &SpatialNodeDef) -> bool {
    if node.dungeon {
        return false;
    }
    node.kind == "plaza"
        || node.id.ends_with(":river_tavern_st")
        || node.id.ends_with(":tavern_st")
        || node.id.ends_with(":market_avenue")
        || node.id.ends_with(":grain_market_hall")
        || node.id.ends_with(":outer_fishmarket_ln")
        || node.name.contains("糧行")
        || node.name.contains("漁市")
}

pub fn is_gate_watch_node(node: &SpatialNodeDef) -> bool {
    if node.indoor || node.dungeon {
        return false;
    }
    node.kind == "gate"
        || node.id.ends_with(":south_gate")
        || node.id.ends_with(":north_gate")
        || node.id.ends_with(":south_suburb_st")
        || node.name.contains("城門")
}

pub fn is_street_well_node(node: &SpatialNodeDef) -> bool {
    if node.indoor || node.dungeon {
        return false;
    }
    node.kind == "plaza"
        || node.id.ends_with(":old_well_ln")
        || node.id.ends_with(":river_tavern_st")
        || node.id.ends_with(":tavern_st")
        || node.name.contains("古井")
}

/// 玩家 ≡ NPC 共用：於街邊市集魚穀木秤將鮮魚／海貝／鹹魚／麥穀／野果過秤售予本鎮真實買家並入灶轉口糧。
pub fn apply_sell_market_food_action(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    req_slug: &str,
) -> Result<String, String> {
    let (node_id, cell_id, dname, chosen) = {
        let a = delta.actors.get(aid).ok_or("找不到角色行蹤")?;
        if !a.alive {
            return Err("角色已無力交易。".to_string());
        }
        let nd = doc.nodes.get(&a.node_id).ok_or("找不到當前地點")?;
        if !is_market_scale_node(nd) {
            return Err("需在市集木秤、糧行或酒館街收貨棚前才能過秤交貨。".to_string());
        }
        let trimmed = req_slug.trim();
        let found = FORAGED_SELLABLE_SLUGS.iter().find_map(|&(s, base_p)| {
            if !is_raw_food_market_slug(s) || (!trimmed.is_empty() && trimmed != s) {
                return None;
            }
            a.backpack
                .iter()
                .find(|i| {
                    i.slug == s && i.count > 0 && i.bound_owner.is_none() && i.stolen_from.is_none()
                })
                .map(|i| (s.to_string(), i.name.clone(), i.weight_units, base_p))
        });
        let Some(item_meta) = found else {
            return Err("背囊裡目前沒有可上秤交售的鮮魚、海貝、鹹魚或麥穀。".to_string());
        };
        let town_cell = super::rural_migrate::nearest_core_town_cell_id(doc, nd.cell_id);
        (a.node_id.clone(), town_cell, a.display_name.clone(), item_meta)
    };

    let (slug, iname, w_units, base_p) = chosen;
    let (tav_opt, keeper_opt) = find_town_tavern_and_keeper(doc, delta, cell_id);
    let tavern_stock = tav_opt
        .as_deref()
        .map_or(80, |tn| count_tavern_ration_stock(doc, delta, cell_id, tn));
    let price = quote_market_fish_copper(tavern_stock, &slug).max(base_p.min(2));

    let Some((buyer_id, buyer_box)) = find_real_foraged_buyer(
        doc,
        delta,
        None,
        aid,
        cell_id,
        &slug,
        price,
        tav_opt.as_deref(),
        keeper_opt.as_deref(),
        |_| true,
    ) else {
        return Err("本鎮各家酒館糧行眼下倉滿或銀根緊俏，暫時停收這類食材。".to_string());
    };

    let payer = if delta.actors.get(&buyer_id).is_some_and(|b| b.copper >= price + 6) {
        buyer_id.as_str()
    } else if delta.municipal_treasury_copper > 4_000 + price {
        "municipal_treasury"
    } else {
        return Err("本鎮收貨鋪面暫缺零錢找兌，稍後再來過秤吧。".to_string());
    };

    if !delta.transfer_copper(
        clock.game_days,
        clock.bell_index,
        "market_scale_sell",
        payer,
        aid,
        price,
        format!("{dname}於市集木秤出售【{iname}】"),
    ) {
        return Err("銅幣結算未成，暫無法過秤交割。".to_string());
    }

    let transferred = delta
        .actors
        .get_mut(aid)
        .and_then(|a| take_carry_item(&mut a.backpack, &slug, 1));
    let rations_made = if let Some(mut item) = transferred {
        item.count = 1;
        item.weight_units = w_units;
        let made = convert_delivered_food_to_shop_rations(doc, delta, &buyer_id, &buyer_box, &slug);
        if made == 0
            && let Some(buyer) = delta.actors.get_mut(&buyer_id)
        {
            let bv = buyer.inn_lockers.entry(buyer_box.clone()).or_default();
            add_carry_item(bv, item);
            buyer.mark_mutated();
        }
        made
    } else {
        0
    };

    let place = doc
        .nodes
        .get(&node_id)
        .map_or("市集", |n| n.name.split('・').next_back().unwrap_or(&n.name));
    let ration_note = if rations_made > 0 {
        format!("，後廚當場折算備入 {rations_made} 份熱食口糧")
    } else {
        String::new()
    };
    let msg = format!(
        "你在【{place}】收貨木秤旁過秤交付【{iname}】×1，收得 {price} 枚銅幣{ration_note}。"
    );
    if let Some(a) = delta.actors.get_mut(aid) {
        push_breath(a, msg.clone());
        a.mark_mutated();
    }
    Ok(msg)
}

/// 玩家 ≡ NPC 共用：於城門更籌牌領籌巡防（直接共用 `execute_patrol_beat_settlement` 同套冷卻與公庫發餉規則）。
pub fn apply_patrol_beat_player_action(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> Result<String, String> {
    let (node_id, place) = {
        let a = delta.actors.get(aid).ok_or("找不到角色行蹤")?;
        if !a.alive {
            return Err("角色已無力巡防。".to_string());
        }
        let nd = doc.nodes.get(&a.node_id).ok_or("找不到當前地點")?;
        if !is_gate_watch_node(nd) {
            return Err("需在城門或關廂巡防亭旁才能領取更籌巡查。".to_string());
        }
        if a.fatigue >= 86 || a.mind.stm.affect.fatigue >= 86 {
            return Err("雙腿發酸疲乏已深，先歇息回氣再接巡防班吧。".to_string());
        }
        (
            nd.id.clone(),
            nd.name.split('・').next_back().unwrap_or(&nd.name).to_string(),
        )
    };
    let copper_before = delta.actors.get(aid).map_or(0, |a| a.copper);
    if !execute_patrol_beat_settlement(doc, delta, clock, aid) {
        return Err("這一檔更次你才剛巡過崗領過籌，待下兩更換班再來吧。".to_string());
    }
    let earned = delta
        .actors
        .get(aid)
        .map_or(0, |a| a.copper.saturating_sub(copper_before));
    let pay_note = if earned > 0 {
        format!("，港務公庫點付 {earned} 枚銅幣巡防餉銀")
    } else {
        "（本檔公庫吃緊，僅記巡防勤績）".to_string()
    };
    let msg = format!("你在【{place}】領過木更籌沿街巡查街坊門戶一圈{pay_note}。");
    if let Some(a) = delta.actors.get_mut(aid) {
        push_breath(a, msg.clone());
        a.mark_mutated();
    }
    let _ = node_id;
    Ok(msg)
}

/// 街巷古井汲水洗臉短歇（每更至多一次，減少 6 點旅途疲乏，零刷體力）。
pub fn apply_drink_well_water_action(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
) -> Result<String, String> {
    let win_key = format!("well:d{}:b{}", clock.game_days, clock.bell_index);
    let place = {
        let a = delta.actors.get(aid).ok_or("找不到角色行蹤")?;
        if !a.alive {
            return Err("角色已無力行動。".to_string());
        }
        let nd = doc.nodes.get(&a.node_id).ok_or("找不到當前地點")?;
        if !is_street_well_node(nd) {
            return Err("此處附近沒有青石古井可汲水。".to_string());
        }
        if a.explored_windows.contains(&win_key) {
            return Err("剛在井台掬水洗過臉，稍歇片刻再來吧。".to_string());
        }
        nd.name.split('・').next_back().unwrap_or(&nd.name).to_string()
    };
    let msg = format!("你在【{place}】井台拉起一桶清涼井水掬飲洗臉，悶熱與奔波疲意散去幾分。");
    if let Some(a) = delta.actors.get_mut(aid) {
        a.explored_windows.insert(win_key);
        a.fatigue = a.fatigue.saturating_sub(6);
        a.mind.stm.affect.fatigue = a.mind.stm.affect.fatigue.saturating_sub(6);
        push_breath(a, msg.clone());
        a.mark_mutated();
    }
    Ok(msg)
}

/// 掛載街道細緻生活物件至 `scene.objects` 與對帳稽核表（全程讀即時真實數據，無假裝飾）。
pub fn append_street_livelihood_objects<F>(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    viewer: &UnifiedMindBody,
    node: &SpatialNodeDef,
    clock: &SolarClockSnapshot,
    objects: &mut Vec<Value>,
    push_audit: &mut F,
) where
    F: FnMut(&str, &str, &str, &str, &str, &str),
{
    // 1. 市集魚穀木秤與收貨棚（酒館街／市集／廣場／糧行）
    if is_market_scale_node(node) {
        let town_cell = super::rural_migrate::nearest_core_town_cell_id(doc, node.cell_id);
        let (tav_opt, _) = find_town_tavern_and_keeper(doc, delta, town_cell);
        let stock = tav_opt
            .as_deref()
            .map_or(0, |tn| count_tavern_ration_stock(doc, delta, town_cell, tn));
        let fish_q = quote_market_fish_copper(stock, FRESH_FISH_SLUG);
        let shell_q = quote_market_fish_copper(stock, SHELLFISH_SLUG);
        let mut opts: Vec<Value> = Vec::new();
        for &(slug, base_p) in FORAGED_SELLABLE_SLUGS {
            if !is_raw_food_market_slug(slug) {
                continue;
            }
            if let Some(it) = viewer.backpack.iter().find(|i| {
                i.slug == slug && i.count > 0 && i.bound_owner.is_none() && i.stolen_from.is_none()
            }) {
                let q = quote_market_fish_copper(stock, slug).max(base_p.min(2));
                let lbl = format!("過秤出售【{}】×1 · {} 枚銅幣", it.name, q);
                opts.push(json!({
                    "id": "sell_market_food",
                    "param": slug,
                    "label": lbl,
                    "sub": "交予本鎮酒館糧行進灶折算口糧",
                }));
                push_audit(
                    "sell_market_food",
                    slug,
                    &lbl,
                    "市集木秤實物交割",
                    "object",
                    "obj:market_fish_scale",
                );
            }
        }
        let cue = if opts.is_empty() {
            format!("本鎮糧倉現存 {stock} 份・鮮魚行市 {fish_q} 銅／海貝 {shell_q} 銅（帶生鮮麥穀即可過秤）")
        } else {
            format!("本鎮糧倉現存 {stock} 份・可將背囊魚麥當場過秤換銅幣")
        };
        objects.push(json!({
            "object_id": "obj:market_fish_scale",
            "name": "市集魚穀木秤與收貨棚",
            "cue": cue,
            "desc": format!(
                "街邊撐起粗布雨棚，一桿磨得發亮的鐵鉤大木秤旁擺滿空魚簍與麻袋；本鎮各家酒館糧行正按即時糧況（現存 {stock} 份）統一過秤收購剛上岸的鮮魚（{fish_q} 銅）、海貝（{shell_q} 銅）與田裡收來的麥穀。"
            ),
            "direct_action": Value::Null,
            "options": opts,
        }));
    }

    // 2. 城門更籌牌與巡防木亭（城門與關廂街）
    if is_gate_watch_node(node) {
        let td = derive_tide_clock_details(clock);
        let slug = node_settlement_slug(&node.id).unwrap_or("white_gull_harbor");
        let guard_here = delta
            .node_occupants
            .get(&node.id)
            .map_or(0usize, |occ| {
                occ.iter()
                    .filter(|oid| {
                        delta.actors.get(*oid).is_some_and(|a| {
                            a.alive && super::real_livelihood::is_patrol_guard_role(&a.role)
                        })
                    })
                    .count()
            });
        let _ = slug;
        objects.push(json!({
            "object_id": "obj:gate_watch_board",
            "name": "城門更籌牌與巡防木亭",
            "cue": format!("此刻 {:02}:{:02}（{}・{}）・門崗當值巡防 {} 人", td.hour, td.minute, td.tide_name, td.weather_zh, guard_here),
            "desc": "紅漆斑駁的木亭樑下掛著一排刻有街坊地名的竹木更籌，往來衛兵與巡夜人每巡完一輪便在此翻牌核對。",
            "direct_action": Value::Null,
            "options": [{
                "id": "patrol_beat",
                "param": "",
                "label": "領籌沿街巡防一輪 · 2 枚銅幣",
                "sub": "與守備衛兵同規：每兩更可領一次巡防餉",
            }],
        }));
        push_audit(
            "patrol_beat",
            "",
            "領籌沿街巡防一輪 · 2 枚銅幣",
            "城門更籌巡防",
            "object",
            "obj:gate_watch_board",
        );
    }

    // 3. 青石古井與汲水木桶（古井巷／廣場／酒館街）
    if is_street_well_node(node) {
        objects.push(json!({
            "object_id": "obj:street_well",
            "name": "青石古井與汲水木桶",
            "cue": "井沿磨出深深繩痕，旁放一只帶麻繩的杉木水桶",
            "desc": "街坊日常挑水的深口青石古井，井水透涼甘冽，跑街苦力與漁民忙完活計常在此掬水洗去一身海鹽與塵土。",
            "direct_action": Value::Null,
            "options": [{
                "id": "drink_well_water",
                "param": "",
                "label": "汲桶涼水洗臉歇口氣",
                "sub": "每更一次，稍解奔波疲乏",
            }],
        }));
        push_audit(
            "drink_well_water",
            "",
            "汲桶涼水洗臉歇口氣",
            "街頭古井回氣",
            "object",
            "obj:street_well",
        );
    }

    // 4. 鹹魚巷鹽灶風乾架常駐補完（未帶鮮魚時也能看見實景細節，不再空蕩）
    if is_fish_curing_node(node)
        && !objects
            .iter()
            .any(|o| o["object_id"].as_str() == Some("obj:fish_curing_rack"))
    {
        objects.push(json!({
            "object_id": "obj:fish_curing_rack",
            "name": "鹽灶剖魚台與風乾架",
            "cue": "架上成排海魚正迎海風晾曬・帶鮮魚前來即可剖鹽醃漬成耐放鹹魚桶",
            "desc": "長排杉木曬架與大口粗鹽陶缸沿巷排開，空氣裡滿是濃郁的海鹽與風乾魚乾味；赴碼頭潮坪捕得鮮魚後可在此醃成不腐鹹魚桶。",
            "direct_action": Value::Null,
            "options": [],
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::actions::apply_world_action;
    use crate::grid::outer_island::clock_and_lang::solar_clock_for_settled_bell;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::live_tide::step_staggered_minute_routines;
    use crate::grid::outer_island::mind::ActiveIntention;
    use crate::grid::outer_island::movement::apply_setup_origin;
    use crate::grid::outer_island::sim_tick::seed_genesis_actors_once;
    use crate::grid::outer_island::types::CarryItem;
    use crate::grid::outer_island::views::build_view_json;

    #[test]
    fn pit_rumor_no_longer_freezes_staggered_routines_and_guard_continues_patrol() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta::default();
        seed_genesis_actors_once(&doc, &mut delta, false);
        let now_u = crate::game::now_unix().max(1_796_500_000);
        let clk = solar_clock_for_settled_bell(12 * 10 + 4, now_u);
        let abs_bell = clk.game_days * 12 + i64::from(clk.bell_index);

        let guard_id = delta
            .actors
            .iter()
            .find(|(_, a)| a.alive && a.controller_id.is_none() && super::super::real_livelihood::is_patrol_guard_role(&a.role) && a.node_id.starts_with("oi:white_gull_harbor:"))
            .map(|(id, _)| id.clone())
            .expect("white gull harbor guard exists");
        let sg_cell = doc.nodes["oi:white_gull_harbor:south_gate"].cell_id;
        delta.relocate_actor(&guard_id, "oi:white_gull_harbor:south_gate", sg_cell, true);
        if let Some(g) = delta.actors.get_mut(&guard_id) {
            g.known_rumors.insert("pit_rumor".to_string());
            g.route_plan.clear();
            g.walk_waypoints.clear();
            g.fatigue = 10;
            g.mind.stm.affect.fatigue = 10;
            g.mind.stm.affect.hunger = 10;
            g.mind.stm.intentions.push_back(ActiveIntention {
                kind: "patrol_beat".to_string(),
                target_node: "oi:white_gull_harbor:south_gate".to_string(),
                reason_zh: "巡至南門".to_string(),
                created_bell: abs_bell,
            });
        }

        // 模擬推進 15 遊戲分鐘（涵蓋全部 12 槽實時微循環）
        let base_ms = u64::try_from(now_u).unwrap_or(1_796_500_000) * 1_000;
        delta.last_stagger_minute = 0;
        for step in 1..=16u64 {
            step_staggered_minute_routines(&doc, &mut delta, &clk, base_ms + step * 2_600);
        }
        let g = &delta.actors[&guard_id];
        assert!(
            !g.route_plan.is_empty(),
            "patrol guard with pit_rumor must resume walking to next patrol beat within 30s micro-cycle"
        );
    }

    #[test]
    fn street_livelihood_objects_work_for_market_scale_well_and_gate_patrol() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta::default();
        seed_genesis_actors_once(&doc, &mut delta, false);
        let clk = solar_clock_for_settled_bell(12 * 10 + 4, 1_750_000_000);
        let pid = "pl_livelihood_obj_qa";
        let _ = apply_setup_origin(
            &doc,
            &mut delta,
            &clk,
            pid,
            "魚販行客",
            "人類",
            "旅商",
            "fallen_peddler",
        );
        let aid = delta.actor_by_controller(pid).expect("player").actor_id.clone();

        let rts_cell = doc.nodes["oi:white_gull_harbor:river_tavern_st"].cell_id;
        delta.relocate_actor(&aid, "oi:white_gull_harbor:river_tavern_st", rts_cell, true);
        if let Some(a) = delta.actors.get_mut(&aid) {
            a.fatigue = 24;
            a.mind.stm.affect.fatigue = 24;
            add_carry_item(
                &mut a.backpack,
                CarryItem {
                    slug: FRESH_FISH_SLUG.to_string(),
                    name: "鮮魚竹籃".to_string(),
                    count: 1,
                    weight_units: 2,
                    spoil_after_day: Some(clk.game_days + 1),
                    ..CarryItem::default()
                },
            );
        }

        let view = build_view_json(&doc, &delta, &delta.actors[&aid], &clk);
        let obj_ids: Vec<&str> = view["scene"]["objects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| o["object_id"].as_str())
            .collect();
        assert!(obj_ids.contains(&"obj:market_fish_scale"), "missing market scale on river_tavern_st");
        assert!(obj_ids.contains(&"obj:street_well"), "missing street well on river_tavern_st");

        let copper_before = delta.actors[&aid].copper;
        let sell_msg = apply_world_action(&doc, &mut delta, &clk, pid, "sell_market_food", FRESH_FISH_SLUG)
            .expect("sell_market_food succeeds");
        assert!(sell_msg.contains("收貨木秤"), "unexpected msg: {sell_msg}");
        assert!(delta.actors[&aid].copper > copper_before);

        let well_msg = apply_world_action(&doc, &mut delta, &clk, pid, "drink_well_water", "")
            .expect("drink_well_water succeeds");
        assert!(well_msg.contains("井水"));
        assert!(delta.actors[&aid].fatigue < 24);
        assert!(
            apply_world_action(&doc, &mut delta, &clk, pid, "drink_well_water", "").is_err(),
            "well cooldown should prevent spam in same bell"
        );

        let sg_cell = doc.nodes["oi:white_gull_harbor:south_gate"].cell_id;
        delta.relocate_actor(&aid, "oi:white_gull_harbor:south_gate", sg_cell, true);
        let gate_view = build_view_json(&doc, &delta, &delta.actors[&aid], &clk);
        let gate_objs: Vec<&str> = gate_view["scene"]["objects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| o["object_id"].as_str())
            .collect();
        assert!(gate_objs.contains(&"obj:gate_watch_board"), "missing gate watch board on south_gate");
        let p_msg = apply_world_action(&doc, &mut delta, &clk, pid, "patrol_beat", "")
            .expect("patrol_beat succeeds");
        assert!(p_msg.contains("更籌"));
        assert!(
            apply_world_action(&doc, &mut delta, &clk, pid, "patrol_beat", "").is_err(),
            "patrol_beat must obey 2-bell cooldown"
        );
    }
}
