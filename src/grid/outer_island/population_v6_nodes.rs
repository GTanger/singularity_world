//! 銀鷗島 `population_v6` 空間擴建：白鷗港城外關廂（嚴守城牆內 2.32 ha 不超載）、四座外鎮自然擴坊與 29 座鄉村農漁舍。
//!
//! 所有擴建節點在 `load_static_world_doc()` 載入時確定性注入 `WorldStaticDoc.nodes`（不破壞原始 994 創世種子與 `rural_v5` 測試），
//! 且 100% 維持雙向出口連通、合規地理座標與 `island_substrate` 自動門戶／錨點對齊。

use super::types::{NodeExitDef, SpatialNodeDef, WorldStaticDoc};

#[derive(Debug, Clone, Copy)]
pub struct ExpansionDistrictSpec {
    pub town_slug: &'static str,
    pub cell_id: u32,
    pub anchor_node: &'static str,
    pub street_slug: &'static str,
    pub street_name_zh: &'static str,
    pub street_kind: &'static str,
    pub street_desc: &'static str,
    pub offset_xy: [f64; 2],
    pub dir_from_anchor: &'static str,
    pub dir_to_anchor: &'static str,
    pub house_prefix: &'static str,
    pub house_label_prefix: &'static str,
    pub house_count: usize,
    pub members_per_house: usize,
}

