//! 銀鷗島五鎮地景生態自洽之雙邊 `CanonicalArcFact` 因果本末事件表（供 `causal_arcs` 調用）。
//!
//! 嚴格分離五鎮地景（灰松林驛純內陸山林驛道／西峽渡口海峽棧橋／鷗尾漁港黑潮礁灣／海風北塢斷崖燈塔／白鷗港防波石堤），
//! 杜絕內陸山鎮出現「封凍海灣／出海捕魚」等穿幫描述，且每樁本末皆具備「起因危機 → 當場動作 → 白話原話 → 長久印記」。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonicalArcFact {
    pub arc_id: String,
    pub solar_year: i16,
    pub season_zh: &'static str,
    pub town_slug: String,
    pub place_zh: String,
    pub benefactor_id: String,
    pub benefactor_name: String,
    pub recipient_id: String,
    pub recipient_name: String,
    pub crisis_setup_zh: String,
    pub action_climax_zh: String,
    pub spoken_line_zh: String,
    pub lasting_mark_zh: String,
    pub ep_benefactor_zh: String,
    pub ep_recipient_zh: String,
    pub note_benefactor_zh: String,
    pub note_recipient_zh: String,
    pub warmth_delta: i8,
    pub vessel_provenance_for_recipient: Option<String>,
}

pub fn solar_year_zh(yr: i16) -> String {
    let digits = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    yr.abs()
        .to_string()
        .chars()
        .map(|c| {
            c.to_digit(10)
                .and_then(|d| digits.get(d as usize).copied())
                .unwrap_or(c)
        })
        .collect()
}

