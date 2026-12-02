//! 全島五大核心城鎮商業餐飲與糧行分流契約（實體座位上限 × 自然翻桌 × 客群分流 × 玩家櫃台互動）。
//!
//! 統一管理白鷗港、鷗尾漁港、西峽渡口、灰松林驛與北岬燈塔的商業飲食與糧行節點，
//! 取代原本寫死在白鷗港的 `is_wgh` 特例，並讓 `desire_sim.rs`、`actions.rs` 與 `scene_objects.rs`
//! 共用單一真相來源。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::clock_and_lang::SolarClockSnapshot;
use super::household_economy::household_bucket_key;
use super::mind::EventPublicity;
use super::movement::{add_carry_item, push_breath};
use super::persona::ValueAxis;
use super::sim_tick::broadcast_scene_event;
use super::types::{CarryItem, IslandWorldDelta, SpatialNodeDef, UnifiedMindBody, WorldStaticDoc};

/// 每響鐘預建一次之 $O(N)$ 全島家戶存糧、活躍債契與商業場所即時在席＋在途容量表（單人決策嚴守 $O(1)$，杜絕整鐘集體搶座超載）
pub struct BellDecisionIndex {
    pub hh_larders: BTreeMap<String, u32>,
    pub debtor_to_creditor: BTreeMap<String, (String, bool)>,
    pub creditor_to_overdue_debtor: BTreeMap<String, String>,
    pub debtors_with_unpaid_record: BTreeSet<String>,
    pub venue_load: BTreeMap<String, usize>,
    /// 各核心鎮真實營業中之鋪主索引（`town_cell_id -> Vec<(actor_id, work_node, shop_kind)>`），供 $O(1)$ 買家媒合。
    pub shop_buyers_by_town: BTreeMap<u32, Vec<(String, String, &'static str)>>,
    /// 農戶已開墾田地索引（`owner_id -> (node_id, earliest_mature_day)`），供 $O(1)$ 查詢成熟田。
    pub farm_plot_by_owner: BTreeMap<String, (String, i64)>,
}

impl BellDecisionIndex {
    pub fn build(doc: &WorldStaticDoc, delta: &IslandWorldDelta) -> Self {
        let hh_larders = super::household_economy::build_household_larder_index(delta);
        let mut debtor_to_creditor = BTreeMap::new();
        let mut creditor_to_overdue_debtor = BTreeMap::new();
        let mut debtors_with_unpaid_record = BTreeSet::new();
        for c in delta.contracts.values() {
            if c.status == "open" || c.status == "defaulted" || c.status == "written_off" {
                debtors_with_unpaid_record.insert(c.debtor_id.clone());
            }
            if c.status != "open" && c.status != "defaulted" {
                continue;
            }
            let can_ext = !c.note_zh.contains("〔已寬限〕")
                && !c.note_zh.contains("〔拒寬限〕")
                && !c.creditor_id.starts_with("pl:")
                && delta
                    .actors
                    .get(&c.creditor_id)
                    .is_some_and(|cr| cr.controller_id.is_none());
            debtor_to_creditor.insert(c.debtor_id.clone(), (c.creditor_id.clone(), can_ext));
            if c.status == "defaulted" {
                creditor_to_overdue_debtor.insert(c.creditor_id.clone(), c.debtor_id.clone());
            }
        }
        let mut venue_load: BTreeMap<String, usize> = BTreeMap::new();
        for (nid, set) in &delta.node_occupants {
            if venue_seat_capacity(nid).is_some() {
                venue_load.insert(nid.clone(), set.len());
            }
        }
        let mut shop_buyers_by_town: BTreeMap<u32, Vec<(String, String, &'static str)>> =
            BTreeMap::new();
        for a in delta.actors.values() {
            if !a.alive || !a.setup_done {
                continue;
            }
            let enroute = a
                .walk_goal_enter_node
                .as_deref()
                .or_else(|| a.route_plan.back().map(String::as_str));
            if let Some(dst) = enroute
                && dst != a.node_id
                && venue_seat_capacity(dst).is_some()
            {
                *venue_load.entry(dst.to_string()).or_insert(0) += 1;
            }
            if let Some(wnd) = doc.nodes.get(&a.work_node)
                && wnd.kind == "shop"
                && super::shop_leases::actor_operates_shop(delta, &a.actor_id, &a.work_node)
            {
                let tcid = super::rural_migrate::nearest_core_town_cell_id(doc, wnd.cell_id);
                let skind = super::shop_leases::infer_shop_kind(wnd);
                shop_buyers_by_town.entry(tcid).or_default().push((
                    a.actor_id.clone(),
                    a.work_node.clone(),
                    skind,
                ));
            }
        }
        let mut farm_plot_by_owner: BTreeMap<String, (String, i64)> = BTreeMap::new();
        for plot in delta.farm_plots.values() {
            farm_plot_by_owner
                .entry(plot.owner_id.clone())
                .and_modify(|e| {
                    if plot.mature_day < e.1 {
                        *e = (plot.node_id.clone(), plot.mature_day);
                    }
                })
                .or_insert_with(|| (plot.node_id.clone(), plot.mature_day));
        }
        Self {
            hh_larders,
            debtor_to_creditor,
            creditor_to_overdue_debtor,
            debtors_with_unpaid_record,
            venue_load,
            shop_buyers_by_town,
            farm_plot_by_owner,
        }
    }

    pub fn larder_of(&self, a: &UnifiedMindBody) -> u32 {
        self.hh_larders
            .get(&household_bucket_key(a))
            .copied()
            .unwrap_or(0)
    }

    pub fn venue_load_of(&self, nid: &str) -> usize {
        self.venue_load.get(nid).copied().unwrap_or(0)
    }

    pub fn record_venue_route(&mut self, from_nid: &str, to_nid: &str) {
        if from_nid == to_nid {
            return;
        }
        if venue_seat_capacity(from_nid).is_some()
            && let Some(c) = self.venue_load.get_mut(from_nid)
        {
            *c = c.saturating_sub(1);
        }
        if venue_seat_capacity(to_nid).is_some() {
            *self.venue_load.entry(to_nid.to_string()).or_insert(0) += 1;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VenueKind {
    /// 主酒館（1~2 鐘翻桌，餐飲／飲酒／補糧）
    Tavern,
    /// 碼頭／漁市熱湯酒寮（高翻桌 1 鐘，魚湯／麥酒）
    DockShack,
    /// 專營市集／漁市糧行（0 鐘隨買即走，專責家戶補倉不佔餐桌）
    GrainHall,
    /// 雅致茶酒樓（1~2 鐘，香料紅茶／炙魚乾）
    Teahouse,
    /// 中型城鎮複合茶寮糧棧／暖湯灶房（1 鐘快食堂食 ＋ 隨買即走秤糧）
    TeaGrainHall,
}

#[derive(Debug, Clone, Copy)]
pub struct CommercialVenueSpec {
    pub node_id: &'static str,
    pub town_slug: &'static str,
    pub name_zh: &'static str,
    pub kind: VenueKind,
    pub seat_cap: usize,
    pub min_meal_price: i64,
}

/// 全島五大核心城鎮商業餐飲與糧行統一規格表（依擴編後 3,000 人實際各鎮規模配置實體席位，白鷗港城外關廂獨立設點分流）。
pub const ALL_COMMERCIAL_VENUES: &[CommercialVenueSpec] = &[
    // 1. 白鷗港（城內 263 + 牆外關廂 516 ≈ 779 人，6 店 138 席）
    CommercialVenueSpec {
        node_id: "oi:white_gull_harbor:rusty_anchor_tavern",
        town_slug: "white_gull_harbor",
        name_zh: "鏽錨酒館",
        kind: VenueKind::Tavern,
        seat_cap: 28,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:white_gull_harbor:saltwave_shack",
        town_slug: "white_gull_harbor",
        name_zh: "鹹浪碼頭酒寮",
        kind: VenueKind::DockShack,
        seat_cap: 24,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:white_gull_harbor:tidewatch_teahouse",
        town_slug: "white_gull_harbor",
        name_zh: "望潮茶酒樓",
        kind: VenueKind::Teahouse,
        seat_cap: 18,
        min_meal_price: 4,
    },
    CommercialVenueSpec {
        node_id: "oi:white_gull_harbor:grain_market_hall",
        town_slug: "white_gull_harbor",
        name_zh: "白鷗市集糧行",
        kind: VenueKind::GrainHall,
        seat_cap: 18,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:white_gull_harbor:south_gate_inn",
        town_slug: "white_gull_harbor",
        name_zh: "南關車馬客棧",
        kind: VenueKind::TeaGrainHall,
        seat_cap: 26,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:white_gull_harbor:shipyard_canteen",
        town_slug: "white_gull_harbor",
        name_zh: "船塢熱湯飯寮",
        kind: VenueKind::DockShack,
        seat_cap: 24,
        min_meal_price: 2,
    },
    // 2. 鷗尾漁港（~582 人，全島第二大鎮／黑潮漁鹽重鎮，3 店 96 席）
    CommercialVenueSpec {
        node_id: "oi:gull_tail_port:rusty_anchor_tavern",
        town_slug: "gull_tail_port",
        name_zh: "鷗尾漁港木桶酒館",
        kind: VenueKind::Tavern,
        seat_cap: 38,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:gull_tail_port:saltwave_shack",
        town_slug: "gull_tail_port",
        name_zh: "黑潮魚湯酒寮",
        kind: VenueKind::DockShack,
        seat_cap: 36,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:gull_tail_port:grain_market_hall",
        town_slug: "gull_tail_port",
        name_zh: "漁市鹽糧行",
        kind: VenueKind::GrainHall,
        seat_cap: 22,
        min_meal_price: 2,
    },
    // 3. 西峽渡口（~436 人，海峽商渡與帆駁港，2 店 68 席）
    CommercialVenueSpec {
        node_id: "oi:west_strait_ferry:rusty_anchor_tavern",
        town_slug: "west_strait_ferry",
        name_zh: "西峽渡口木桶酒館",
        kind: VenueKind::Tavern,
        seat_cap: 38,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:west_strait_ferry:grain_market_hall",
        town_slug: "west_strait_ferry",
        name_zh: "渡頭茶糧棧",
        kind: VenueKind::TeaGrainHall,
        seat_cap: 30,
        min_meal_price: 3,
    },
    // 4. 灰松林驛（~366 人，150 km 東西驛道強制中繼大驛站，2 店 60 席）
    CommercialVenueSpec {
        node_id: "oi:greypine_post:rusty_anchor_tavern",
        town_slug: "greypine_post",
        name_zh: "灰松林驛木桶酒館",
        kind: VenueKind::Tavern,
        seat_cap: 34,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:greypine_post:tidewatch_teahouse",
        town_slug: "greypine_post",
        name_zh: "松香茶寮糧棧",
        kind: VenueKind::TeaGrainHall,
        seat_cap: 26,
        min_meal_price: 3,
    },
    // 5. 北岬燈塔（~261 人，玄武岩斷崖石堡港，2 店 48 席）
    CommercialVenueSpec {
        node_id: "oi:north_cape_beacon:rusty_anchor_tavern",
        town_slug: "north_cape_beacon",
        name_zh: "北岬燈塔木桶酒館",
        kind: VenueKind::Tavern,
        seat_cap: 26,
        min_meal_price: 2,
    },
    CommercialVenueSpec {
        node_id: "oi:north_cape_beacon:saltwave_shack",
        town_slug: "north_cape_beacon",
        name_zh: "避風暖湯灶房",
        kind: VenueKind::TeaGrainHall,
        seat_cap: 22,
        min_meal_price: 2,
    },
];

pub fn venue_spec(node_id: &str) -> Option<&'static CommercialVenueSpec> {
    ALL_COMMERCIAL_VENUES.iter().find(|v| v.node_id == node_id)
}

/// 場所實體座位／櫃前接待上限（對齊室內桌椅配置，取代人為抽籤分流）。
pub fn venue_seat_capacity(node_id: &str) -> Option<usize> {
    if let Some(spec) = venue_spec(node_id) {
        return Some(spec.seat_cap);
    }
    if node_id.ends_with(":rusty_anchor_tavern") {
        Some(16)
    } else {
        None
    }
}

/// 依場所自然翻桌率回傳最長坐席鐘點（專營糧行 0 鐘即走、碼頭酒寮與茶糧棧 1 鐘高翻桌、酒館／茶樓 1~2 鐘）。
pub fn venue_max_dwell_bells(node_id: &str, hunger: i32) -> i64 {
    match venue_spec(node_id).map(|s| s.kind) {
        Some(VenueKind::GrainHall) => 0,
        Some(VenueKind::DockShack | VenueKind::TeaGrainHall) => 1,
        Some(VenueKind::Tavern | VenueKind::Teahouse) | None => {
            if hunger < 42 {
                1
            } else {
                2
            }
        }
    }
}

pub fn is_grain_restock_venue(node_id: &str) -> bool {
    matches!(
        venue_spec(node_id).map(|s| s.kind),
        Some(VenueKind::GrainHall | VenueKind::TeaGrainHall)
    )
}

pub fn is_indoor_dining_venue(node_id: &str) -> bool {
    match venue_spec(node_id).map(|s| s.kind) {
        Some(VenueKind::GrainHall) => false,
        Some(
            VenueKind::Tavern
            | VenueKind::DockShack
            | VenueKind::Teahouse
            | VenueKind::TeaGrainHall,
        ) => true,
        None => venue_seat_capacity(node_id).is_some(),
    }
}

/// 是否為酒館之外的分流餐飲／茶糧分店（支援獨立收帳或主酒館耗糧共帳）。
pub fn is_branch_dining_venue(node_id: &str) -> bool {
    matches!(
        venue_spec(node_id).map(|s| s.kind),
        Some(VenueKind::DockShack | VenueKind::Teahouse | VenueKind::TeaGrainHall)
    )
}

pub fn npc_meal_price(venue_nid: &str, base_home_meal_price: i64) -> i64 {
    venue_spec(venue_nid).map_or(base_home_meal_price, |s| {
        base_home_meal_price.max(s.min_meal_price)
    })
}

/// 依城鎮與客群身分，回傳堂食優先候選順序（僅納入真實存在於靜態世界之節點）。
pub fn pick_open_dining_venue<'a>(
    doc: &'a WorldStaticDoc,
    town_slug: &str,
    tav_opt: Option<&'a str>,
    plaza_opt: Option<&'a str>,
    is_port_trade_role: bool,
    is_upscale_patron: bool,
    allow_plaza_fallback: bool,
    mut can_use: impl FnMut(&str) -> bool,
) -> Option<&'a str> {
    let mut shacks: Vec<&'static str> = Vec::new();
    let mut teahouses: Vec<&'static str> = Vec::new();
    let mut tea_grains: Vec<&'static str> = Vec::new();
    for spec in ALL_COMMERCIAL_VENUES {
        if spec.town_slug != town_slug || !doc.nodes.contains_key(spec.node_id) {
            continue;
        }
        match spec.kind {
            VenueKind::DockShack => shacks.push(spec.node_id),
            VenueKind::Teahouse => teahouses.push(spec.node_id),
            VenueKind::TeaGrainHall => tea_grains.push(spec.node_id),
            VenueKind::Tavern | VenueKind::GrainHall => {}
        }
    }
    let mut ordered: Vec<&'a str> = Vec::with_capacity(8);
    if is_port_trade_role {
        ordered.extend(shacks);
        ordered.extend(tea_grains);
        if let Some(t) = tav_opt {
            ordered.push(t);
        }
        ordered.extend(teahouses);
    } else if is_upscale_patron {
        ordered.extend(teahouses);
        ordered.extend(tea_grains);
        if let Some(t) = tav_opt {
            ordered.push(t);
        }
        ordered.extend(shacks);
    } else {
        if let Some(t) = tav_opt {
            ordered.push(t);
        }
        ordered.extend(tea_grains);
        ordered.extend(shacks);
        ordered.extend(teahouses);
    }
    if allow_plaza_fallback && let Some(p) = plaza_opt {
        ordered.push(p);
    }
    for cand in ordered {
        if can_use(cand) {
            return Some(cand);
        }
    }
    None
}

/// 取得本鎮專責「家戶補倉隨買即走」之糧行或茶糧棧節點。
pub fn town_grain_restock_venue(doc: &WorldStaticDoc, town_slug: &str) -> Option<&'static str> {
    ALL_COMMERCIAL_VENUES
        .iter()
        .find(|s| {
            s.town_slug == town_slug
                && matches!(s.kind, VenueKind::GrainHall | VenueKind::TeaGrainHall)
                && doc.nodes.contains_key(s.node_id)
        })
        .map(|s| s.node_id)
}

pub fn turnover_reason_zh(node_id: &str) -> &'static str {
    match venue_spec(node_id).map(|s| s.kind) {
        Some(VenueKind::GrainHall) => "提著剛秤妥的家常口糧走出糧行，把櫃前位子讓給後頭街坊",
        Some(VenueKind::DockShack) => "喝完熱騰騰的鮮魚湯結帳起身，快步回港坪趕潮上工",
        Some(VenueKind::Teahouse) => "品罷熱茶談妥商情，結帳離座步入街市",
        Some(VenueKind::TeaGrainHall) => "吃完熱食順手提上秤好的乾糧袋，結帳騰出坐席步入街市",
        Some(VenueKind::Tavern) | None => "吃飽喝足結帳離席把座位騰出來，走到廣場商街與港坪透透氣",
    }
}