/// 五大核心城鎮擴建坊巷清單（白鷗港全數設於南門外關廂與東灣外港船塢，絕不往 2.32 ha 舊城牆內硬塞）。
///
/// 五鎮新增戶口精算：
/// - 白鷗港城外關廂：86 戶 × 6 口 = 516 人（牆內 263 + 牆外 516 = 779 人）
/// - 鷗尾漁港外擴坊：68 戶 × 6 口 = 408 人（174 + 408 = 582 人）
/// - 西峽渡口外擴坊：58 戶 × 6 口 = 348 人（88 + 348 = 436 人）
/// - 灰松林驛外擴坊：48 戶 × 6 口 = 288 人（78 + 288 = 366 人）
/// - 北岬燈塔外擴坊：31 戶 × 6 口 = 186 人（75 + 186 = 261 人）
/// 合計五鎮新增 291 戶、1,746 人（再加 29 座鄉野村集 87 戶 260 人 = 精確 2,006 人，全島總計 3,000 人）。
pub const CORE_EXPANSION_DISTRICTS: &[ExpansionDistrictSpec] = &[
    // 1. 白鷗港・南門外關廂（緊鄰 south_gate，驛道貨場、車夫與外坊商旅聚落）
    ExpansionDistrictSpec {
        town_slug: "white_gull_harbor",
        cell_id: 4616,
        anchor_node: "oi:white_gull_harbor:south_gate",
        street_slug: "south_suburb_st",
        street_name_zh: "白鷗港・南門外關廂長街",
        street_kind: "street",
        street_desc: "白鷗港八角南城牆外的寬闊關廂碎石大街，往來東西驛道的雙馬篷車在此卸貨歇腳，兩側林立木柵馬廄、車夫飯寮與耐潮石木民宅，既保住城內老街格局，又撐起全島門戶的真實市井煙火。",
        offset_xy: [0.0, 0.85],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "south_suburb_h",
        house_label_prefix: "南關廂民宅",
        house_count: 22,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "white_gull_harbor",
        cell_id: 4616,
        anchor_node: "oi:white_gull_harbor:south_suburb_st",
        street_slug: "wagon_wright_ln",
        street_name_zh: "白鷗港・南關車馬貨場巷",
        street_kind: "alley",
        street_desc: "緊挨南門外關廂西側的車輪修造與大車貨場，修車木匠、卸貨腳夫、馬料商與驛路商隊家眷聚居於此，晴日裡滿院都是松脂漆味與打鐵換輪的叮噹聲。",
        offset_xy: [-0.75, 1.15],
        dir_from_anchor: "west",
        dir_to_anchor: "east",
        house_prefix: "wagon_wright_h",
        house_label_prefix: "車馬坊民宅",
        house_count: 20,
        members_per_house: 6,
    },
    // 2. 白鷗港・東灣外港塢棚（緊鄰 south_dock，遠洋修船工坊、鹽魚醃漬與水手民坊）
    ExpansionDistrictSpec {
        town_slug: "white_gull_harbor",
        cell_id: 4616,
        anchor_node: "oi:white_gull_harbor:south_dock",
        street_slug: "outer_shipyard_ln",
        street_name_zh: "白鷗港・東灣外港船塢坊",
        street_kind: "alley",
        street_desc: "順著港務南棧往外海彎月岸延伸的修船塢棚與水手坊，巨型桐油船架支起雙桅遠洋商船船殼，修船木匠、捻縫工與靠岸水手家眷都在防風石坡下搭起結實木屋。",
        offset_xy: [0.45, 0.75],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "outer_shipyard_h",
        house_label_prefix: "外港船塢宅",
        house_count: 22,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "white_gull_harbor",
        cell_id: 4616,
        anchor_node: "oi:white_gull_harbor:outer_shipyard_ln",
        street_slug: "salt_kiln_ln",
        street_name_zh: "白鷗港・南灣煮鹽曬場巷",
        street_kind: "alley",
        street_desc: "東灣南側迎風開闊的煮鹽鐵釜寮與曬魚長棚，黑潮漁船卸下的銀背海魚在此剖洗醃桶，空氣中終日飄著濃重的海鹽、柴煙與鹹魚乾香氣。",
        offset_xy: [0.15, 1.35],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "salt_kiln_h",
        house_label_prefix: "鹽寮漁戶宅",
        house_count: 22,
        members_per_house: 6,
    },
    // 3. 鷗尾漁港（全島最大黑潮漁鹽重鎮，68 戶）
    ExpansionDistrictSpec {
        town_slug: "gull_tail_port",
        cell_id: 4613,
        anchor_node: "oi:gull_tail_port:south_gate",
        street_slug: "south_cape_fishery_ln",
        street_name_zh: "鷗尾漁港・南岬魚寮巷",
        street_kind: "alley",
        street_desc: "順著鷗尾東南岬灣緩坡綿延的連排鹽漬魚寮與厚石漁宅，家家門前立著晾網木架與粗鹽大桶，是黑潮魚汛期全島最繁忙的捕撈聚落。",
        offset_xy: [0.45, 0.90],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "south_cape_h",
        house_label_prefix: "南岬漁家宅",
        house_count: 18,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "gull_tail_port",
        cell_id: 4613,
        anchor_node: "oi:gull_tail_port:dock",
        street_slug: "salt_pan_ln",
        street_name_zh: "鷗尾漁港・鹽灘木屋巷",
        street_kind: "alley",
        street_desc: "緊貼鷗尾漁港碼頭南岸的潮間鹽灘與醃魚桶倉坊，鹽工、桶匠與漁婦天未亮便挑著魚筐穿梭在濕滑石板間。",
        offset_xy: [0.65, 0.55],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "salt_pan_h",
        house_label_prefix: "鹽灘桶工宅",
        house_count: 18,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "gull_tail_port",
        cell_id: 4613,
        anchor_node: "oi:gull_tail_port:north_gate",
        street_slug: "hull_repair_ln",
        street_name_zh: "鷗尾漁港・修肋船塢巷",
        street_kind: "alley",
        street_desc: "鷗尾北灣背風處的小型漁船修造坊，鋸木架、桐油鍋與漁網織補棚沿坡展開，專替黑潮暗礁刮傷船底的單桅漁船替換肋木。",
        offset_xy: [-0.55, -0.70],
        dir_from_anchor: "north",
        dir_to_anchor: "south",
        house_prefix: "hull_repair_h",
        house_label_prefix: "修船木工宅",
        house_count: 16,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "gull_tail_port",
        cell_id: 4613,
        anchor_node: "oi:gull_tail_port:south_cape_fishery_ln",
        street_slug: "outer_fishmarket_ln",
        street_name_zh: "鷗尾漁港・漁市外坊巷",
        street_kind: "alley",
        street_desc: "接通鷗尾南郊農田與魚市的熱鬧外坊，魚乾商販、菜農與搬運手比鄰而居，每日午市魚麥易貨聲絡繹不絕。",
        offset_xy: [-0.45, 1.35],
        dir_from_anchor: "west",
        dir_to_anchor: "east",
        house_prefix: "outer_fishmarket_h",
        house_label_prefix: "漁市外坊宅",
        house_count: 16,
        members_per_house: 6,
    },
    // 4. 西峽渡口（白鷗水道淺灘短程渡津與環島帆駁樞紐，58 戶）
    ExpansionDistrictSpec {
        town_slug: "west_strait_ferry",
        cell_id: 4321,
        anchor_node: "oi:west_strait_ferry:south_gate",
        street_slug: "shallow_ferry_ln",
        street_name_zh: "西峽渡口・淺灘渡客坊",
        street_kind: "alley",
        street_desc: "西峽南哨柵外的淺水渡船水手與過峽旅商聚居坊，屋簷掛滿防霧魚油燈與潮汐木牌，每日平潮時段擠滿候渡挑夫與對岸散貨商販。",
        offset_xy: [-0.35, 0.85],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "shallow_ferry_h",
        house_label_prefix: "渡客水手宅",
        house_count: 20,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "west_strait_ferry",
        cell_id: 4321,
        anchor_node: "oi:west_strait_ferry:north_gate",
        street_slug: "north_barge_ln",
        street_name_zh: "西峽渡口・北礁帆駁塢",
        street_kind: "alley",
        street_desc: "扼守西岸北行環島航道的帆駁船夫與伐木集材坊，岸邊整齊碼放西岸原木與黑煤木箱，準備順潮北運白鷗總港。",
        offset_xy: [0.35, -0.80],
        dir_from_anchor: "north",
        dir_to_anchor: "south",
        house_prefix: "north_barge_h",
        house_label_prefix: "帆駁船戶宅",
        house_count: 20,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "west_strait_ferry",
        cell_id: 4321,
        anchor_node: "oi:west_strait_ferry:shallow_ferry_ln",
        street_slug: "strait_warehouse_ln",
        street_name_zh: "西峽渡口・西峽行棧巷",
        street_kind: "alley",
        street_desc: "通往東西驛道西端起點的貨棧與轉運腳夫巷，一側堆著對岸渡來的日用雜貨，一側整裝待發前往島心灰松林驛的兩日篷車隊。",
        offset_xy: [0.55, 1.25],
        dir_from_anchor: "east",
        dir_to_anchor: "west",
        house_prefix: "strait_wh_h",
        house_label_prefix: "西峽行棧宅",
        house_count: 18,
        members_per_house: 6,
    },
    // 5. 灰松林驛（150 km 東西驛道單程兩日之島心強制中繼大站，48 戶）
    ExpansionDistrictSpec {
        town_slug: "greypine_post",
        cell_id: 4525,
        anchor_node: "oi:greypine_post:south_gate",
        street_slug: "relay_stable_ln",
        street_name_zh: "灰松林驛・雙驛換馬廄坊",
        street_kind: "alley",
        street_desc: "為貫穿全島一百五十公里東西驛道而擴建的換馬大廄與車夫宿坊，東西往返篷車皆須在此過夜換馬歇腳，草料棚與蹄鐵爐火終日不熄。",
        offset_xy: [0.25, 0.85],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "relay_stable_h",
        house_label_prefix: "換馬驛坊宅",
        house_count: 18,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "greypine_post",
        cell_id: 4525,
        anchor_node: "oi:greypine_post:north_gate",
        street_slug: "greypine_lumber_ln",
        street_name_zh: "灰松林驛・灰松伐木工寮",
        street_kind: "alley",
        street_desc: "緊靠北嶺松林邊緣的堅固柵木伐木坊與鋸木工寮，伐木漢、炭窯師與巡林護衛結群同住，既防冬雪封嶺亦互為犄角戒備林霧灰耳。",
        offset_xy: [-0.35, -0.80],
        dir_from_anchor: "north",
        dir_to_anchor: "south",
        house_prefix: "lumber_camp_h",
        house_label_prefix: "松林木工宅",
        house_count: 16,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "greypine_post",
        cell_id: 4525,
        anchor_node: "oi:greypine_post:relay_stable_ln",
        street_slug: "warm_slope_herb_ln",
        street_name_zh: "灰松林驛・向陽藥農坡坊",
        street_kind: "alley",
        street_desc: "灰松谷地少數背風向陽的沖積緩坡聚落，農戶與精靈藥師開闢出梯狀粗麥田與苦艾曬架，為整條東西驛道與島心商旅供應乾糧與傷藥。",
        offset_xy: [-0.55, 1.25],
        dir_from_anchor: "west",
        dir_to_anchor: "east",
        house_prefix: "warm_slope_h",
        house_label_prefix: "向陽農藥宅",
        house_count: 14,
        members_per_house: 6,
    },
    // 6. 北岬燈塔 / 海風北塢（北航補給與防風石崖塢，31 戶）
    ExpansionDistrictSpec {
        town_slug: "north_cape_beacon",
        cell_id: 4073,
        anchor_node: "oi:north_cape_beacon:south_gate",
        street_slug: "leeward_cliff_ln",
        street_name_zh: "北岬燈塔・背風石崖塢",
        street_kind: "alley",
        street_desc: "嵌在北岬玄武岩斷崖背風凹坡下的厚牆石屋聚落，壓著沉重海石的斜頂擋住常年冷冽海風，住著北航漁戶、採貝人家與守崖石工。",
        offset_xy: [-0.25, 0.85],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "leeward_cliff_h",
        house_label_prefix: "背風石崖宅",
        house_count: 16,
        members_per_house: 6,
    },
    ExpansionDistrictSpec {
        town_slug: "north_cape_beacon",
        cell_id: 4073,
        anchor_node: "oi:north_cape_beacon:dock",
        street_slug: "whale_oil_store_ln",
        street_name_zh: "北岬燈塔・鯨油燈倉坊",
        street_kind: "alley",
        street_desc: "靠近北岬碼頭的熬油石窯與北航補給宿坊，專事煉製長明燈塔油脂、修補北線環島帆駁並安置避風水手家戶。",
        offset_xy: [0.45, 0.65],
        dir_from_anchor: "south",
        dir_to_anchor: "north",
        house_prefix: "whale_oil_h",
        house_label_prefix: "燈倉水手宅",
        house_count: 15,
        members_per_house: 6,
    },
];

