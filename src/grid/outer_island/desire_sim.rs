//! 快思維（System 1）個人化處境感知與 10 路行動效用仲裁器（$O(1)$ 預建索引、打破 `99.15% walk_work` 單調迴圈）。

use crate::combat::wordplate::splitmix64;

use super::appraisal::{ConcernCause, GoalStrategyKind};
pub use super::commercial_venues::{BellDecisionIndex, venue_seat_capacity};
use super::commercial_venues::{
    buy_meal_reason_zh, is_grain_restock_venue, is_indoor_dining_venue,
    pick_open_dining_venue as pick_town_dining_venue, restock_reason_zh, town_grain_restock_venue,
    unwind_reason_zh, venue_max_dwell_bells,
};
pub(super) use super::desire_helpers::{
    FORAGED_SELLABLE_SLUGS, OFFLINE_PLAYER_COPPER_RESERVE, find_real_foraged_buyer,
    offline_policy_bias, resolve_local_rest_node, resolve_local_town_slug, resolve_local_work_node,
};
use super::household_economy::count_box_home_rations_only;
use super::persona::{InnatePersona, ResponseTendency, Situation16D, ValueAxis};
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};

#[derive(Debug, Clone)]
pub struct DesireDecision {
    pub kind: &'static str,
    pub target_node: String,
    pub focus_actor: Option<String>,
    pub reason_zh: String,
}

pub fn build_live_situation_16d(
    delta: &IslandWorldDelta,
    idx: &BellDecisionIndex,
    a: &UnifiedMindBody,
    larder_count: u32,
    bell_index: u8,
    game_day: i64,
) -> (
    Situation16D,
    Option<(String, bool)>,
    Option<String>,
    Option<(String, bool)>,
    Option<String>,
) {
    let mut co_rival: Option<(i8, String, bool)> = None;
    let mut co_warm: Option<(i8, String)> = None;
    let at_own_home =
        a.node_id == a.home_node || a.owned_house_node.as_deref() == Some(a.node_id.as_str());

    if let Some(occ) = delta.node_occupants.get(&a.node_id) {
        for oid in occ {
            if oid == &a.actor_id {
                continue;
            }
            if let Some(soc) = a.mind.ltm.social.get(oid) {
                if soc.warmth <= -22 {
                    // R2-H1 + R3-H1 + R3-L6 修正：統一嫌隙門檻 `<= -22`，排除同屋家人日常同行（以冷淡體態呈現而非街頭追繞活鎖），並對街頭理論設 4 日雙向冷卻！
                    let same_hh = soc.cohabiting
                        || (!a.household_id.is_empty()
                            && delta
                                .actors
                                .get(oid)
                                .is_some_and(|o| o.household_id == a.household_id));
                    if at_own_home || same_hh {
                        continue;
                    }
                    let shared_work = a.node_id == a.work_node
                        && delta
                            .actors
                            .get(oid)
                            .is_some_and(|o| o.work_node == a.work_node);
                    let cur_stamp = (game_day + 10_000).max(1);
                    let self_cd_ok = a.mind.stm.last_self_confront_stamp == 0
                        || cur_stamp >= a.mind.stm.last_self_confront_stamp + 4;
                    let pair_cd_ok =
                        soc.last_confront_day == 0 || cur_stamp >= soc.last_confront_day + 4;
                    let can_confront = self_cd_ok && pair_cd_ok;
                    if !can_confront && shared_work {
                        continue;
                    }
                    if co_rival.as_ref().is_none_or(|(w, _, _)| soc.warmth < *w) {
                        co_rival = Some((soc.warmth, oid.clone(), can_confront));
                    }
                } else if soc.warmth >= 35 && co_warm.as_ref().is_none_or(|(w, _)| soc.warmth > *w)
                {
                    co_warm = Some((soc.warmth, oid.clone()));
                }
            }
        }
    }

    let owed_creditor = idx.debtor_to_creditor.get(&a.actor_id).cloned();
    let overdue_debtor_id = idx.creditor_to_overdue_debtor.get(&a.actor_id).cloned();

    let hunger = i32::from(a.mind.stm.affect.hunger);
    let fatigue = i32::from(a.mind.stm.affect.fatigue.max(a.fatigue));
    let max_concern = a
        .mind
        .top_concern()
        .map_or(0i32, |c| i32::from(c.intensity));
    let has_betrayal = a
        .mind
        .stm
        .focus_concerns
        .iter()
        .flatten()
        .any(|c| c.cause == ConcernCause::PactBetrayed);
    let has_curiosity = a.mind.stm.focus_concerns.iter().flatten().any(|c| {
        c.axis == ValueAxis::CuriosityVenture || c.cause == ConcernCause::CrossTownYearning
    });

    let threat = if co_rival.is_some() {
        38
    } else if owed_creditor.is_some() && a.copper < 3 {
        28
    } else {
        0
    };
    let power_gap = if a.copper < 4 {
        -20
    } else if a.copper > 120 {
        20
    } else {
        0
    };
    let familiarity = if co_warm.is_some() { 55 } else { 20 };
    let grudge_favor = if let Some((w, _, _)) = co_rival {
        i32::from(w) - 15
    } else if let Some((w, _)) = co_warm {
        i32::from(w)
    } else if overdue_debtor_id.is_some() {
        -35
    } else {
        0
    };
    let scarcity = if larder_count == 0 {
        65
    } else if larder_count < 3 {
        30
    } else {
        (hunger - 40).max(0)
    };
    let gain_loss = if a.copper < 4 || owed_creditor.is_some() {
        -32
    } else {
        12
    };
    let urgency = fatigue.max(hunger) - 30 + if owed_creditor.is_some() { 25 } else { 0 };
    let publicity_face = if co_rival.is_some() || owed_creditor.is_some() {
        42
    } else {
        10
    };
    let rule_clarity = if overdue_debtor_id.is_some() {
        45
    } else if bell_index <= 7 {
        20
    } else {
        5
    };
    let deception_cue = if has_betrayal { 45 } else { 0 };
    let weak_present = if larder_count == 0 && !a.household_id.is_empty() {
        35
    } else {
        0
    };
    let novelty = if has_curiosity { 38 } else { 5 };
    let self_strain = max_concern.max(hunger).max(fatigue);
    let kin_group = if co_warm.is_some() || !a.household_id.is_empty() {
        30
    } else {
        0
    };
    let stake_scale = if owed_creditor.is_some() || larder_count == 0 {
        40
    } else {
        12
    };

    let sit = Situation16D::new(
        threat,
        power_gap,
        familiarity,
        grudge_favor,
        gain_loss,
        scarcity,
        urgency,
        publicity_face,
        rule_clarity,
        deception_cue,
        weak_present,
        novelty,
        self_strain,
        kin_group,
        stake_scale,
        20,
    );
    (
        sit,
        co_rival.map(|(_, id, can_conf)| (id, can_conf)),
        co_warm.map(|(_, id)| id),
        owed_creditor,
        overdue_debtor_id,
    )
}