pub fn buy_meal_reason_zh(node_id: &str) -> String {
    if let Some(spec) = venue_spec(node_id) {
        match spec.kind {
            VenueKind::DockShack => {
                format!("腹中飢餓鑽進{}叫碗滾燙鮮魚湯配黑麥餅", spec.name_zh)
            }
            VenueKind::Teahouse => {
                format!("腹中飢餓上{}點份肉乾熱茶歇腳果腹", spec.name_zh)
            }
            VenueKind::TeaGrainHall => {
                format!("腹中飢餓進{}吃碗熱湯熱餅順道歇腳", spec.name_zh)
            }
            VenueKind::Tavern => format!("腹中飢餓進{}找張空桌點份熱食果腹", spec.name_zh),
            VenueKind::GrainHall => {
                format!("在{}櫃前順手買塊黑麥餅充飢", spec.name_zh)
            }
        }
    } else {
        "見各間酒肆暫時客滿，轉往市集廣場露天食攤買份熱餅與鹹魚湯".to_string()
    }
}

pub fn restock_reason_zh(node_id: &str, can_settle: bool) -> String {
    if let Some(spec) = venue_spec(node_id)
        && matches!(spec.kind, VenueKind::GrainHall | VenueKind::TeaGrainHall)
    {
        return format!("見家裡米缸漸淺，赴{}秤幾斤黑麥乾糧與粗鹽魚乾", spec.name_zh);
    }
    if can_settle {
        "見家裡米缸漸淺，赴集場酒館添置口糧".to_string()
    } else {
        "見糧行與酒館人手正忙，先到市集廣場露天糧攤採買家常口糧".to_string()
    }
}