pub const RURAL_EXPANSION_HOUSES_PER_BURG: usize = 3;

/// 白鷗港城內連排增密單一真相：將南門外四坊共 44 戶（264 人）直接遷入石牆內既有十條老巷，
/// 其餘 42 戶（252 人）暫留南門外關廂（保留待後續分流衛星村）。
/// 回傳 `(inner_street_id, inner_alley_name_zh, local_house_num)`。
pub fn wgh_relocated_inner_alley_for_house(
    house_id: &str,
) -> Option<(&'static str, &'static str, usize)> {
    let suffix = house_id.strip_prefix("oi:white_gull_harbor:")?;
    if let Some(n_str) = suffix.strip_prefix("south_suburb_h_")
        && let Ok(idx) = n_str.parse::<usize>()
    {
        return match idx {
            11..=14 => Some(("oi:white_gull_harbor:lantern_ln", "石燈巷", idx - 10)),
            15..=18 => Some(("oi:white_gull_harbor:old_well_ln", "老井巷", idx - 14)),
            19..=22 => Some(("oi:white_gull_harbor:south_wall_ln", "南牆根巷", idx - 18)),
            _ => None,
        };
    }
    if let Some(n_str) = suffix.strip_prefix("wagon_wright_h_")
        && let Ok(idx) = n_str.parse::<usize>()
    {
        return match idx {
            9..=12 => Some(("oi:white_gull_harbor:iron_anvil_ln", "鐵砧巷", idx - 8)),
            13..=16 => Some(("oi:white_gull_harbor:cooper_ln", "桶匠巷", idx - 12)),
            17..=20 => Some(("oi:white_gull_harbor:copper_ln", "銅幣巷", idx - 16)),
            _ => None,
        };
    }
    if let Some(n_str) = suffix.strip_prefix("outer_shipyard_h_")
        && let Ok(idx) = n_str.parse::<usize>()
    {
        return match idx {
            11..=14 => Some(("oi:white_gull_harbor:sail_ln", "船帆巷", idx - 10)),
            15..=18 => Some(("oi:white_gull_harbor:rope_ln", "繩索巷", idx - 14)),
            19..=22 => Some(("oi:white_gull_harbor:seabreeze_ln", "海風巷", idx - 18)),
            _ => None,
        };
    }
    if let Some(n_str) = suffix.strip_prefix("salt_kiln_h_")
        && let Ok(idx) = n_str.parse::<usize>()
    {
        return match idx {
            15..=22 => Some(("oi:white_gull_harbor:salted_fish_ln", "鹹魚巷", idx - 14)),
            _ => None,
        };
    }
    None
}