pub fn juvenile_witness_age(race: &str) -> i16 {
    match race {
        "精靈" => 32,
        "矮人" => 22,
        _ => 10,
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "five distinct town ecologies plus coastal/inland rural burgs kept in one pure table"
)]
pub(super) fn build_town_ecological_arc(
    arc_id: String,
    town_slug: &str,
    town_zh: &str,
    is_coastal: bool,
    ev_year: i16,
    slot_variant: u64,
    a_id: &str,
    a_name: &str,
    a_role: &str,
    b_id: &str,
    b_name: &str,
    b_role: &str,
    b_weapon_name: &str,
) -> CanonicalArcFact {
    let yr_zh = solar_year_zh(ev_year);
    let pick = (slot_variant % 5) as usize;
    let pick6 = (slot_variant % 6) as usize;
    let a_craft_metal = a_role.contains("鍛") || a_role.contains("鐵") || a_role.contains("石");
    let a_craft_herb = a_role.contains("藥") || a_role.contains("醫");

    // 鄉野村塢專屬生態分流（嚴格分離沿海漁鹽村塢 vs 內陸林農礦村塢，徹底杜絕內陸寫出防波石堤／海灣穿幫！）
    if town_slug.starts_with("burg_") {
        return super::causal_arc_rural::build_rural_ecological_arc(
            arc_id,
            town_slug,
            town_zh,
            is_coastal,
            ev_year,
            &yr_zh,
            pick,
            a_id,
            a_name,
            a_role,
            b_id,
            b_name,
            b_role,
            b_weapon_name,
            a_craft_metal,
        );
    }

    match (town_slug, pick) {
        // ── 灰松林驛（純內陸山林驛道、雪封嶺道、灰耳斥候、山澗斷橋、採藥護車）──
        ("greypine_post", 0) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "寒冬",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}東西碎石驛道"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年寒冬大雪封死灰松嶺碎石驛道十餘日，往返白鷗港與西峽渡口的雙馬篷車全數斷絕，巷裡存糧見底"
            ),
            action_climax_zh: format!(
                "{a_name}趁夜踩著沒膝積雪敲開{b_name}家木窗，從自家過冬存貨裡分出半袋粗麥乾糧與兩捆乾松柴塞進爐邊"
            ),
            spoken_line_zh: "雪還沒停，先把爐火生起來，人熬過去開春再算帳".to_string(),
            lasting_mark_zh: format!(
                "那袋雪夜救命糧讓{b_name}一家撐到驛道鏟通，兩戶人家自此在林驛裡成了過命街坊"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年冬大雪封死灰松嶺驛道十餘日，篷車斷絕，我夜裡勻出半袋粗麥與兩捆乾松柴送去幫{b_name}家度過斷炊死劫。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年冬暴雪封嶺斷了過路篷車，家裡米缸見底，全靠{a_name}趁雪夜敲窗送來半袋粗麥與乾松柴才熬過那場寒凍。"
            ),
            note_benefactor_zh: "大雪封嶺斷糧那年曾親手分糧接濟的老街坊".to_string(),
            note_recipient_zh: "雪夜封驛斷炊時送來救命乾糧柴火的恩人街坊".to_string(),
            warmth_delta: 44,
            vessel_provenance_for_recipient: None,
        },
        ("greypine_post", 1) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "金秋",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}北側荒氣山谷"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年秋雨連綿，{b_name}深入灰松北谷辦{b_role}活計時踏滑青苔墜入陡坡扭傷腳踝，谷口又有灰耳哥布林斥候吹骨哨遊蕩，同行者皆不敢折返"
            ),
            action_climax_zh: format!(
                "{a_name}聞訊二話不說拎起麻繩與隨身傢伙冒雨下谷，藉濃霧掩護硬把動彈不得的{b_name}背回林驛敷上苦艾膏"
            ),
            spoken_line_zh: "抓緊我肩膀別出聲，林驛的人沒有丟在半山腰餵斥候的道理".to_string(),
            lasting_mark_zh: format!(
                "{b_name}養傷半月方能下地，此後每逢{a_name}家屋頂修繕或搬運重料總是第一個趕來搭手"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年秋雨裡{b_name}在北谷墜坡傷了腳踝，外頭灰耳斥候遊蕩，我帶麻繩冒雨下谷將人背回林驛救治。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年秋雨在灰松北谷失足傷踝受困於斥候哨線旁，多虧{a_name}獨自冒雨下谷將我背回林驛撿回一命。"
            ),
            note_benefactor_zh: "當年冒雨入灰松北谷親手背回來的同鎮街坊".to_string(),
            note_recipient_zh: "灰松北谷遇險受困時冒雨將自己背回來的救命恩人".to_string(),
            warmth_delta: 52,
            vessel_provenance_for_recipient: None,
        },
        ("greypine_post", 2) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "仲夏",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}山澗木橋"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年夏末山洪暴漲沖歪林驛西側山澗木橋，狂風更在夜半掀裂了{b_name}家堆放乾貨藥材的後屋木樑"
            ),
            action_climax_zh: format!(
                "{a_name}扛著備用杉木椽子與鐵釘頂著暴雨趕來，踩上濕滑屋脊與{b_name}合力壓住油布、釘死橫樑，雙手被木刺刮得鮮血淋漓"
            ),
            spoken_line_zh: "先把油布四角釘死，這屋裡的吃飯傢伙淋爛了明年全得挨餓受凍".to_string(),
            lasting_mark_zh: format!(
                "屋內存貨保住了大半，但{b_name}心裡清楚欠下{a_name}一樁難還的風雨人情"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年夏末山洪暴雨夜裡{b_name}家後屋險些塌樑，我扛著杉木料冒雨上頂幫忙釘牢才保住屋裡存貨。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年夏末狂風暴雨夜裡家裡屋樑開裂，全靠{a_name}扛杉木冒雨爬上屋頂合力釘死才保住吃飯家當。"
            ),
            note_benefactor_zh: "山洪暴雨夜曾扛木料替對方搶修屋樑的鄰居".to_string(),
            note_recipient_zh: "暴雨掀樑那夜冒險上屋頂遞木搶修的厚道街坊".to_string(),
            warmth_delta: 38,
            vessel_provenance_for_recipient: None,
        },
        ("greypine_post", 3) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "初春",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}驛站車棚"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年開春，{a_name}與{b_name}合夥承接了一批替過嶺雙馬篷車整補護具與乾糧藥包的急單"
            ),
            action_climax_zh: format!(
                "兩人連熬三個通宵趕在車隊發車前交齊貨品，結算銅幣時卻因誰墊的松脂藥材與皮繩耗損更多而當場紅了臉爭執起來"
            ),
            spoken_line_zh: "帳目一筆歸一筆，今天少算兩枚銅板，往後這條巷子裡沒法再合夥"
                .to_string(),
            lasting_mark_zh: format!(
                "{a_name}最後雖主動讓了一成工錢把帳結清，但{b_name}總覺得對方話裡帶刺，此後兩家見面總隔著一層客氣"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年春與{b_name}合包驛車急單，我墊料出力最多，結帳時讓了一成銅板卻還落了埋怨，往後合夥得留神。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年春與{a_name}合辦驛車補給急單，為工料折算爭過幾句，帳雖結清，心裡始終覺得對方算得太精。"
            ),
            note_benefactor_zh: "早年合包驛車急單分帳鬧過彆扭的同鎮鄰居".to_string(),
            note_recipient_zh: "早年合辦驛站活計時因工料分帳留有芥蒂的街坊".to_string(),
            warmth_delta: -20,
            vessel_provenance_for_recipient: None,
        },
        ("greypine_post", _) => {
            let prov = if a_craft_herb {
                format!("太陽曆{yr_zh}年經{a_name}以山谷苦艾蠟油反覆浸養防裂之隨身舊器")
            } else {
                format!("太陽曆{yr_zh}年經{a_name}親手削換老灰松木握柄並纏緊牛筋之隨身舊器")
            };
            CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "金秋",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}石井巷口"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年秋，{b_name}賴以謀生的【{b_weapon_name}】在山道撬石防身時震裂了握柄，偏逢手頭銅幣緊絀換不起新器"
                ),
                action_climax_zh: format!(
                    "{a_name}取來自家陰乾三年的老灰松芯木與浸油牛筋，在燈下替{b_name}重削握柄、打緊銅箍，只收了半價材料本錢"
                ),
                spoken_line_zh: "在灰松林裡討生活，手裡的傢伙鬆一分就是拿命開玩笑".to_string(),
                lasting_mark_zh: format!(
                    "那件重箍握柄的【{b_weapon_name}】{b_name}一直順手用到今天，只是{a_name}偶爾在茶餘提起這樁半價人情，讓好強的{b_name}心裡有些五味雜陳"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年秋替手頭緊的{b_name}用老灰松芯木重箍了【{b_weapon_name}】握柄，只收半價工本。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年秋手裡的【{b_weapon_name}】震裂握柄，靠{a_name}半價換上老灰松木柄才沒耽誤生計。"
                ),
                note_benefactor_zh: "曾親手替對方整修隨身吃飯傢伙的老街坊".to_string(),
                note_recipient_zh: "手頭隨身器物握柄當年全靠對方半價整修加固".to_string(),
                warmth_delta: 26,
                vessel_provenance_for_recipient: Some(prov),
            }
        }

        // ── 西峽渡口（西岸環島帆駁、淺水棧橋、海峽夜霧、倉庫理貨）──
        ("west_strait_ferry", 0) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "金秋",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}環島帆駁棧橋"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年秋潮暴漲，西峽水道暗流突變，滿載林材與黑煤靠岸的環島帆駁崩斷副纜，棧橋上的{b_name}被橫掃的斷纜擦傷險些墜入急流"
            ),
            action_climax_zh: format!(
                "在場的{a_name}眼疾手快飛身探出木樁，一把死死拽住{b_name}後腰皮帶，再用備用麻纜繞樁三圈硬剎住偏擺的船頭"
            ),
            spoken_line_zh: "站穩腳跟別往下看，西峽急流捲進去連船板都撈不回來".to_string(),
            lasting_mark_zh: format!(
                "{b_name}手臂留下一道麻纜灼出的淺疤，從此把{a_name}視作渡頭上最信得過的過命交情"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年秋西峽環島帆駁斷纜橫掃棧橋，我一把拽住險些落海的{b_name}並繞樁剎住船頭。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年秋潮環島帆駁崩斷副纜險將我掃下海峽急流，全靠{a_name}飛身拽住皮帶救回這條命。"
            ),
            note_benefactor_zh: "渡輪斷纜那回在棧橋邊親手拉上來的同鎮熟人".to_string(),
            note_recipient_zh: "西峽棧橋斷纜時拽住自己撿回一命的救命恩人".to_string(),
            warmth_delta: 50,
            vessel_provenance_for_recipient: None,
        },
        ("west_strait_ferry", 1) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "寒冬",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}木桶酒館"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年冬，海峽風浪連封半月加上關稅嚴查，{b_name}押在渡口的貨款遲遲結不下來，連過冬黑煤與口糧都周轉不開"
            ),
            action_climax_zh: format!(
                "{a_name}在木桶酒館角落聽聞難處，沒立字據便從貼身錢袋數出幾枚應急銅幣與一袋黑麥乾糧推過桌面，替{b_name}解了燃眉之急"
            ),
            spoken_line_zh: "渡口討生活誰沒遇過逆風壓船，等開春渡輪通航再慢慢還".to_string(),
            lasting_mark_zh: format!(
                "次年開春{b_name}雖連本帶利補上乾糧與幫工，但心頭始終記著{a_name}在逆風年景裡不落井下石的義氣"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年冬海峽逆風停航，{b_name}貨款卡死，我在木桶酒館私下周轉了銅幣與黑麥助其過冬。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年冬海峽停航壓死生計，多虧{a_name}沒要字據便借出應急銅幣與黑麥乾糧才撐到開春。"
            ),
            note_benefactor_zh: "海峽停航過冬時曾私下周轉接濟過的街坊".to_string(),
            note_recipient_zh: "逆風停航斷炊時不立字據仗義周轉的恩人".to_string(),
            warmth_delta: 40,
            vessel_provenance_for_recipient: None,
        },
        ("west_strait_ferry", 2) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "初春",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}淺水擺渡灘"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年開春退潮過急，{b_name}押運的平底淺水貨駁擱在白鷗海峽泥沙淺灘上，眼看夜潮湧來就要把船腹兩箱鹽布與粗麥浸爛"
            ),
            action_climax_zh: format!(
                "{a_name}捲起褲腳扛來兩塊厚杉跳板，頂著刺骨春潮蹚進齊膝泥水裡，和{b_name}一箱接一箱把貨物全數搶扛上高岸"
            ),
            spoken_line_zh: "泥水濕透衣裳事小，這船粗鹽沾了潮回去怎麼向東家交代".to_string(),
            lasting_mark_zh: format!(
                "那批貨物一件沒損，{b_name}往後每逢貨駁靠岸總先招呼{a_name}家拿頭手好料"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年春潮退急，我蹚冰水扛跳板幫{b_name}把擱淺貨駁上的鹽布乾糧全搶上岸。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年春平底駁船擱淺差點泡爛整批貨，全靠{a_name}捲褲蹚水幫忙搶扛才保住血本。"
            ),
            note_benefactor_zh: "春潮擱淺那回蹚水替對方搶貨上岸的渡口街坊".to_string(),
            note_recipient_zh: "駁船擱淺時蹚進冰水幫忙保住整批貨的厚道鄰人".to_string(),
            warmth_delta: 42,
            vessel_provenance_for_recipient: None,
        },
        ("west_strait_ferry", 3) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "仲夏",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}海峽貨倉"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年夏，{a_name}與{b_name}合租渡口貨倉半間木架囤放轉運林材與鹹魚，盤點交割時卻少了一捆浸油麻纜與三根杉椽"
            ),
            action_climax_zh: format!(
                "兩人在悶熱貨倉裡對著竹籌反覆核對，互相怪對方門栓沒落實，最後{a_name}咬牙自貼折價銅幣替行商補齊才沒丟了口碑"
            ),
            spoken_line_zh: "往後各鎖各的倉門，省得丟了料件連說理的地方都沒有".to_string(),
            lasting_mark_zh: format!(
                "虧空雖由{a_name}墊平，但兩家為了那筆短少舊帳拆夥各自租倉，見面只剩冷淡點頭"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年夏與{b_name}合租海峽貨倉少了料件，我自貼折價保住信譽，自此拆夥不再合倉。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年夏合租渡口貨倉盤點短料，{a_name}雖墊了差額卻話裡暗指我大意，兩家從此生分。"
            ),
            note_benefactor_zh: "合租渡口貨倉盤點短料後拆夥生分的同行".to_string(),
            note_recipient_zh: "因海峽貨倉短料舊帳彼此留有芥蒂的街坊".to_string(),
            warmth_delta: -20,
            vessel_provenance_for_recipient: None,
        },
        ("west_strait_ferry", _) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "金秋",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}海峽燈樁"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年秋霧濃得伸手不見五指，{b_name}隨夜班小渡船從西峽對岸返航時迷失水道方向，船底幾乎擦上暗石堤腳"
            ),
            action_climax_zh: format!(
                "在岸頭守夜的{a_name}聽出霧裡漿聲偏位，連忙挑起兩盞鯨油防風燈跑上高樁，一邊猛敲銅鑼一邊喊出水道轉折口令引船靠岸"
            ),
            spoken_line_zh: "往左打半舵聽著鑼聲進港，右邊石堤底下全是暗漩".to_string(),
            lasting_mark_zh: format!(
                "全船人平安靠穩棧橋後，{b_name}逢年過節總不忘提兩斤好魚乾去{a_name}門前致謝"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年秋濃霧夜裡我挑鯨油燈敲鑼引導迷航的{b_name}平安避開石堤暗漩靠岸。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年秋夜海峽濃霧迷航險撞暗堤，靠{a_name}在燈樁上敲鑼指路才保住全船平安。"
            ),
            note_benefactor_zh: "秋霧夜裡曾敲鑼引航避開暗堤的渡口鄰人".to_string(),
            note_recipient_zh: "濃霧迷航時在燈樁敲鑼引船平安進港的恩人".to_string(),
            warmth_delta: 44,
            vessel_provenance_for_recipient: None,
        },

        // ── 鷗尾漁港（外海黑潮、夜霧暗礁、鹽漬魚寮、修船塢、南岬漁場）──
        ("gull_tail_port", 0) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "金秋",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}外灣鎮海礁"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年秋汛濃霧突鎖鷗尾海道，{b_name}隨小舟收網返航時偏離航標擦撞暗礁，船底滲水受困於黑潮邊緣"
            ),
            action_climax_zh: format!(
                "岸上聽見三聲求救海螺的{a_name}抓起浸油長纜與魚叉燈籠駕舢舨衝入濃霧，拋纜鉤住受損小舟硬是頂著退潮拖回內灣"
            ),
            spoken_line_zh: "把濕網全砍斷棄海裡，保住人跟船骨頭比幾簍魚強".to_string(),
            lasting_mark_zh: format!(
                "那夜同船共纜撿回性命後，每逢魚汛開桶醃鹽，{b_name}總會挑最肥厚的兩尾鹹魚送到{a_name}門前"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年秋汛夜霧鎖灣，{b_name}的小舟擦撞暗礁受困，我提燈駕舢舨拋纜將人船拖回鷗尾內灣。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年秋汛夜霧迷航觸礁，聽見海螺趕來的{a_name}拋纜將我拖回岸邊，這條命是對方從黑潮裡搶回來的。"
            ),
            note_benefactor_zh: "秋汛濃霧觸礁那夜駕舟拖救回港的同港人家".to_string(),
            note_recipient_zh: "夜霧觸礁險葬黑潮時提燈拋纜救命的恩人".to_string(),
            warmth_delta: 52,
            vessel_provenance_for_recipient: None,
        },
        ("gull_tail_port", 1) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "寒冬",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}鹽漬魚寮"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年冬汛結算，{a_name}與{b_name}合用一口鹽漬大槽趕製外銷白鷗港的鹹魚桶，卻因一批粗鹽受潮導致底層兩桶魚乾發酸折價"
            ),
            action_climax_zh: format!(
                "兩人在魚寮油燈下翻開木桶對質，各執一詞怪對方夜裡沒蓋嚴油布，最後{a_name}獨自貼補了折價虧空才沒砸掉交貨船期"
            ),
            spoken_line_zh: "貨先按期送上船，壞掉這兩桶算我認栽，明年我們各開各的鹽槽".to_string(),
            lasting_mark_zh: format!(
                "此後兩家在碼頭碰面雖不撕破臉，合夥醃魚的交情卻自那口受潮鹽槽起徹底散了"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年冬與{b_name}合槽醃魚因粗鹽受潮折了兩桶本錢，我獨自認賠保住船期，自此不再合夥。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年冬與{a_name}合用鹽槽壞了兩桶魚乾，對方雖墊了虧空卻把責任全推過來，此後兩家漸趨疏淡。"
            ),
            note_benefactor_zh: "早年合槽醃魚受潮折本後分道揚鑣的鄰戶".to_string(),
            note_recipient_zh: "因冬汛鹽槽受潮舊帳結下心結的同港街坊".to_string(),
            warmth_delta: -22,
            vessel_provenance_for_recipient: None,
        },
        ("gull_tail_port", 2) => {
            let prov = format!("太陽曆{yr_zh}年經{a_name}替換耐鹽松木握柄並反覆刷上熟桐油之舊器");
            CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "初春",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}修船木棚"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年春汛開捕前夕，{b_name}的近海漁船肋骨開縫、連隨身【{b_weapon_name}】也因長年泡鹽腐朽鬆脫，眼看就要錯過頭批大魚群"
                ),
                action_climax_zh: format!(
                    "{a_name}騰出自家修船棚空位，點著魚油燈連趕兩夜替{b_name}填緊麻絲桐油、順手重包【{b_weapon_name}】握柄，趕在天亮漲潮前推船下水"
                ),
                spoken_line_zh: "春汛大魚不等慢船，先把船縫與傢伙弄牢了再談工錢".to_string(),
                lasting_mark_zh: format!(
                    "那季春汛{b_name}滿艙而歸，從此每回拉船上架檢修只認{a_name}的手藝"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年春汛前連趕兩夜替{b_name}填修漏縫漁船並整固【{b_weapon_name}】，助其趕上頭潮。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年春汛開捕前船漏傢伙壞，多虧{a_name}點燈連夜趕修才沒錯過那季大魚汛。"
                ),
                note_benefactor_zh: "春汛前夕曾連夜幫修船縫與器具的同港漁戶".to_string(),
                note_recipient_zh: "春汛前夕連夜替自己搶修漁船與器物的可靠街坊".to_string(),
                warmth_delta: 44,
                vessel_provenance_for_recipient: Some(prov),
            }
        }
        ("gull_tail_port", 3) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "仲夏",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}外灣魚市"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年盛夏黑潮暖水北推帶來罕見大魚汛，{b_name}起網拉得太滿卻人手不足，滿倉鮮魚眼看要在烈日下悶臭"
            ),
            action_climax_zh: format!(
                "收工路過的{a_name}二話不說拎起冰鹽籮筐跳上船幫手剖洗裝桶，一路幫著把鮮貨全數搶進北角陰涼魚市脫手"
            ),
            spoken_line_zh: "大熱天魚肚子撐不過兩個時辰，先搶進鹽桶裡再喘氣".to_string(),
            lasting_mark_zh: format!(
                "那一船鮮魚全賣了好價錢，{b_name}當場分了三筐肥魚給{a_name}，兩家自此每逢旺汛必互相照應"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年盛夏幫人手不足的{b_name}搶剖整船鮮魚入鹽桶，保住了一季好收成。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年盛夏魚汛滿倉差點悶壞，全靠{a_name}跳上船幫忙剖洗醃鹽才搶下整船好價。"
            ),
            note_benefactor_zh: "盛夏魚汛曾跳船搭手搶剖鮮魚的同港熟友".to_string(),
            note_recipient_zh: "烈日旺汛時二話不說幫忙搶醃滿倉鮮魚的仗義鄰人".to_string(),
            warmth_delta: 38,
            vessel_provenance_for_recipient: None,
        },
        ("gull_tail_port", _) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "寒冬",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}南岬鹽埕"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年冬末寒雨連下七日，南岬鹽埕積水倒灌，{b_name}堆在低窪木棚的粗鹽與醃魚乾眼看就要化成鹹泥"
            ),
            action_climax_zh: format!(
                "{a_name}披上油布蓑衣扛著鐵鍬趕來，陪著{b_name}在泥雨裡硬挖出一道半人深的排水溝，又騰出自家半間高地乾棚暫放鹽袋"
            ),
            spoken_line_zh: "這場冬雨還要下兩夜，先把鹽袋搬上高處再說別的".to_string(),
            lasting_mark_zh: format!(
                "保住那批過冬粗鹽讓{b_name}家免於虧本，往後兩戶在南岬鹽場總是守望相助"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年冬雨倒灌鹽埕，我冒雨幫{b_name}挖溝排水並借出高地乾棚保住整批粗鹽。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年冬雨淹進鹽棚差點毀光家底，靠{a_name}冒雨挖溝又借棚才保住粗鹽與魚乾。"
            ),
            note_benefactor_zh: "冬雨淹鹽埕時曾冒雨挖溝借棚的南岬鄰戶".to_string(),
            note_recipient_zh: "寒雨夜冒險幫忙挖溝搶救粗鹽的恩情街坊".to_string(),
            warmth_delta: 40,
            vessel_provenance_for_recipient: None,
        },

        // ── 海風北塢（北岬峭壁、燈塔油脂火、寒潮孤塢、斷崖背風巷）──
        ("north_cape_beacon", 0) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "寒冬",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}北岬燈塔坡道"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年寒冬狂風裹著冰霰席捲北岬斷崖，挑運燈用油脂上坡的{b_name}在結冰石階失足滑向崖緣"
            ),
            action_climax_zh: format!(
                "迎面巡坡的{a_name}棄掉手裡木桶，整個人撲倒扣住石縫，死死拉住{b_name}的麻布斗篷直到旁人趕來拖上避風石窩"
            ),
            spoken_line_zh: "油撒了還能再熬，人掉下北岬玄武岩可聽不見半聲響".to_string(),
            lasting_mark_zh: format!(
                "{a_name}左膝在冰石上磕出舊傷，每逢陰雨微痠，{b_name}一家則把這份斷崖救命恩記在骨子裡"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年寒冬北岬石階結冰，我在斷崖邊撲身拉住滑倒的{b_name}，膝頭磕傷卻保住一條人命。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年寒冬挑油上北岬燈塔時踏滑冰階險墜懸崖，全靠{a_name}棄桶撲救才活到今天。"
            ),
            note_benefactor_zh: "北岬冰階險墜崖那回親手拉回來的同塢鄰人".to_string(),
            note_recipient_zh: "北岬斷崖結冰石階上捨身拉住自己的救命恩人".to_string(),
            warmth_delta: 54,
            vessel_provenance_for_recipient: None,
        },
        ("north_cape_beacon", 1) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "金秋",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}鯨油儲庫"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年秋夜大風捲落火星，{b_name}值守的鯨油熬煉棚旁堆柴起火，濃煙直逼燈塔過冬儲油桶"
            ),
            action_climax_zh: format!(
                "{a_name}抓起濕帆布與砂袋第一個衝進熱浪，和{b_name}死命把三口滾燙油桶滾出火場並覆砂壓滅餘燼，眉毛都被焦煙熏黃"
            ),
            spoken_line_zh: "油桶一炸整座北岬冬天都得斷燈，先往背風石溝裡滾".to_string(),
            lasting_mark_zh: format!(
                "那晚保住了過冬燈油，北塢上下都知道{a_name}與{b_name}在火場裡結下過命默契"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年秋夜熬油棚走水，我披濕帆布幫{b_name}搶滾出三口鯨油桶撲滅火勢。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年秋夜熬油棚失火危及燈油，全靠{a_name}第一個衝進濃煙合力搶出油桶才免大禍。"
            ),
            note_benefactor_zh: "秋夜油棚走水時並肩滾出鯨油桶的過命同塢".to_string(),
            note_recipient_zh: "熬油棚起火那夜衝進火場搭救保住燈油的恩人".to_string(),
            warmth_delta: 50,
            vessel_provenance_for_recipient: None,
        },
        ("north_cape_beacon", 2) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "初春",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}背風岩灣"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年開春北流回暖、浮木塞滿背風岩灣，{a_name}與{b_name}合夥拉網撈木時卻因一截上好老杉船材的歸屬各不相讓"
            ),
            action_climax_zh: format!(
                "兩人在冷風裡爭到臉紅脖子粗，最後雖按長輩調停鋸成兩半平分，{a_name}仍嫌{b_name}計較太死"
            ),
            spoken_line_zh: "好木頭鋸開兩截誰也做不成大樑，往後各撈各的灣口".to_string(),
            lasting_mark_zh: format!(
                "那截硬生生鋸開的杉木成了北塢茶餘笑談，兩戶自此打照面總帶著三分生硬"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年春在岩灣撈浮木與{b_name}為一根大杉木爭執拆夥，此後各幹各的。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年春與{a_name}合撈浮木鬧到鋸木分家，心裡至今留著一股悶氣。"
            ),
            note_benefactor_zh: "早年岩灣撈浮木爭料拆夥的同塢舊識".to_string(),
            note_recipient_zh: "因那截鋸成兩半的漂流杉木留有心結的鄰戶".to_string(),
            warmth_delta: -20,
            vessel_provenance_for_recipient: None,
        },
        ("north_cape_beacon", 3) => CanonicalArcFact {
            arc_id,
            solar_year: ev_year,
            season_zh: "寒冬",
            town_slug: town_slug.to_string(),
            place_zh: format!("{town_zh}崖下石屋"),
            benefactor_id: a_id.to_string(),
            benefactor_name: a_name.to_string(),
            recipient_id: b_id.to_string(),
            recipient_name: b_name.to_string(),
            crisis_setup_zh: format!(
                "太陽曆{yr_zh}年深冬寒潮連封北岸海道兩旬，補給帆船遲遲進不來，{b_name}家壁爐斷了石炭、灶房只剩半罐鹹菜"
            ),
            action_climax_zh: format!(
                "{a_name}頂著刀割般的北風送來兩筐乾燥漂流柴與半鍋燉海魚，順手替{b_name}把漏風的石牆縫塞滿海草泥"
            ),
            spoken_line_zh: "北岬的冬天熬死過不少外鄉人，屋裡火盆千萬不能斷".to_string(),
            lasting_mark_zh: format!(
                "熬過那場長寒潮後，{b_name}一家每逢開春修屋總先去問{a_name}缺不缺人手"
            ),
            ep_benefactor_zh: format!(
                "太陽曆 {ev_year} 年深冬寒潮封岸，我送去乾柴燉魚並幫{b_name}糊緊石牆縫熬過斷航寒冬。"
            ),
            ep_recipient_zh: format!(
                "太陽曆 {ev_year} 年寒潮斷船家裡斷炭，靠{a_name}頂風送來乾柴熱魚還幫忙補牆才保住全家安好。"
            ),
            note_benefactor_zh: "深冬寒潮斷航時曾送柴補牆接濟的同塢街坊".to_string(),
            note_recipient_zh: "寒潮斷炭時頂風送來柴火燉魚的暖心恩人".to_string(),
            warmth_delta: 42,
            vessel_provenance_for_recipient: None,
        },
        ("north_cape_beacon", _) => {
            let prov = format!("太陽曆{yr_zh}年經{a_name}以北岬黑鐵重打鉚釘並裹上防滑熟革之隨身舊器");
            CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "仲夏",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}石階工坊"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年夏，{b_name}隨身操持的【{b_weapon_name}】在峭壁起網撬石時崩掉鐵箍，北塢偏遠買不到替換新件"
                ),
                action_climax_zh: format!(
                    "{a_name}翻出自留的沉船舊鐵釘，在石爐前敲打半日替{b_name}重打鐵箍、纏上防滑熟革，只換了兩尾鮮魚作謝禮"
                ),
                spoken_line_zh: "北岬買件新傢伙得等下月船班，先用這道熟鐵箍撐著".to_string(),
                lasting_mark_zh: format!(
                    "那件打過沉船鐵箍的【{b_weapon_name}】格外稱手，{b_name}至今常向旁人誇{a_name}手藝實在"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年夏用沉船舊鐵釘替{b_name}重箍【{b_weapon_name}】，只收了兩尾鮮魚作禮。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年夏【{b_weapon_name}】崩箍難買新件，多虧{a_name}用熟鐵重打加固才沒耽誤活計。"
                ),
                note_benefactor_zh: "曾用沉船熟鐵幫其重箍隨身傢伙的同塢鄰人".to_string(),
                note_recipient_zh: "隨身器物崩箍時親手重打鐵箍相助的實在街坊".to_string(),
                warmth_delta: 36,
                vessel_provenance_for_recipient: Some(prov),
            }
        }

        // ── 白鷗港（含牆內巷弄＋南門車馬關廂＋東灣外港船塢，6 種深度本末）──
        _ => match pick6 {
            0 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "金秋",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}東翼防波石堤與支巷"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年秋暴黑潮夜襲海灣，鹹浪越過石堤倒灌巷口，狂風更將{b_name}家屋頂瓦片與橫木掀開大洞"
                ),
                action_climax_zh: format!(
                    "{a_name}頂著鹹濕狂風扛來兩根備用船肋木與麻繩，爬上搖晃屋簷替{b_name}家綁死樑架、壓緊防雨帆布，忙到破曉初鐘才渾身濕透下梯"
                ),
                spoken_line_zh: "先把迎風面壓住，等天亮潮退了我們再重鋪石板".to_string(),
                lasting_mark_zh: format!(
                    "那夜搶修保住了{b_name}一屋生計器具，這份風雨裡遞木搭手的恩情讓兩家往來格外厚實"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年秋暴狂風夜裡扛著船肋木幫{b_name}家綁死掀裂的屋簷，熬到破曉才保住屋裡器具。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年秋暴夜裡自家屋頂險被狂風掀翻，全靠{a_name}冒雨扛來船肋木合力綁牢才免於塌屋。"
                ),
                note_benefactor_zh: "秋暴夜曾扛船肋木替對方搶修屋頂的街坊".to_string(),
                note_recipient_zh: "秋暴掀頂那夜冒著鹹雨扛木搭手的恩情街坊".to_string(),
                warmth_delta: 40,
                vessel_provenance_for_recipient: None,
            },
            1 => {
                let prov = if a_craft_metal {
                    format!("太陽曆{yr_zh}年經{a_name}重新開爐淬火校刃並打緊鐵箍之隨身舊器")
                } else {
                    format!("太陽曆{yr_zh}年經{a_name}以桐油浸麻重包握柄加固之隨身舊器")
                };
                CanonicalArcFact {
                    arc_id,
                    solar_year: ev_year,
                    season_zh: "初春",
                    town_slug: town_slug.to_string(),
                    place_zh: format!("{town_zh}街坊工案"),
                    benefactor_id: a_id.to_string(),
                    benefactor_name: a_name.to_string(),
                    recipient_id: b_id.to_string(),
                    recipient_name: b_name.to_string(),
                    crisis_setup_zh: format!(
                        "太陽曆{yr_zh}年開春趕工之際，{b_name}隨身操持的【{b_weapon_name}】崩裂鬆動，偏逢家中剛交完房租手頭緊絀"
                    ),
                    action_climax_zh: format!(
                        "{a_name}瞧見後把那件【{b_weapon_name}】留到夜裡收工，用自家壓箱好料親手整修加固，隔天一早只收了半價炭料本錢便交還{b_name}"
                    ),
                    spoken_line_zh: "手藝人靠傢伙吃飯，刃口鈍了怎麼養活一屋子人".to_string(),
                    lasting_mark_zh: format!(
                        "{b_name}握著那把重修過的【{b_weapon_name}】順利接下開春活計，心裡一直記著那半價工本背後的情分"
                    ),
                    ep_benefactor_zh: format!(
                        "太陽曆 {ev_year} 年春夜裡用壓箱好料替手頭緊的{b_name}整修加固【{b_weapon_name}】，只收了半價材料本錢。"
                    ),
                    ep_recipient_zh: format!(
                        "太陽曆 {ev_year} 年春隨身【{b_weapon_name}】損壞又缺錢，多虧{a_name}連夜用好料半價整修才沒斷了營生。"
                    ),
                    note_benefactor_zh: "曾連夜用好料替對方半價整修隨身器物的熟人".to_string(),
                    note_recipient_zh: format!("手頭【{b_weapon_name}】當年全靠對方半價整修保住生計"),
                    warmth_delta: 36,
                    vessel_provenance_for_recipient: Some(prov),
                }
            }
            2 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "寒冬",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}市集巷口"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年寒冬連旬風雪令外海商船停靠不得，市集糧價騰貴，{b_name}家裡一時青黃不接"
                ),
                action_climax_zh: format!(
                    "{a_name}從自家儲糧箱裡勻出半袋鹽漬乾糧與幾枚周轉銅幣塞給{b_name}應急，助其熬過開春船班恢復前的難關"
                ),
                spoken_line_zh: "同住一條巷子，總不能看著街坊灶台斷煙".to_string(),
                lasting_mark_zh: format!(
                    "後來{b_name}雖多次幫工送物抵還，但兩邊對這筆舊人情帳的輕重各自留著計較"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年冬船班斷絕糧貴時，勻出半袋鹽漬乾糧與周轉銅幣幫{b_name}家熬過青黃不接。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年冬寒潮斷航手頭緊絀，靠{a_name}勻出乾糧與銅幣應急，這份舊人情至今記在心上。"
                ),
                note_benefactor_zh: "寒冬斷航時曾勻糧周轉接濟過的鄰戶".to_string(),
                note_recipient_zh: "寒冬斷航青黃不接時曾伸手接濟的街坊".to_string(),
                warmth_delta: 32,
                vessel_provenance_for_recipient: None,
            },
            3 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "仲夏",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}港務棧橋"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年夏，靠岸大船急徵人手趕辦一批限時交割的港務大單，做{a_role}的{a_name}與做{b_role}的{b_name}合夥應下差事"
                ),
                action_climax_zh: format!(
                    "兩人頂著烈日趕在退潮前交清貨件，分算銅幣時卻因誰擔的風險重、誰出的耗材多而在棧橋邊爭得面紅耳赤"
                ),
                spoken_line_zh: "銅板可以少拿兩枚，但誰出了死力氣得在明面上講清楚".to_string(),
                lasting_mark_zh: format!(
                    "帳面雖勉強分平，{a_name}與{b_name}心裡卻各自憋了一口氣，往後街頭碰面只剩客套點頭"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年夏與{b_name}合夥趕辦港務急單，分帳時為工料輕重爭執一場，此後不再合夥。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年夏與{a_name}合包港務活計，結算時話不投機留了心結，平素往來轉趨冷淡。"
                ),
                note_benefactor_zh: "合夥趕辦港務急單時因分帳結下心結的同行街坊".to_string(),
                note_recipient_zh: "早年合辦港務大單分帳不歡而散的舊識".to_string(),
                warmth_delta: -18,
                vessel_provenance_for_recipient: None,
            },
            4 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "金秋",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}南門關廂車馬市"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年秋，一輛滿載灰松林驛草藥與炭包的雙馬篷車在南門外泥坡折斷後軸，押貨的{b_name}卡在路中進退兩難、眼看天黑就要誤了城門落鎖"
                ),
                action_climax_zh: format!(
                    "在關廂聽見動靜的{a_name}拉上千斤木槓與備用鐵銷跑去頂起車身，和{b_name}滿手油泥趕在暮鐘前裝妥備軸拉進街口"
                ),
                spoken_line_zh: "天黑前把車拉進關廂棚裡，散在坡上夜裡可保不住這車好貨".to_string(),
                lasting_mark_zh: format!(
                    "那趟車貨毫髮無傷交割清楚，{b_name}日後每次過南門總要在{a_name}門前停步喝口熱茶"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年秋幫在南門外斷軸受困的{b_name}扛槓換銷，趕在落鎖前保住整車炭藥。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年秋押車在南門坡折軸險誤入城，全靠{a_name}扛槓拉銷搶修才保住全車貨物。"
                ),
                note_benefactor_zh: "南門關廂斷軸那回曾扛槓幫修篷車的街坊".to_string(),
                note_recipient_zh: "篷車斷軸受困南門坡時及時搭手搶修的恩人".to_string(),
                warmth_delta: 42,
                vessel_provenance_for_recipient: None,
            },
            _ => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "初春",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}東灣外港船塢"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年春，外港船塢突來兩艘遠洋商船急著補換船殼松板，接單的{b_name}卻遇上熟鐵釘斷貨、眼看就要賠付違約罰金"
                ),
                action_climax_zh: format!(
                    "{a_name}把自家壓箱備用的兩百枚熟鐵船釘與一桶桐油原價拆借出來，幫{b_name}在漲潮試水前趕完交船"
                ),
                spoken_line_zh: "外港遠洋船的招牌砸不得，這批釘子你先拿去頂住".to_string(),
                lasting_mark_zh: format!(
                    "商船如期揚帆後，{b_name}不僅加倍還回新釘，更把{a_name}當成船塢裡最牢靠的自家兄弟"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年春東灣船塢趕工缺釘，我原價拆借熟鐵釘與桐油幫{b_name}免於賠付違約金。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年春船塢急單斷釘險賠大錢，全靠{a_name}原價拆借壓箱鐵釘桐油才按期交船。"
                ),
                note_benefactor_zh: "東灣船塢急單缺料時曾原價借釘相助的同坊熟識".to_string(),
                note_recipient_zh: "船塢斷釘危急關頭拆借壓箱好料救場的厚道鄰人".to_string(),
                warmth_delta: 46,
                vessel_provenance_for_recipient: None,
            },
        },
    }
}