pub fn unwind_reason_zh(node_id: &str) -> String {
    if let Some(spec) = venue_spec(node_id) {
        match spec.kind {
            VenueKind::DockShack => {
                format!(
                    "傍晚收工後赴{}打杯海鹽麥酒，跟水手腳夫聊聊潮訊",
                    spec.name_zh
                )
            }
            VenueKind::Teahouse => {
                format!(
                    "傍晚收工後上{}臨窗點壺熱茶，聽商客互報各鎮行情",
                    spec.name_zh
                )
            }
            VenueKind::TeaGrainHall => {
                format!(
                    "傍晚收工後到{}喝碗熱茶歇氣，順道打聽各路行旅消息",
                    spec.name_zh
                )
            }
            VenueKind::Tavern | VenueKind::GrainHall => {
                format!("傍晚收工後赴{}小酌一杯，聽街坊閒聊打聽消息", spec.name_zh)
            }
        }
    } else {
        "傍晚收工後見室內客滿，便在市集廣場與街坊閒聊乘涼打聽消息".to_string()
    }
}

pub fn npc_meal_memo_and_event(venue_nid: &str, dname: &str) -> (String, String) {
    if let Some(spec) = venue_spec(venue_nid) {
        match spec.kind {
            VenueKind::DockShack => (
                format!("{dname}在{}吃魚湯熱食", spec.name_zh),
                format!("{dname}在{}點了一碗滾燙鹹魚麥湯", spec.name_zh),
            ),
            VenueKind::Teahouse => (
                format!("{dname}在{}臨窗品茗用膳", spec.name_zh),
                format!("{dname}在{}臨窗點了壺香料紅茶與炙魚乾", spec.name_zh),
            ),
            VenueKind::TeaGrainHall => (
                format!("{dname}在{}點熱湯熱餅充飢", spec.name_zh),
                format!("{dname}在{}點了一碗熱湯與黑麥餅充飢", spec.name_zh),
            ),
            VenueKind::Tavern | VenueKind::GrainHall => (
                format!("{dname}向{}買熱食", spec.name_zh),
                format!("{dname}在{}櫃前點了一份熱騰騰的魚麥熱食", spec.name_zh),
            ),
        }
    } else if venue_nid.ends_with(":plaza") {
        (
            format!("{dname}在市集廣場露天食攤買熱餅魚湯"),
            format!("{dname}在市集廣場露天食攤買了份熱餅與鹹魚湯充飢"),
        )
    } else {
        (
            format!("{dname}向酒館買熱食"),
            format!("{dname}在酒館櫃前點了一份熱騰騰的魚麥熱食"),
        )
    }
}