/// 判斷一棟白鷗港民宅是否仍屬南門外關廂（已遷入城牆內老巷之 44 戶回傳 false）。
pub fn wgh_is_outer_suburb_house(home_node: &str) -> bool {
    if wgh_relocated_inner_alley_for_house(home_node).is_some() {
        return false;
    }
    home_node.starts_with("oi:white_gull_harbor:")
        && (home_node.contains("south_suburb_h_")
            || home_node.contains("wagon_wright_h_")
            || home_node.contains("outer_shipyard_h_")
            || home_node.contains("salt_kiln_h_"))
}

/// 濱海三鎮（鷗尾漁港、西峽渡口、北岬燈塔）比照白鷗港之城內連排增密單一真相：
/// - 鷗尾漁港：北門外 68 戶遷入 36 戶（216 人）進城內五條老巷，外坊精簡為 32 戶（192 人）
/// - 西峽渡口：外圍三坊 58 戶遷入 30 戶（180 人）進核心三條老巷，外圍精簡為 28 戶（168 人）
/// - 北岬燈塔：南門外 31 戶遷入 16 戶（96 人）進玄武岩城牆內兩條老巷，南門外精簡為 15 戶（90 人）
/// 合計遷入 82 戶（492 人）。回傳 `(town_slug, cell_id, inner_street_id, inner_alley_name_zh, local_house_num)`。
pub fn coastal_town_relocated_inner_alley_for_house(
    house_id: &str,
) -> Option<(&'static str, u32, &'static str, &'static str, usize)> {
    if let Some(suffix) = house_id.strip_prefix("oi:gull_tail_port:") {
        if let Some(n_str) = suffix.strip_prefix("south_cape_h_")
            && let Ok(idx) = n_str.parse::<usize>()
        {
            return match idx {
                10..=14 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:oyster_ln", "牡蠣殼巷", idx - 9)),
                15..=18 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:net_drying_ln", "曬網巷", idx - 14)),
                _ => None,
            };
        }
        if let Some(n_str) = suffix.strip_prefix("salt_pan_h_")
            && let Ok(idx) = n_str.parse::<usize>()
        {
            return match idx {
                10..=12 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:net_drying_ln", "曬網巷", idx - 5)),
                13..=18 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:kelp_ln", "海藻巷", idx - 12)),
                _ => None,
            };
        }
        if let Some(n_str) = suffix.strip_prefix("hull_repair_h_")
            && let Ok(idx) = n_str.parse::<usize>()
        {
            return match idx {
                8..=12 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:whalebone_ln", "鯨骨巷", idx - 7)),
                13..=16 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:cliff_steps_ln", "石階巷", idx - 12)),
                _ => None,
            };
        }
        if let Some(n_str) = suffix.strip_prefix("outer_fishmarket_h_")
            && let Ok(idx) = n_str.parse::<usize>()
        {
            return match idx {
                8..=10 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:cliff_steps_ln", "石階巷", idx - 3)),
                11..=12 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:whalebone_ln", "鯨骨巷", idx - 5)),
                13..=14 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:oyster_ln", "牡蠣殼巷", idx - 7)),
                15..=16 => Some(("gull_tail_port", 4613, "oi:gull_tail_port:kelp_ln", "海藻巷", idx - 8)),
                _ => None,
            };
        }
    }
    if let Some(suffix) = house_id.strip_prefix("oi:west_strait_ferry:") {
        if let Some(n_str) = suffix.strip_prefix("north_barge_h_")
            && let Ok(idx) = n_str.parse::<usize>()
            && (11..=20).contains(&idx)
        {
            return Some(("west_strait_ferry", 4321, "oi:west_strait_ferry:ferry_row", "渡頭木屋街", idx - 10));
        }
        if let Some(n_str) = suffix.strip_prefix("shallow_ferry_h_")
            && let Ok(idx) = n_str.parse::<usize>()
            && (11..=20).contains(&idx)
        {
            return Some(("west_strait_ferry", 4321, "oi:west_strait_ferry:rope_shed_ln", "纜繩寮巷", idx - 10));
        }
        if let Some(n_str) = suffix.strip_prefix("strait_wh_h_")
            && let Ok(idx) = n_str.parse::<usize>()
            && (9..=18).contains(&idx)
        {
            return Some(("west_strait_ferry", 4321, "oi:west_strait_ferry:star_watch_ln", "望海坡巷", idx - 8));
        }
    }
    if let Some(suffix) = house_id.strip_prefix("oi:north_cape_beacon:") {
        if let Some(n_str) = suffix.strip_prefix("leeward_cliff_h_")
            && let Ok(idx) = n_str.parse::<usize>()
            && (9..=16).contains(&idx)
        {
            return Some(("north_cape_beacon", 4073, "oi:north_cape_beacon:beacon_foot_ln", "塔下石屋巷", idx - 8));
        }
        if let Some(n_str) = suffix.strip_prefix("whale_oil_h_")
            && let Ok(idx) = n_str.parse::<usize>()
            && (8..=15).contains(&idx)
        {
            return Some(("north_cape_beacon", 4073, "oi:north_cape_beacon:driftwood_ln", "拾木灘巷", idx - 7));
        }
    }
    None
}