/// L1 + R3-H1 修正：繞行目標必須在本人 `known_nodes` 內，優先直赴自身當值處並以個人種子打散出口、避開對手去向，徹底根除雙人結伴繞行活鎖！
fn find_known_detour_node(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    a: &UnifiedMindBody,
    rival_id: &str,
    abs_bell: i64,
) -> Option<String> {
    let rival_next = delta.actors.get(rival_id).and_then(|r| {
        r.route_plan
            .front()
            .map(String::as_str)
            .or(Some(r.work_node.as_str()))
    });
    if a.work_node != a.node_id
        && a.mind.ltm.known_nodes.contains(&a.work_node)
        && rival_next != Some(a.work_node.as_str())
    {
        return Some(a.work_node.clone());
    }
    let cur = doc.nodes.get(&a.node_id)?;
    let valid_exits: Vec<&str> = cur
        .exits
        .iter()
        .filter_map(|ex| {
            (ex.to != a.node_id
                && rival_next != Some(ex.to.as_str())
                && a.mind.ltm.known_nodes.contains(&ex.to)
                && doc
                    .nodes
                    .get(&ex.to)
                    .is_some_and(|n| !n.dungeon && n.kind != "house_vacant"))
            .then_some(ex.to.as_str())
        })
        .collect();
    if !valid_exits.is_empty() {
        let pick = (splitmix64(a.soul_seed ^ abs_bell.unsigned_abs()) as usize) % valid_exits.len();
        return Some(valid_exits[pick].to_string());
    }
    if a.home_node != a.node_id && a.mind.ltm.known_nodes.contains(&a.home_node) {
        Some(a.home_node.clone())
    } else if a.work_node != a.node_id && a.mind.ltm.known_nodes.contains(&a.work_node) {
        Some(a.work_node.clone())
    } else {
        None
    }
}

pub(super) fn find_known_wild_forage_node(
    doc: &WorldStaticDoc,
    a: &UnifiedMindBody,
) -> Option<String> {
    let home_cell = doc.nodes.get(&a.home_node).map_or(4616, |n| n.cell_id);
    for nid in &a.mind.ltm.known_nodes {
        if let Some(nd) = doc.nodes.get(nid)
            && nd.cell_id == home_cell
            && matches!(nd.kind.as_str(), "gate" | "village_gate" | "wild" | "road")
        {
            if matches!(nd.kind.as_str(), "wild" | "road") && !nd.dungeon {
                return Some(nid.clone());
            }
            for ex in &nd.exits {
                if doc
                    .nodes
                    .get(&ex.to)
                    .is_some_and(|dst| matches!(dst.kind.as_str(), "wild" | "road") && !dst.dungeon)
                {
                    return Some(ex.to.clone());
                }
            }
        }
    }
    a.mind
        .ltm
        .known_nodes
        .iter()
        .find(|nid| {
            doc.nodes
                .get(*nid)
                .is_some_and(|n| matches!(n.kind.as_str(), "wild" | "road") && !n.dungeon)
        })
        .cloned()
}

pub(super) fn find_confidant_in_known_nodes(
    delta: &IslandWorldDelta,
    a: &UnifiedMindBody,
) -> Option<(String, String, String)> {
    a.mind
        .ltm
        .social
        .values()
        .filter(|s| s.warmth >= 32 && s.target_id != a.actor_id)
        .max_by_key(|s| (s.warmth, s.familiarity))
        .and_then(|best| {
            let friend = delta.actors.get(&best.target_id)?;
            if !friend.alive {
                return None;
            }
            let dst = if a.mind.ltm.known_nodes.contains(&friend.node_id) {
                friend.node_id.clone()
            } else if a.mind.ltm.known_nodes.contains(&friend.work_node) {
                friend.work_node.clone()
            } else if a.mind.ltm.known_nodes.contains(&friend.home_node) {
                friend.home_node.clone()
            } else {
                return None;
            };
            Some((best.target_id.clone(), friend.display_name.clone(), dst))
        })
}