/// 讓全島五大核心城鎮的本地居民知曉本鎮新增的分流酒寮／茶樓／糧行，免於舊存檔 `known_nodes` 漏掉新店。
pub fn ensure_town_commercial_venues_known_once(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
) {
    let branch_venues: Vec<&CommercialVenueSpec> = ALL_COMMERCIAL_VENUES
        .iter()
        .filter(|s| s.kind != VenueKind::Tavern && doc.nodes.contains_key(s.node_id))
        .collect();
    if branch_venues.is_empty() {
        return;
    }
    let need_updates: Vec<(String, Vec<&'static str>)> = delta
        .actors
        .iter()
        .filter_map(|(aid, a)| {
            if !a.alive {
                return None;
            }
            let mut missing = Vec::new();
            for spec in &branch_venues {
                let prefix = format!("oi:{}:", spec.town_slug);
                if (a.home_node.starts_with(&prefix)
                    || a.work_node.starts_with(&prefix)
                    || a.node_id.starts_with(&prefix))
                    && !a.mind.ltm.known_nodes.contains(spec.node_id)
                {
                    missing.push(spec.node_id);
                }
            }
            if missing.is_empty() {
                None
            } else {
                Some((aid.clone(), missing))
            }
        })
        .collect();
    for (aid, missing) in need_updates {
        if let Some(a) = delta.actors.get_mut(&aid) {
            for nid in missing {
                a.mind.ltm.known_nodes.insert(nid.to_string());
            }
            a.mark_mutated();
        }
    }
}

/// 玩家在全島任一商業分流酒寮／糧行／茶酒樓／茶糧棧櫃台點購熱食、茶飲或秤買乾糧。
pub fn apply_venue_patron_action(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    clock: &SolarClockSnapshot,
    aid: &str,
    node_id: &str,
    param: &str,
    check_quote: impl Fn(i64) -> Result<(), String>,
) -> Result<String, String> {
    let Some(spec) = venue_spec(node_id).filter(|s| s.kind != VenueKind::Tavern) else {
        return Err("請走進對應的酒寮、糧行、茶酒樓或茶糧棧櫃台前再點購。".to_string());
    };
    let item_key = param.split('|').next().unwrap_or(param).trim();
    let vname = spec.name_zh;
    let (allowed, price, memo, ev_msg, reply_msg, hunger_sub, fatigue_sub, ration_qty) =
        match item_key {
            "fish_soup" => (
                matches!(spec.kind, VenueKind::DockShack | VenueKind::TeaGrainHall),
                2_i64,
                format!("{vname}點購鹹魚麥湯配黑麥餅"),
                format!("在{vname}點了一碗滾燙鹹魚麥湯配黑麥餅"),
                format!(
                    "你在{vname}將 2 枚銅幣丟進木台鐵錢箱，端起一海碗滾燙鮮鹹的魚麥熱湯配黑麥餅吃下肚，寒氣與飢腸頓時散去。"
                ),
                48_u8,
                18_u8,
                0_u32,
            ),
            "salt_ale" => (
                matches!(spec.kind, VenueKind::DockShack | VenueKind::TeaGrainHall),
                1_i64,
                format!("{vname}點購海鹽麥酒"),
                format!("在{vname}打了一大杯海鹽麥酒解乏"),
                format!(
                    "你在{vname}付了 1 枚銅幣接過粗陶大杯，冰涼帶麥香的麥酒滑入喉頭，肩背痠乏輕了不少。"
                ),
                10_u8,
                24_u8,
                0_u32,
            ),
            "grain_pack" => (
                matches!(spec.kind, VenueKind::GrainHall | VenueKind::TeaGrainHall),
                2_i64,
                format!("{vname}秤買一包黑麥乾糧"),
                format!("在{vname}秤買了一包黑麥乾糧"),
                format!(
                    "你在{vname}付了 2 枚銅幣，夥計俐落過秤封袋，遞來一包紮實耐放的【黑麥乾糧】。"
                ),
                0_u8,
                0_u8,
                1_u32,
            ),
            "grain_bulk" => (
                matches!(spec.kind, VenueKind::GrainHall | VenueKind::TeaGrainHall),
                5_i64,
                format!("{vname}批購三包黑麥乾糧"),
                format!("在{vname}整袋批買了三包黑麥乾糧"),
                format!(
                    "你在{vname}付了 5 枚銅幣整袋批購，夥計替你紮好三包【黑麥乾糧】放進背囊，夠跑好幾天遠路或補進自家糧箱。"
                ),
                0_u8,
                0_u8,
                3_u32,
            ),
            "spiced_tea" => (
                matches!(spec.kind, VenueKind::Teahouse | VenueKind::TeaGrainHall),
                4_i64,
                format!("{vname}點購香料熱茶與炙魚乾"),
                format!("在{vname}臨窗點了一壺香料熱茶與炙魚乾"),
                format!(
                    "你在{vname}付了 4 枚銅幣臨窗落座，慢飲一壺熱茶配鹹香炙魚乾，口腹滿足、精神煥然一新。"
                ),
                40_u8,
                32_u8,
                0_u32,
            ),
            _ => return Err("請選擇櫃台菜單上提供的茶食或糧袋。".to_string()),
        };
    if !allowed {
        return Err(format!("【{vname}】櫃台目前不供應此品項，請查看店內菜單。"));
    }
    check_quote(price)?;
    if !delta.transfer_copper(
        clock.game_days,
        clock.bell_index,
        "venue_patron",
        aid,
        "municipal_treasury",
        price,
        memo,
    ) {
        return Err(format!(
            "此項茶食糧貨需要 {} 枚銅幣，你手頭銅板不夠。",
            price
        ));
    }
    let pname = {
        let a = delta.actors.get_mut(aid).ok_or("找不到旅人行蹤")?;
        if hunger_sub > 0 {
            a.mind.stm.affect.hunger = a.mind.stm.affect.hunger.saturating_sub(hunger_sub);
        }
        if fatigue_sub > 0 {
            a.fatigue = a.fatigue.saturating_sub(fatigue_sub);
            a.mind.stm.affect.fatigue = a.mind.stm.affect.fatigue.saturating_sub(fatigue_sub);
        }
        if ration_qty > 0 {
            add_carry_item(
                &mut a.backpack,
                CarryItem {
                    slug: "rye_bread".to_string(),
                    name: "黑麥乾糧".to_string(),
                    count: ration_qty,
                    weight_units: 1,
                    ..CarryItem::default()
                },
            );
        }
        a.mind.stm.today_goal_progressed = true;
        a.mark_mutated();
        a.display_name.clone()
    };
    broadcast_scene_event(
        doc,
        delta,
        clock,
        node_id,
        aid,
        &pname,
        EventPublicity::PublicLoud,
        Some("harbor_trade"),
        32,
        12,
        ValueAxis::SurvivalSafety,
        "venue_patron",
        &format!("{pname}{ev_msg}"),
    );
    let a = delta.actors.get_mut(aid).ok_or("找不到旅人行蹤")?;
    push_breath(a, reply_msg.clone());
    Ok(reply_msg)
}

/// 依場所類型組裝全島五大城鎮分流酒寮／糧行／茶酒樓／茶糧棧之室內櫃台與坐席物件。
pub fn append_venue_scene_objects<F>(
    node: &SpatialNodeDef,
    viewer: &UnifiedMindBody,
    objects: &mut Vec<Value>,
    mut push_audit: F,
) where
    F: FnMut(&str, &str, &str, &str, &str, &str),
{
    let Some(spec) = venue_spec(&node.id).filter(|s| s.kind != VenueKind::Tavern) else {
        return;
    };
    let vname = spec.name_zh;
    match spec.kind {
        VenueKind::DockShack => {
            objects.push(json!({
                "object_id": "obj:saltwave_hearth",
                "name": format!("{vname}湯鍋木台"),
                "cue": "大鍋魚湯翻滾冒熱氣，黑麥餅與海鹽麥酒現點現取",
                "desc": "碼頭工人與漁民歇腳打牙祭的木板櫃台，翻桌快、分量足，銅板當場丟進鐵錢箱即可端走熱食。",
                "direct_action": Value::Null,
                "options": [
                    {
                        "id": "venue_patron",
                        "param": "fish_soup|2",
                        "label": "點碗滾燙鹹魚麥湯配黑麥餅 · 2 枚銅幣",
                        "sub": "快速飽腹並驅散海風寒氣（飢餓大減、消乏）",
                    },
                    {
                        "id": "venue_patron",
                        "param": "salt_ale|1",
                        "label": "打大杯海鹽麥酒解乏 · 1 枚銅幣",
                        "sub": "便宜解渴回氣，坐條凳喘口氣",
                    },
                ],
            }));
            push_audit(
                "venue_patron",
                "fish_soup|2",
                "點碗滾燙鹹魚麥湯配黑麥餅 · 2 枚銅幣",
                "碼頭酒寮熱食",
                "object",
                "obj:saltwave_hearth",
            );
            push_audit(
                "venue_patron",
                "salt_ale|1",
                "打大杯海鹽麥酒解乏 · 1 枚銅幣",
                "碼頭酒寮麥酒",
                "object",
                "obj:saltwave_hearth",
            );
            if viewer.ongoing_activity.is_none() && viewer.fatigue >= 12 {
                objects.push(json!({
                    "object_id": "obj:saltwave_bench",
                    "name": "靠門長板木凳",
                    "cue": "可坐下喝口湯歇氣，聽碼頭腳夫互報貨船行情",
                    "desc": "擦得發亮的松木條凳沿牆擺開，正對港灣潮聲與裝卸吆喝。",
                    "direct_action": Value::Null,
                    "options": [{
                        "id": "rest_short",
                        "param": "",
                        "label": "坐條凳短歇回氣",
                        "sub": "片刻消減奔波疲乏並旁聽碼頭風聲",
                    }],
                }));
                push_audit(
                    "rest_short",
                    "",
                    "坐條凳短歇回氣",
                    "酒寮短歇回氣",
                    "object",
                    "obj:saltwave_bench",
                );
            }
        }
        VenueKind::GrainHall => {
            objects.push(json!({
                "object_id": "obj:grain_counter",
                "name": format!("{vname}秤米櫃台"),
                "cue": "麻袋堆疊成牆，現秤黑麥乾糧即買即走（免佔酒館座）",
                "desc": "專供本鎮街坊家戶補倉與行商備糧的官核糧行，銅秤準、出袋快，不設座亦不耽擱工夫。",
                "direct_action": Value::Null,
                "options": [
                    {
                        "id": "venue_patron",
                        "param": "grain_pack|2",
                        "label": "秤買一包黑麥乾糧 · 2 枚銅幣",
                        "sub": "裝入背囊供遠行充飢或補入自家糧箱",
                    },
                    {
                        "id": "venue_patron",
                        "param": "grain_bulk|5",
                        "label": "批買三包家常黑麥乾糧 · 5 枚銅幣",
                        "sub": "一次備齊三份乾糧，省下 1 枚銅幣",
                    },
                ],
            }));
            push_audit(
                "venue_patron",
                "grain_pack|2",
                "秤買一包黑麥乾糧 · 2 枚銅幣",
                "糧行零售乾糧",
                "object",
                "obj:grain_counter",
            );
            push_audit(
                "venue_patron",
                "grain_bulk|5",
                "批買三包家常黑麥乾糧 · 5 枚銅幣",
                "糧行整袋批購",
                "object",
                "obj:grain_counter",
            );
        }
        VenueKind::Teahouse => {
            objects.push(json!({
                "object_id": "obj:tidewatch_counter",
                "name": format!("{vname}臨窗茶櫃"),
                "cue": "銅壺慢煮遠洋香料紅茶，配炙烤鹹魚乾與細麥糕",
                "desc": "清靜雅致的茶酒樓，常有船東、商販、帳房與工坊主在此對帳談價。",
                "direct_action": Value::Null,
                "options": [{
                    "id": "venue_patron",
                    "param": "spiced_tea|4",
                    "label": "點壺香料紅茶配炙魚乾 · 4 枚銅幣",
                    "sub": "精緻茶點飽腹兼大幅恢復精神氣力",
                }],
            }));
            push_audit(
                "venue_patron",
                "spiced_tea|4",
                "點壺香料紅茶配炙魚乾 · 4 枚銅幣",
                "茶酒樓品茗用膳",
                "object",
                "obj:tidewatch_counter",
            );
            if viewer.ongoing_activity.is_none() && viewer.fatigue >= 12 {
                objects.push(json!({
                    "object_id": "obj:tidewatch_seat",
                    "name": "臨窗雕木茶席",
                    "cue": "可靜坐歇氣並聽鄰桌商客論行情",
                    "desc": "鋪著絨墊的方木茶席清靜雅致，隔絕了街巷與碼頭的喧囂。",
                    "direct_action": Value::Null,
                    "options": [{
                        "id": "rest_short",
                        "param": "",
                        "label": "臨窗坐席短歇回氣",
                        "sub": "片刻消減疲乏並旁聽商客風聲",
                    }],
                }));
                push_audit(
                    "rest_short",
                    "",
                    "臨窗坐席短歇回氣",
                    "茶樓短歇回氣",
                    "object",
                    "obj:tidewatch_seat",
                );
            }
        }
        VenueKind::TeaGrainHall => {
            objects.push(json!({
                "object_id": "obj:tea_grain_counter",
                "name": format!("{vname}熱灶與秤糧櫃台"),
                "cue": "一邊爐火溫著熱湯熱茶，一邊銅秤現裝黑麥乾糧袋",
                "desc": "兼顧過客暖胃歇腳與鎮民補倉秤糧的複合鋪面，堂食翻桌快、外帶乾糧不佔座。",
                "direct_action": Value::Null,
                "options": [
                    {
                        "id": "venue_patron",
                        "param": "fish_soup|2",
                        "label": "點碗滾燙熱湯配黑麥餅 · 2 枚銅幣",
                        "sub": "快速飽腹驅寒（飢餓大減、消乏）",
                    },
                    {
                        "id": "venue_patron",
                        "param": "spiced_tea|4",
                        "label": "點壺香料熱茶配炙魚乾 · 4 枚銅幣",
                        "sub": "精緻茶點飽腹兼大幅回氣",
                    },
                    {
                        "id": "venue_patron",
                        "param": "grain_pack|2",
                        "label": "秤買一包黑麥乾糧 · 2 枚銅幣",
                        "sub": "裝入背囊供遠行或補入自家糧箱",
                    },
                    {
                        "id": "venue_patron",
                        "param": "grain_bulk|5",
                        "label": "批買三包家常黑麥乾糧 · 5 枚銅幣",
                        "sub": "整袋批購省下 1 枚銅幣",
                    },
                ],
            }));
            push_audit(
                "venue_patron",
                "fish_soup|2",
                "點碗滾燙熱湯配黑麥餅 · 2 枚銅幣",
                "茶糧棧熱食",
                "object",
                "obj:tea_grain_counter",
            );
            push_audit(
                "venue_patron",
                "spiced_tea|4",
                "點壺香料熱茶配炙魚乾 · 4 枚銅幣",
                "茶糧棧熱茶",
                "object",
                "obj:tea_grain_counter",
            );
            push_audit(
                "venue_patron",
                "grain_pack|2",
                "秤買一包黑麥乾糧 · 2 枚銅幣",
                "茶糧棧零售乾糧",
                "object",
                "obj:tea_grain_counter",
            );
            push_audit(
                "venue_patron",
                "grain_bulk|5",
                "批買三包家常黑麥乾糧 · 5 枚銅幣",
                "茶糧棧整袋批購",
                "object",
                "obj:tea_grain_counter",
            );
            if viewer.ongoing_activity.is_none() && viewer.fatigue >= 12 {
                objects.push(json!({
                    "object_id": "obj:tea_grain_bench",
                    "name": "爐畔長木座",
                    "cue": "可坐下喝口熱湯熱茶歇氣，旁聽行旅商隊風聲",
                    "desc": "緊靠暖灶與糧袋堆的實木長席，簡樸暖和。",
                    "direct_action": Value::Null,
                    "options": [{
                        "id": "rest_short",
                        "param": "",
                        "label": "坐爐畔木座短歇回氣",
                        "sub": "片刻消減疲乏並旁聽行旅消息",
                    }],
                }));
                push_audit(
                    "rest_short",
                    "",
                    "坐爐畔木座短歇回氣",
                    "茶糧棧短歇回氣",
                    "object",
                    "obj:tea_grain_bench",
                );
            }
        }
        VenueKind::Tavern => {}
    }
}