/// 任一核心港鎮（白鷗港＋漁港＋渡口＋燈塔）已遷入城內／核心老巷之統一查詢入口。
pub fn any_town_relocated_inner_alley_for_house(
    house_id: &str,
) -> Option<(&'static str, &'static str, usize)> {
    if let Some(hit) = wgh_relocated_inner_alley_for_house(house_id) {
        return Some(hit);
    }
    coastal_town_relocated_inner_alley_for_house(house_id)
        .map(|(_, _, inner_st, alley_zh, num)| (inner_st, alley_zh, num))
}

/// 判斷鷗尾漁港、西峽渡口、北岬燈塔之民宅是否仍屬城外／外圍擴坊（已遷入核心老巷者回傳 false）。
pub fn coastal_town_is_outer_suburb_house(home_node: &str) -> bool {
    if coastal_town_relocated_inner_alley_for_house(home_node).is_some() {
        return false;
    }
    (home_node.starts_with("oi:gull_tail_port:")
        && (home_node.contains("south_cape_h_")
            || home_node.contains("salt_pan_h_")
            || home_node.contains("hull_repair_h_")
            || home_node.contains("outer_fishmarket_h_")))
        || (home_node.starts_with("oi:west_strait_ferry:")
            && (home_node.contains("north_barge_h_")
                || home_node.contains("shallow_ferry_h_")
                || home_node.contains("strait_wh_h_")))
        || (home_node.starts_with("oi:north_cape_beacon:")
            && (home_node.contains("leeward_cliff_h_") || home_node.contains("whale_oil_h_")))
}