fn find_confidant_scoped(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    a: &UnifiedMindBody,
    same_cell_only: bool,
) -> Option<(String, String, String)> {
    if !same_cell_only {
        return find_confidant_in_known_nodes(delta, a);
    }
    let my_cell = doc.nodes.get(&a.node_id).map_or(4616, |n| n.cell_id);
    a.mind
        .ltm
        .social
        .values()
        .filter(|s| s.warmth >= 32 && s.target_id != a.actor_id)
        .filter(|s| {
            delta
                .actors
                .get(&s.target_id)
                .and_then(|f| doc.nodes.get(&f.node_id))
                .is_some_and(|n| n.cell_id == my_cell)
        })
        .max_by_key(|s| (s.warmth, s.familiarity))
        .and_then(|best| {
            let friend = delta.actors.get(&best.target_id)?;
            if !friend.alive {
                return None;
            }
            let dst = if a.mind.ltm.known_nodes.contains(&friend.node_id) {
                friend.node_id.clone()
            } else if a.mind.ltm.known_nodes.contains(&friend.work_node) {
                friend.work_node.clone()
            } else if a.mind.ltm.known_nodes.contains(&friend.home_node) {
                friend.home_node.clone()
            } else {
                return None;
            };
            Some((best.target_id.clone(), friend.display_name.clone(), dst))
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "O(1) pre-indexed fast-system utility evaluation"
)]
pub fn evaluate_personalized_desire(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    idx: &BellDecisionIndex,
    a: &UnifiedMindBody,
    innate: &InnatePersona,
    tav_opt: Option<&str>,
    keeper_opt: Option<&str>,
    bell_index: u8,
    abs_bell: i64,
) -> DesireDecision {
    let larder_count = idx.larder_of(a);
    let game_day = abs_bell.div_euclid(12);
    let (sit, co_rival_info, _co_warm_id, owed_creditor, overdue_debtor_id) =
        build_live_situation_16d(delta, idx, a, larder_count, bell_index, game_day);
    let tend = innate.choose_dominant_tendency(&sit, &a.drift);
    let top_val = innate.top_value_axis(&a.drift);
    let strat_kind = a.mind.stm.goal_strategy.as_ref().map(|g| g.kind);
    let last_kind = a.mind.stm.intentions.back().map(|i| i.kind.as_str());

    let tavern_stock = match (tav_opt, keeper_opt) {
        (Some(tn), Some(kid)) => delta
            .actors
            .get(kid)
            .map_or(0, |k| count_box_home_rations_only(k, tn)),
        _ => 0,
    };

    let hunger = i32::from(a.mind.stm.affect.hunger);
    let fatigue = i32::from(a.mind.stm.affect.fatigue.max(a.fatigue));
    let fear = i32::from(a.mind.stm.affect.fear);
    let anger = i32::from(a.mind.stm.affect.anger);
    let grief = i32::from(a.mind.stm.affect.grief);

    // 師徒與櫃位自然錯班彈性權重 ＋ 店鋪斷料主動外出尋料（撤除強制死鎖櫃台保母鎖）
    let (work_duty_adj, forage_shortage_adj) =
        super::live_agency::compute_post_duty_and_shortage_adjustment(
            doc,
            delta,
            a,
            bell_index,
            tavern_stock,
        );

    let local_town_slug = resolve_local_town_slug(doc, a);
    let bed_node = resolve_local_rest_node(doc, a, tav_opt);
    let local_work_node = resolve_local_work_node(doc, delta, a, local_town_slug);

    let jitter = |slot: u64| -> i32 {
        let h = splitmix64(a.soul_seed ^ (abs_bell.unsigned_abs().wrapping_mul(131)) ^ slot);
        ((h % 13) as i32) - 6
    };
    let hysteresis = |k: &str| -> i32 {
        if last_kind == Some(k) {
            8 + i32::from(innate.temperament.persistence).max(0) / 8
        } else {
            0
        }
    };

    let is_dark_night = !(3..=9).contains(&bell_index);
    let is_deep_night = matches!(bell_index, 11 | 0 | 1 | 2);
    let is_night_venue_staff = a.role == "酒館掌櫃" || a.role == "酒館掌櫃學徒";
    let is_venue_staff = is_night_venue_staff;

    let mut candidates: Vec<(i32, DesireDecision)> = Vec::with_capacity(11);

    // 1. 本業當值 (`walk_work`)：純由真實生計壓力（缺錢、欠帳）、體力／飢餓與晝夜開市現實驅動，徹底移除固定鐘點打卡表
    //    注意：口袋有錢卻家裡斷糧時，應先去買糧果腹而非盲目加班！只有真缺錢才由斷糧推高打工賺錢意願。
    let livelihood_pressure = if a.copper < 15 {
        18
    } else if a.copper < 35 {
        10
    } else if a.copper < 60 {
        2
    } else {
        -6
    } + if larder_count == 0 {
        if a.copper < 8 { 14 } else { -18 }
    } else if larder_count < 2 && a.copper < 12 {
        8
    } else {
        0
    } + if owed_creditor.is_some() { 14 } else { 0 };
    let hunger_drag = if hunger >= 45 { -(hunger - 40) } else { 0 };
    let body_readiness = if fatigue >= 72 {
        -26
    } else if fatigue >= 50 {
        -10
    } else {
        10
    } + hunger_drag;
    let daylight_env = if !is_dark_night {
        14
    } else if is_night_venue_staff && !is_deep_night {
        10
    } else if is_deep_night {
        -34
    } else {
        -24
    };
    let mut work_sc = 20
        + livelihood_pressure
        + body_readiness
        + daylight_env
        + i32::from(innate.temperament.persistence) / 4
        + if matches!(
            top_val,
            ValueAxis::CraftPride | ValueAxis::TangibleGain | ValueAxis::OrderHierarchy
        ) {
            10
        } else {
            0
        }
        + if tend == ResponseTendency::ComplyOrder {
            10
        } else {
            0
        }
        + if strat_kind == Some(GoalStrategyKind::ClearDebt) {
            18
        } else {
            0
        }
        + hysteresis("walk_work")
        + work_duty_adj
        + jitter(1);
    if a.role == "酒館掌櫃" || a.role == "車行掌櫃" {
        work_sc += 20;
    }
    if !super::real_livelihood::outdoor_work_has_seat(doc, delta, &local_work_node, &a.actor_id) {
        work_sc -= 36;
    }
    // 若當值節點不在室內鋪面／工坊內（戶外空街、空門崗或露天碼頭單純站樁不生薪水），調降空站樁權重，讓漁／農／搬運／巡防自然由實體營生動作驅動！
    let is_outdoor_idle_work = doc
        .nodes
        .get(&local_work_node)
        .is_some_and(|nd| !nd.indoor && !nd.dungeon);
    if is_outdoor_idle_work && a.role != "酒館掌櫃" && a.role != "車行掌櫃" {
        work_sc -= 26;
    }
    candidates.push((
        work_sc,
        DesireDecision {
            kind: "walk_work",
            target_node: local_work_node.clone(),
            focus_actor: None,
            reason_zh: "前往當值處操持本業營生".to_string(),
        },
    ));
    super::real_livelihood::append_real_livelihood_desires(
        doc,
        delta,
        idx,
        a,
        local_town_slug,
        tavern_stock,
        larder_count,
        fatigue,
        hunger,
        is_dark_night,
        bell_index,
        abs_bell,
        game_day,
        &mut candidates,
    );

    // 1b. 回屋就寢安歇 (`go_home_sleep`)：由真實疲勞度與夜色寒涼環境驅動，不在地窟探險中強搶路線，也不由時鐘一刀切強制轟人上床
    let in_dungeon_now = doc.nodes.get(&a.node_id).is_some_and(|n| n.dungeon);
    if !in_dungeon_now && (fatigue >= 76 || is_dark_night) {
        let night_pull = if is_deep_night {
            94
        } else if is_dark_night {
            68
        } else {
            12
        };
        let sleep_sc = night_pull
            + fatigue
            - if is_night_venue_staff && !is_deep_night {
                26
            } else {
                0
            }
            + hysteresis("go_home_sleep")
            + jitter(14);
        candidates.push((
            sleep_sc,
            DesireDecision {
                kind: "go_home_sleep",
                target_node: bed_node.clone(),
                focus_actor: None,
                reason_zh: if is_dark_night {
                    "夜深倦意漸濃，返家回屋就寢歇息".to_string()
                } else {
                    "筋疲力盡，先回屋躺下補眠歇息".to_string()
                },
            },
        ));
    }

    // 2. 返家開伙用飯／歇息 (`home_meal_rest`)：家中有存糧才由飢餓驅動返家開伙；家中斷糧時不可拿飢餓度硬壓過外出買飯或添糧！
    //    若玩家離線方針明設為 `rest_inn`（客棧歇息養神）且目前未極度飢餓，亦將留駐當地安歇點納入候選。
    let prefers_rest_inn = a.controller_id.is_some()
        && super::offline_autonomy::normalize_offline_policy(&a.offline_policy) == "rest_inn"
        && hunger < 54;
    if (hunger >= 48 && larder_count > 0) || (fatigue >= 68 && hunger < 62) || prefers_rest_inn {
        let sc = if larder_count > 0 {
            hunger + fatigue / 2 + 16
        } else if prefers_rest_inn {
            fatigue.max(38) + 8
        } else {
            fatigue + 8
        } + hysteresis("home_meal_rest")
            + jitter(2);
        candidates.push((
            sc,
            DesireDecision {
                kind: "home_meal_rest",
                target_node: bed_node.clone(),
                focus_actor: None,
                reason_zh: if larder_count > 0 {
                    "返家開伙吃口家常熱飯歇口氣".to_string()
                } else {
                    "勞累乏力，先回屋喘口氣歇息".to_string()
                },
            },
        ));
    }

    // 實體座位數 × 翻桌率 × 客群分層選店（徹底移除人工抽籤與假散步，全依真實座位空缺與內在需求運轉）
    let home_town_slug = local_town_slug;
    let town_prefix = format!("oi:{home_town_slug}:");
    let plaza_opt = {
        let cand = format!("{town_prefix}plaza");
        doc.nodes.contains_key(&cand).then_some(cand)
    };
    let grain_hall_opt = town_grain_restock_venue(doc, home_town_slug);

    let node_occ = |nid: &str| -> usize {
        if venue_seat_capacity(nid).is_some() {
            idx.venue_load_of(nid)
        } else {
            delta.node_occupants.get(nid).map_or(0usize, |set| set.len())
        }
    };
    let is_venue_on_cooldown = |nid: &str| -> bool {
        a.venue_cooldown
            .as_ref()
            .is_some_and(|(cn, until)| cn == nid && abs_bell < *until)
    };

    // 2b. 翻桌離席約束（Turnover）：坐滿翻桌時長或店內超載時，僅解除對本店的佔位，讓其他真實需求自然接手下一站，絕不硬推馬路散步！
    let must_leave_current_venue = if let Some(cur_cap) = venue_seat_capacity(&a.node_id)
        && !is_venue_staff
        && hunger < 65
        && !prefers_rest_inn
    {
        let cur_occ = node_occ(&a.node_id);
        let stayed_bells = if a.venue_entered_bell > 0 {
            (abs_bell - a.venue_entered_bell).max(0)
        } else {
            0
        };
        let max_dwell = venue_max_dwell_bells(&a.node_id, hunger);
        stayed_bells >= max_dwell || cur_occ > cur_cap
    } else {
        false
    };

    let venue_has_seat = |nid: &str| -> bool {
        if a.node_id == nid {
            return !must_leave_current_venue;
        }
        if is_venue_on_cooldown(nid) {
            return false;
        }
        match venue_seat_capacity(nid) {
            Some(cap) => node_occ(nid) < cap,
            None => true,
        }
    };

    let is_port_trade_role = a.role.contains("苦力")
        || a.role.contains("記籌")
        || a.role.contains("船")
        || a.role.contains("漁")
        || a.role.contains("網")
        || a.role.contains("水手")
        || a.role.contains("鹽")
        || a.role.contains("箍桶")
        || a.role.contains("帆");
    let is_upscale_patron = a.copper >= 12
        && (a.role.contains("帳房")
            || a.role.contains("領航")
            || a.role.contains("匠")
            || a.copper >= 55);

    // 依身份與荷包挑選第一間「不在翻桌冷卻中且仍有實體空位」的餐飲場所；全滿座則自然轉往市集廣場露天食攤
    let pick_open_dining_venue = |allow_plaza_fallback: bool| -> Option<&str> {
        pick_town_dining_venue(
            doc,
            home_town_slug,
            tav_opt,
            plaza_opt.as_deref(),
            is_port_trade_role,
            is_upscale_patron,
            allow_plaza_fallback,
            |cand| a.mind.ltm.known_nodes.contains(cand) && venue_has_seat(cand),
        )
    };

    // 3. 往酒館／碼頭酒寮／茶酒樓或本村集場買熱食 (`buy_meal`)：有錢或無欠帳可記帳、且非深夜打烊才赴店；窮到沒錢又背債則先去上工或採集賺錢！
    let rural_yard_opt = if a.household_id.starts_with("hh:burg_") {
        let cand = format!("{town_prefix}yard");
        doc.nodes.contains_key(&cand).then_some(cand)
    } else {
        None
    };
    if !is_deep_night
        && tav_opt.is_some()
        && tavern_stock >= 1
        && hunger >= if is_dark_night { 64 } else { 50 }
        && (larder_count == 0 || a.copper >= 18)
        && (a.copper >= 2 || owed_creditor.is_none())
    {
        let meal_dst_opt = if let Some(ref ry) = rural_yard_opt {
            a.mind.ltm.known_nodes.contains(ry.as_str()).then_some(ry.as_str())
        } else {
            pick_open_dining_venue(true).or_else(|| {
                (hunger >= 68).then_some(tav_opt).flatten()
            })
        };
        if let Some(meal_dst) = meal_dst_opt {
            let _ = is_indoor_dining_venue(meal_dst);
            let emergency = if hunger >= 74 { 56 } else if hunger >= 64 { 20 } else { 0 };
            let sc = hunger * 2 - 28 + emergency + if larder_count == 0 { 24 } else { 0 } + jitter(3);
            candidates.push((
                sc,
                DesireDecision {
                    kind: "buy_meal",
                    target_node: meal_dst.to_string(),
                    focus_actor: None,
                    reason_zh: buy_meal_reason_zh(meal_dst),
                },
            ));
        }
    }

    // 4. 添購家常存糧 (`restock_larder`)：白晝營業時段，城鎮居民首選本鎮糧行／茶糧棧外帶快買（不佔酒館餐桌！）
    if !is_dark_night
        && tav_opt.is_some()
        && tavern_stock >= 1
        && larder_count < 3
        && (a.copper >= 2 || (larder_count == 0 && owed_creditor.is_none()))
    {
        let restock_dst_opt = if let Some(ref ry) = rural_yard_opt {
            a.mind.ltm.known_nodes.contains(ry.as_str()).then_some(ry.as_str())
        } else if let Some(gh) = grain_hall_opt
            && a.mind.ltm.known_nodes.contains(gh)
            && venue_has_seat(gh)
        {
            Some(gh)
        } else if let Some(tn) = tav_opt
            && a.mind.ltm.known_nodes.contains(tn)
            && venue_has_seat(tn)
        {
            Some(tn)
        } else {
            plaza_opt
                .as_deref()
                .filter(|p| a.mind.ltm.known_nodes.contains(*p))
        };
        if let Some(restock_dst) = restock_dst_opt {
            let can_settle = is_grain_restock_venue(restock_dst)
                || tav_opt == Some(restock_dst)
                || rural_yard_opt.as_deref() == Some(restock_dst);
            let sc = 56
                + (3 - larder_count as i32) * 10
                + if top_val == ValueAxis::SurvivalSafety || top_val == ValueAxis::KinshipLoyalty {
                    8
                } else {
                    0
                }
                + jitter(4);
            candidates.push((
                sc,
                DesireDecision {
                    kind: "restock_larder",
                    target_node: restock_dst.to_string(),
                    focus_actor: None,
                    reason_zh: restock_reason_zh(restock_dst, can_settle),
                },
            ));
        }
    }

    // 5. 同場撞見嫌隙仇親（M4 防外洩玩家真名；R2-H1：正面理論嚴守 3 日冷卻剎車，冷卻期或避忌性格改繞行）
    if let Some((ref r_id, can_confront)) = co_rival_info {
        let r_label = delta.actors.get(r_id).map_or("嫌隙對象", |x| {
            if x.controller_id.is_some() || r_id.starts_with("pl:") {
                "外來旅人"
            } else {
                x.display_name.as_str()
            }
        });
        let prefers_confront = can_confront
            && (tend == ResponseTendency::Confront
                || (innate.temperament.approach_avoid >= 8 && anger >= fear));
        if !prefers_confront || strat_kind == Some(GoalStrategyKind::AvoidRift) {
            let cur_detour_stamp = (abs_bell + 100_000).max(1);
            let detour_cd_ok = a.mind.stm.last_detour_bell == 0
                || cur_detour_stamp >= a.mind.stm.last_detour_bell + 4;
            let shared_workplace = a.node_id == a.work_node
                && delta
                    .actors
                    .get(r_id)
                    .is_some_and(|r| r.work_node == a.work_node);
            if detour_cd_ok
                && !shared_workplace
                && let Some(detour_nid) = find_known_detour_node(doc, delta, a, r_id, abs_bell)
            {
                let sc = 96 + fear / 2 + jitter(5);
                candidates.push((
                    sc,
                    DesireDecision {
                        kind: "detour_avoid",
                        target_node: detour_nid,
                        focus_actor: Some(r_id.clone()),
                        reason_zh: format!("撞見心存嫌隙的{}，刻意別過臉繞往別處", r_label),
                    },
                ));
            }
        } else {
            let sc = 94 + anger / 2 + jitter(6);
            candidates.push((
                sc,
                DesireDecision {
                    kind: "confront_chase",
                    target_node: a.node_id.clone(),
                    focus_actor: Some(r_id.clone()),
                    reason_zh: format!("撞見素有嫌隙的{}，沉著臉上前討個說法", r_label),
                },
            ));
        }
    }

    // 6. 債主上門催討逾期帳款 (`confront_chase`，R3-L3：共用 4 日雙向冷卻剎車防每響連追)
    let cur_conf_stamp = (game_day + 10_000).max(1);
    let creditor_cd_ok = a.mind.stm.last_self_confront_stamp == 0
        || cur_conf_stamp >= a.mind.stm.last_self_confront_stamp + 4;
    if creditor_cd_ok
        && let Some(ref deb_id) = overdue_debtor_id
        && a.mind
            .ltm
            .social
            .get(deb_id)
            .is_none_or(|s| s.last_confront_day == 0 || cur_conf_stamp >= s.last_confront_day + 4)
        && let Some(deb) = delta.actors.get(deb_id)
        && a.mind.ltm.known_nodes.contains(&deb.node_id)
    {
        let deb_label = if deb.controller_id.is_some() || deb_id.starts_with("pl:") {
            "欠帳旅人"
        } else {
            deb.display_name.as_str()
        };
        let sc = 64
            + anger / 2
            + if matches!(tend, ResponseTendency::Confront | ResponseTendency::Bargain) {
                18
            } else {
                0
            }
            + jitter(7);
        candidates.push((
            sc,
            DesireDecision {
                kind: "confront_chase",
                target_node: deb.node_id.clone(),
                focus_actor: Some(deb_id.clone()),
                reason_zh: format!("尋{}當面核對催討逾期欠帳", deb_label),
            },
        ));
    }

    // 7. 欠戶登門向非玩家債主懇請寬限展期 (`plead_extension`，M8 修正：已寬限過不再重試）
    if let Some((ref cred_id, true)) = owed_creditor
        && a.copper < 3
        && let Some(cred) = delta.actors.get(cred_id)
        && a.mind.ltm.known_nodes.contains(&cred.work_node)
        && matches!(
            tend,
            ResponseTendency::Bargain | ResponseTendency::ComplyOrder | ResponseTendency::SeekAlly
        )
    {
        let sc = 66 + fear / 2 + jitter(8);
        candidates.push((
            sc,
            DesireDecision {
                kind: "plead_extension",
                target_node: cred.work_node.clone(),
                focus_actor: Some(cred_id.clone()),
                reason_zh: format!("手頭吃緊，赴{}處商議寬限還帳時日", cred.display_name),
            },
        ));
    }

    // 8. 登門尋同鎮親厚師友傾訴商議或互助 (`visit_confidant`)：純由情緒掛念、親族互助目標或社交需求驅動，不靠鐘點拉人
    let emotional_load = fear.max(anger).max(grief);
    if !is_deep_night
        && (emotional_load >= 24
            || strat_kind == Some(GoalStrategyKind::KinMutualAid)
            || (!is_dark_night
                && hunger < 55
                && fatigue < 55
                && matches!(
                    tend,
                    ResponseTendency::SeekAlly | ResponseTendency::ShelterWeak
                )))
        && let Some((fid, fname, raw_fnid)) = find_confidant_scoped(
            doc,
            delta,
            a,
            true,
        )
    {
        // 找人屬於短暫站客例外：容許超過座位上限最多 6 名站客進門傳話，連站客都滿才放棄進門
        let standing_cap = venue_seat_capacity(&raw_fnid).map_or(28usize, |c| c + 6);
        let target_is_crowded_indoor =
            doc.nodes.get(&raw_fnid).is_some_and(|n| n.indoor) && node_occ(&raw_fnid) >= standing_cap;
        if !target_is_crowded_indoor {
            let sc = 42
                + emotional_load / 2
                + if top_val == ValueAxis::KinshipLoyalty {
                    14
                } else {
                    0
                }
                + if strat_kind == Some(GoalStrategyKind::KinMutualAid) {
                    26
                } else {
                    0
                }
                + hysteresis("visit_confidant")
                + jitter(9);
            candidates.push((
                sc,
                DesireDecision {
                    kind: "visit_confidant",
                    target_node: raw_fnid,
                    focus_actor: Some(fid),
                    reason_zh: format!("登門尋熟識親厚的{}傾談近況商議對策", fname),
                },
            ));
        }
    }

    // 9. 赴林緣或海灘採集特產變賣或補自家鋪倉 (`forage_wild` / `sell_foraged`)
    let cur_forage_win = (abs_bell.div_euclid(12)) * 4 + i64::from(bell_index / 3);
    let sellable_item_opt = FORAGED_SELLABLE_SLUGS.iter().find_map(|&(slug, base_p)| {
        a.backpack
            .iter()
            .find(|i| {
                i.slug == slug
                    && i.count > 0
                    && i.bound_owner.is_none()
                    && i.stolen_from.is_none()
            })
            .map(|i| {
                let dyn_p = if matches!(
                    slug,
                    super::real_livelihood::FRESH_FISH_SLUG
                        | super::real_livelihood::SHELLFISH_SLUG
                        | super::real_livelihood::SALT_FISH_SLUG
                ) {
                    super::real_livelihood::quote_market_fish_copper(tavern_stock, slug)
                } else {
                    doc.nodes
                        .get(&a.node_id)
                        .and_then(|cur_nd| {
                            super::live_commodities::quote_specialty_buyback_copper(
                                doc, delta, cur_nd, None, i,
                            )
                        })
                        .unwrap_or(base_p)
                };
                (slug, dyn_p)
            })
    });
    let shop_work_nid = doc
        .nodes
        .get(&a.work_node)
        .is_some_and(|n| n.kind == "shop")
        .then_some(a.work_node.as_str());
    if let Some((item_slug, item_price)) = sellable_item_opt {
        if a.mind.stm.last_forage_window <= cur_forage_win {
            let seller_town_cell = super::rural_migrate::nearest_core_town_cell_id(
                doc,
                doc.nodes
                    .get(&a.node_id)
                    .or_else(|| doc.nodes.get(&a.home_node))
                    .map_or(4616, |n| n.cell_id),
            );
            let is_food_cargo = super::desire_helpers::is_raw_food_market_slug(item_slug);
            let cur_slug = super::desire_helpers::node_settlement_slug(&a.node_id);
            let sell_dst_opt: Option<(String, bool)> = if forage_shortage_adj > 0
                && let Some(sn) = shop_work_nid
                && a.mind.ltm.known_nodes.contains(sn)
            {
                Some((sn.to_string(), true))
            } else if let Some(ref ry) = rural_yard_opt
                && a.mind.ltm.known_nodes.contains(ry.as_str())
                && find_real_foraged_buyer(
                    doc,
                    delta,
                    Some(idx),
                    &a.actor_id,
                    seller_town_cell,
                    item_slug,
                    item_price,
                    tav_opt,
                    keeper_opt,
                    |_| true,
                )
                .is_some()
            {
                Some((ry.clone(), false))
            } else if let Some((_bid, shop_nid)) = find_real_foraged_buyer(
                doc,
                delta,
                Some(idx),
                &a.actor_id,
                seller_town_cell,
                item_slug,
                item_price,
                tav_opt,
                keeper_opt,
                |nid| {
                    let same_settlement = cur_slug.is_some()
                        && super::desire_helpers::node_settlement_slug(nid) == cur_slug;
                    if is_food_cargo {
                        (same_settlement || a.mind.ltm.known_nodes.contains(nid))
                            && !is_venue_on_cooldown(nid)
                    } else {
                        a.mind.ltm.known_nodes.contains(nid) && venue_has_seat(nid)
                    }
                },
            ) {
                Some((shop_nid, false))
            } else {
                None
            };
            if let Some((sell_nid, is_self_restock)) = sell_dst_opt {
                let urgency_bonus = if is_food_cargo {
                    if tavern_stock < 120 { 22 } else { 12 }
                } else {
                    0
                };
                candidates.push((
                    74 + urgency_bonus + (forage_shortage_adj / 2) + jitter(10),
                    DesireDecision {
                        kind: "sell_foraged",
                        target_node: sell_nid,
                        focus_actor: None,
                        reason_zh: if is_self_restock {
                            "趕回鋪內將採得物料補入貨倉重開爐火或藥臼".to_string()
                        } else if is_food_cargo {
                            "揹著剛上岸的鮮魚麥穀直赴酒館糧行過秤出售".to_string()
                        } else {
                            "揹著採得的山海物料直赴收購鋪面變賣貼補家用".to_string()
                        },
                    },
                ));
            }
        }
    } else if a.mind.stm.last_forage_window < cur_forage_win
        && super::transit_and_cargo::count_backpack_bulk_units(&a.backpack) < 2
        && (a.copper < 14
            || larder_count < 3
            || tavern_stock < 120
            || forage_shortage_adj > 0
            || top_val == ValueAxis::CuriosityVenture
            || strat_kind == Some(GoalStrategyKind::ForageSupplement)
            || tend == ResponseTendency::Circumvent)
        && (!is_dark_night || forage_shortage_adj > 0)
        && fatigue < 72
        && let Some(wild_nid) = find_known_wild_forage_node(doc, a)
    {
        let sc = 46
            + if a.copper < 8 || larder_count == 0 { 22 } else { 0 }
            + if tavern_stock < 90 { 18 } else { 0 }
            + if strat_kind == Some(GoalStrategyKind::ForageSupplement) {
                28
            } else {
                0
            }
            + if top_val == ValueAxis::CuriosityVenture {
                14
            } else {
                0
            }
            + i32::from(innate.temperament.approach_avoid).max(0) / 4
            + forage_shortage_adj
            + hysteresis("forage_wild")
            + jitter(11);
        candidates.push((
            sc,
            DesireDecision {
                kind: "forage_wild",
                target_node: wild_nid,
                focus_actor: None,
                reason_zh: "出城往鄰近山林海灘採拾可用物料貼補生計".to_string(),
            },
        ));
    }

    // 10. 性格分流排解：閉門磨器 (`craft_hone`) vs 赴有空位餐飲場所喝杯酒歇腳打聽風聲 (`tavern_unwind`)
    if !is_deep_night
        && (a.bound_weapon.wear_stage > 0
            || strat_kind == Some(GoalStrategyKind::HoneCraft)
            || (emotional_load >= 20
                && (innate.temperament.approach_avoid < 0
                    || top_val == ValueAxis::CraftPride
                    || top_val == ValueAxis::Autonomy)))
    {
        let sc = 38
            + if a.bound_weapon.wear_stage > 0 { 22 } else { 0 }
            + if strat_kind == Some(GoalStrategyKind::HoneCraft) {
                26
            } else {
                0
            }
            + emotional_load / 3
            + jitter(12);
        candidates.push((
            sc,
            DesireDecision {
                kind: "craft_hone",
                target_node: bed_node.clone(),
                focus_actor: None,
                reason_zh: format!("回屋閉門細細擦拭打磨【{}】以定心神", a.bound_weapon.name),
            },
        ));
    }
    let has_cross_town_kin = a
        .mind
        .ltm
        .social
        .values()
        .any(|s| s.warmth >= 25 && !s.target_region_zh.is_empty());
    let unwind_min_copper = if a.controller_id.is_some() {
        8 + OFFLINE_PLAYER_COPPER_RESERVE
    } else {
        8
    };
    if !is_deep_night
        && tav_opt.is_some()
        && a.copper >= unwind_min_copper
        && (fatigue >= 30
            || emotional_load >= 24
            || strat_kind == Some(GoalStrategyKind::SeekCrossTownNews)
            || (has_cross_town_kin && fatigue >= 18 && innate.temperament.approach_avoid > 12))
    {
        // 只前往真實有空位的餐飲場所或鄉村集場；全鎮滿座則放棄此念頭，絕不踢去馬路罰站！
        let unwind_dst_opt = if let Some(ref ry) = rural_yard_opt {
            a.mind.ltm.known_nodes.contains(ry.as_str()).then_some(ry.as_str())
        } else {
            pick_open_dining_venue(false)
        };
        if let Some(unwind_dst) = unwind_dst_opt {
            let sc = 28
                + fatigue / 2
                + emotional_load / 2
                + i32::from(innate.temperament.approach_avoid) / 3
                + if has_cross_town_kin { 10 } else { 0 }
                + if strat_kind == Some(GoalStrategyKind::SeekCrossTownNews) {
                    26
                } else {
                    0
                }
                + jitter(13);
            candidates.push((
                sc,
                DesireDecision {
                    kind: "tavern_unwind",
                    target_node: unwind_dst.to_string(),
                    focus_actor: None,
                    reason_zh: unwind_reason_zh(unwind_dst),
                },
            ));
        }
    }

    for (sc, d) in &mut candidates {
        *sc += offline_policy_bias(a, d.kind);
    }

    if must_leave_current_venue {
        if let Some((_, d)) = candidates
            .iter()
            .filter(|(_, d)| d.target_node != a.node_id)
            .max_by_key(|(sc, _)| *sc)
            .cloned()
        {
            return d;
        }
        let leave_target = if bed_node != a.node_id {
            bed_node
        } else {
            local_work_node.clone()
        };
        return DesireDecision {
            kind: "home_meal_rest",
            target_node: leave_target,
            focus_actor: None,
            reason_zh: "用罷歇夠起身結帳騰出座位，返回住處".to_string(),
        };
    }

    candidates
        .into_iter()
        .max_by_key(|(sc, _)| *sc)
        .map(|(_, d)| d)
        .unwrap_or(DesireDecision {
            kind: "walk_work",
            target_node: local_work_node,
            focus_actor: None,
            reason_zh: "前往當值處幹活".to_string(),
        })
}