fn push_exit_unique(node: &mut SpatialNodeDef, exit: NodeExitDef) {
    if !node.exits.iter().any(|e| e.to == exit.to) {
        node.exits.push(exit);
    }
}

/// 在 `load_static_world_doc()` 載入底稿後，確定性注入白鷗港城內連排新宅＋城外精簡關廂、兩座關廂商業飯寮、四鎮外擴坊巷與 29 鄉村農漁舍。
pub fn augment_world_doc_for_population_v6(doc: &mut WorldStaticDoc) {
    if doc.nodes.contains_key("oi:white_gull_harbor:south_suburb_st") {
        return;
    }

    // 1. 注入五大核心城鎮擴建坊巷與對應實體民宅
    for spec in CORE_EXPANSION_DISTRICTS {
        let Some((anchor_pos, anchor_name)) = doc
            .nodes
            .get(spec.anchor_node)
            .map(|n| (n.pos, n.name.clone()))
        else {
            continue;
        };
        let street_id = format!("oi:{}:{}", spec.town_slug, spec.street_slug);
        let street_pos = [
            anchor_pos[0] + spec.offset_xy[0],
            anchor_pos[1] + spec.offset_xy[1],
        ];

        let mut street_exits = vec![NodeExitDef {
            to: spec.anchor_node.to_string(),
            dir: spec.dir_to_anchor.to_string(),
            to_name: anchor_name,
            kind: "town".to_string(),
            milestone_zh: String::new(),
            env_gate: String::new(),
        }];

        for idx in 1..=spec.house_count {
            let hid = format!("oi:{}:{}_{idx:02}", spec.town_slug, spec.house_prefix);
            if let Some((inner_st_id, inner_alley_zh, local_num)) =
                any_town_relocated_inner_alley_for_house(&hid)
                && let Some((inner_pos, inner_name)) = doc
                    .nodes
                    .get(inner_st_id)
                    .map(|n| (n.pos, n.name.clone()))
            {
                let town_zh = town_title_zh(spec.town_slug);
                let hname = format!("{town_zh}・{inner_alley_zh}新宅{local_num}號");
                let side = if local_num % 2 == 0 { 1.0 } else { -1.0 };
                let step = ((local_num - 1) / 2) as f64;
                let hpos = [inner_pos[0] + side * 0.08, inner_pos[1] + step * 0.03];
                let inner_desc = match spec.town_slug {
                    "white_gull_harbor" => format!(
                        "白鷗港石牆內{inner_alley_zh}連排擴建的防潮石木民宅，厚重松木板門緊貼街石，出門幾步便是市集、工坊與深水港埠。"
                    ),
                    "gull_tail_port" => format!(
                        "鷗尾漁港石牆內{inner_alley_zh}連排加建的厚石漁宅，壓海石瓦頂擋風避潮，出門幾步便達魚市、晾網場與黑潮漁棧。"
                    ),
                    "west_strait_ferry" => format!(
                        "西峽渡口老街核心{inner_alley_zh}連排增建的渡港木石商宅，臨街板門寬敞結實，出門轉角即見碼頭棧橋與南北貨行。"
                    ),
                    "north_cape_beacon" => format!(
                        "北岬燈塔玄武岩石牆內{inner_alley_zh}連排築起的高厚避風石屋，厚壁低簷抗禦寒流海風，緊靠燈塔、望樓與避風內塢。"
                    ),
                    _ => format!(
                        "{town_zh}核心老巷{inner_alley_zh}連排擴建的防潮石木民宅，厚重松木板門緊貼街石，鄰里相望煙火綿密。"
                    ),
                };
                doc.nodes.insert(
                    hid.clone(),
                    SpatialNodeDef {
                        id: hid.clone(),
                        cell_id: spec.cell_id,
                        name: hname.clone(),
                        kind: "house".to_string(),
                        desc: inner_desc,
                        pos: hpos,
                        indoor: true,
                        dungeon: false,
                        map_xy: None,
                        exits: vec![NodeExitDef {
                            to: inner_st_id.to_string(),
                            dir: "out".to_string(),
                            to_name: inner_name,
                            kind: "door".to_string(),
                            milestone_zh: String::new(),
                            env_gate: String::new(),
                        }],
                    },
                );
                if let Some(inner_st) = doc.nodes.get_mut(inner_st_id) {
                    push_exit_unique(
                        inner_st,
                        NodeExitDef {
                            to: hid,
                            dir: "in".to_string(),
                            to_name: hname,
                            kind: "door".to_string(),
                            milestone_zh: String::new(),
                            env_gate: String::new(),
                        },
                    );
                }
                continue;
            }

            let hname = format!("{}・{}{idx}號", town_title_zh(spec.town_slug), spec.house_label_prefix);
            let side = if idx % 2 == 0 { 1.0 } else { -1.0 };
            let step = ((idx - 1) / 2) as f64;
            let hpos = [
                street_pos[0] + side * 0.14,
                street_pos[1] + (step - (spec.house_count as f64) * 0.25) * 0.04,
            ];
            doc.nodes.insert(
                hid.clone(),
                SpatialNodeDef {
                    id: hid.clone(),
                    cell_id: spec.cell_id,
                    name: hname.clone(),
                    kind: "house".to_string(),
                    desc: format!(
                        "{}外圍坊巷裡的一棟防潮石木民宅，厚重松木板門與壓石斜頂足以抵禦海島寒霧與秋暴。",
                        town_title_zh(spec.town_slug)
                    ),
                    pos: hpos,
                    indoor: true,
                    dungeon: false,
                    map_xy: None,
                    exits: vec![NodeExitDef {
                        to: street_id.clone(),
                        dir: "out".to_string(),
                        to_name: spec.street_name_zh.to_string(),
                        kind: "door".to_string(),
                        milestone_zh: String::new(),
                        env_gate: String::new(),
                    }],
                },
            );
            street_exits.push(NodeExitDef {
                to: hid,
                dir: "in".to_string(),
                to_name: hname,
                kind: "door".to_string(),
                milestone_zh: String::new(),
                env_gate: String::new(),
            });
        }

        doc.nodes.insert(
            street_id.clone(),
            SpatialNodeDef {
                id: street_id.clone(),
                cell_id: spec.cell_id,
                name: spec.street_name_zh.to_string(),
                kind: spec.street_kind.to_string(),
                desc: spec.street_desc.to_string(),
                pos: street_pos,
                indoor: false,
                dungeon: false,
                map_xy: None,
                exits: street_exits,
            },
        );

        if let Some(anchor) = doc.nodes.get_mut(spec.anchor_node) {
            push_exit_unique(
                anchor,
                NodeExitDef {
                    to: street_id,
                    dir: spec.dir_from_anchor.to_string(),
                    to_name: spec.street_name_zh.to_string(),
                    kind: "town".to_string(),
                    milestone_zh: String::new(),
                    env_gate: String::new(),
                },
            );
        }
    }

    // 2. 注入白鷗港城外關廂兩座實體商業餐飲分流點（避免城外 516 人全擠進城內 4 間老店）
    insert_suburb_commercial_venue(
        doc,
        4616,
        "oi:white_gull_harbor:south_suburb_st",
        "oi:white_gull_harbor:south_gate_inn",
        "白鷗港・南關車馬客棧",
        "南門外關廂長街旁敞亮寬闊的雙層木構大客棧，院外拴著東西驛道剛進港的馬匹，廳內長木桌擺滿熱騰騰的黑麥燉魚湯與鹹肉餅，專供南關住戶與押貨車夫歇腳飽餐。",
        [0.18, 0.08],
    );
    insert_suburb_commercial_venue(
        doc,
        4616,
        "oi:white_gull_harbor:outer_shipyard_ln",
        "oi:white_gull_harbor:shipyard_canteen",
        "白鷗港・船塢熱湯飯寮",
        "東灣外港船塢旁用厚船板搭起的大灶飯寮，整排海鹽魚湯大鍋從清晨滾到暮鐘，專讓滿身木屑與鹽霜的修船工、水手與鹽寮戶即坐即吃、順手稱袋口糧回家。",
        [0.18, 0.06],
    );

    // 3. 29 座活態鄉野村集各擴充 3 棟農漁礦舍（87 棟，直接掛接於既有村場 :yard）
    let mut burg_squares: Vec<(String, u32, [f64; 2], String)> = doc
        .nodes
        .iter()
        .filter_map(|(nid, nd)| {
            if nid.starts_with("oi:burg_") && nid.ends_with(":yard") && !nd.indoor && !nd.dungeon {
                Some((nid.clone(), nd.cell_id, nd.pos, nd.name.clone()))
            } else {
                None
            }
        })
        .collect();
    burg_squares.sort_by(|a, b| a.0.cmp(&b.0));

    for (sq_id, cid, sq_pos, sq_name) in burg_squares {
        let Some(burg_slug) = sq_id.split(':').nth(1).map(str::to_string) else {
            continue;
        };
        let village_title = sq_name.split('・').next().unwrap_or(&burg_slug).to_string();
        for idx in 1..=RURAL_EXPANSION_HOUSES_PER_BURG {
            let hid = format!("oi:{burg_slug}:v6_stead_{idx:02}");
            let hname = format!("{village_title}・外圍農漁舍{idx}號");
            let angle = (idx as f64) * 2.094;
            let hpos = [sq_pos[0] + angle.cos() * 0.16, sq_pos[1] + angle.sin() * 0.16];
            doc.nodes.insert(
                hid.clone(),
                SpatialNodeDef {
                    id: hid.clone(),
                    cell_id: cid,
                    name: hname.clone(),
                    kind: "house".to_string(),
                    desc: format!(
                        "{village_title}村場外圍新闢的石基松木農漁舍，院角堆著乾柴、粗麥與晾曬漁網，與老村場緊密相依。"
                    ),
                    pos: hpos,
                    indoor: true,
                    dungeon: false,
                    map_xy: None,
                    exits: vec![NodeExitDef {
                        to: sq_id.clone(),
                        dir: "out".to_string(),
                        to_name: sq_name.clone(),
                        kind: "door".to_string(),
                        milestone_zh: String::new(),
                        env_gate: String::new(),
                    }],
                },
            );
            if let Some(sq) = doc.nodes.get_mut(&sq_id) {
                push_exit_unique(
                    sq,
                    NodeExitDef {
                        to: hid,
                        dir: "in".to_string(),
                        to_name: hname,
                        kind: "door".to_string(),
                        milestone_zh: String::new(),
                        env_gate: String::new(),
                    },
                );
            }
        }
    }
}

fn insert_suburb_commercial_venue(
    doc: &mut WorldStaticDoc,
    cell_id: u32,
    street_id: &str,
    venue_id: &str,
    name_zh: &str,
    desc: &str,
    offset: [f64; 2],
) {
    let Some((st_pos, st_name)) = doc
        .nodes
        .get(street_id)
        .map(|n| (n.pos, n.name.clone()))
    else {
        return;
    };
    doc.nodes.insert(
        venue_id.to_string(),
        SpatialNodeDef {
            id: venue_id.to_string(),
            cell_id,
            name: name_zh.to_string(),
            kind: "shop".to_string(),
            desc: desc.to_string(),
            pos: [st_pos[0] + offset[0], st_pos[1] + offset[1]],
            indoor: true,
            dungeon: false,
            map_xy: None,
            exits: vec![NodeExitDef {
                to: street_id.to_string(),
                dir: "out".to_string(),
                to_name: st_name,
                kind: "door".to_string(),
                milestone_zh: String::new(),
                env_gate: String::new(),
            }],
        },
    );
    if let Some(st) = doc.nodes.get_mut(street_id) {
        push_exit_unique(
            st,
            NodeExitDef {
                to: venue_id.to_string(),
                dir: "in".to_string(),
                to_name: name_zh.to_string(),
                kind: "door".to_string(),
                milestone_zh: String::new(),
                env_gate: String::new(),
            },
        );
    }
}

fn town_title_zh(slug: &str) -> &'static str {
    match slug {
        "white_gull_harbor" => "白鷗港",
        "gull_tail_port" => "鷗尾漁港",
        "west_strait_ferry" => "西峽渡口",
        "greypine_post" => "灰松林驛",
        "north_cape_beacon" => "北岬燈塔",
        _ => "銀鷗島",
    }
}
