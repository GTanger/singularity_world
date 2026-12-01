//! 銀鷗島 29 座鄉野村塢專屬生態雙邊因果本末表（嚴格分離沿海漁鹽村塢 vs 內陸林農礦村塢，杜絕一切地景穿幫）。

use super::causal_arc_catalog::CanonicalArcFact;

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "coastal vs inland rural burg ecological arcs kept explicit"
)]
pub(super) fn build_rural_ecological_arc(
    arc_id: String,
    town_slug: &str,
    town_zh: &str,
    is_coastal: bool,
    ev_year: i16,
    yr_zh: &str,
    pick: usize,
    a_id: &str,
    a_name: &str,
    a_role: &str,
    b_id: &str,
    b_name: &str,
    b_role: &str,
    b_weapon_name: &str,
    a_craft_metal: bool,
) -> CanonicalArcFact {
    if is_coastal {
        match pick {
            0 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "金秋",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}潮間礁灘"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年秋大潮提早回漲，{b_name}在{town_zh}外灘收網撿貝時腳卡礁縫，眼看冷浪漫過小腿脫身不得"
                ),
                action_climax_zh: format!(
                    "{a_name}聽見呼喊拎起鐵撬棍衝下濕滑礁石，硬是撬開夾腳碎岩把{b_name}一路架回村塢高坡烤火"
                ),
                spoken_line_zh: "漁網貝簍全丟了，潮頭上來連人都捲得沒影".to_string(),
                lasting_mark_zh: format!(
                    "那場大潮驚魂之後，{b_name}每次趕海退潮總拉著{a_name}搭伴同行，兩戶情同手足"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年秋大潮暴漲，我衝下{town_zh}礁灘撬石救出卡腳的{b_name}。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年秋趕海被礁縫卡腳險遭大潮滅頂，全靠{a_name}拿鐵棍撬石把我拖上高坡。"
                ),
                note_benefactor_zh: "秋潮礁灘上曾撬石救回來的同村鄉親".to_string(),
                note_recipient_zh: "大潮回漲卡腳礁縫時衝下來救命的恩人鄉親".to_string(),
                warmth_delta: 52,
                vessel_provenance_for_recipient: None,
            },
            1 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "仲夏",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}曬魚木架"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年夏末午後驟起黑雲雷雨，{b_name}家鋪滿半個曬場的鹹魚乾與海帶眼看就要淋透發臭，家裡壯丁偏巧出海未歸"
                ),
                action_climax_zh: format!(
                    "{a_name}顧不得收自家零碎，拉著屋裡人扛來大塊舊帆布與竹筐，搶在大雨傾盆前把{b_name}家整場魚乾收進乾倉"
                ),
                spoken_line_zh: "這一曬場鹹魚是你們一家秋稅跟口糧，淋壞了怎麼過冬".to_string(),
                lasting_mark_zh: format!(
                    "收下來的魚乾一斤沒糟蹋，此後兩家在{town_zh}村口曬場總是互相看照風雲"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年夏末雷雨前幫{b_name}搶收整場鹹魚乾進倉，沒讓一家口糧淋壞。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年夏末驟雨家裡沒壯丁，靠{a_name}先顧我家把整場鹹魚搶收進倉才免虧折。"
                ),
                note_benefactor_zh: "夏末驟雨前曾幫搶收整場鹹魚的同村鄰戶".to_string(),
                note_recipient_zh: "驟雨來襲時棄下自家先幫搶收魚乾的厚道鄉親".to_string(),
                warmth_delta: 40,
                vessel_provenance_for_recipient: None,
            },
            2 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "初春",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}小埠石灘"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年春，做{a_role}的{a_name}與做{b_role}的{b_name}合雇一艘環島貨駁把{town_zh}特產運往主鎮換鹽布，結帳時卻為船腳攤派與損耗斤兩起了爭執"
                ),
                action_climax_zh: format!(
                    "兩人在小埠石灘上對著記帳木牌爭了半晌，最後{a_name}多認了三枚銅幣運費把船夫打發走，心裡卻記了這筆悶帳"
                ),
                spoken_line_zh: "這回多出來的船腳算我墊，下回各裝各的船班免得傷和氣".to_string(),
                lasting_mark_zh: format!(
                    "自那趟貨駁拆帳後，兩戶在村裡雖仍低頭不見抬頭見，卻再不合股走貨"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年春與{b_name}合雇貨駁運特產進鎮，因運費攤派鬧得不快，自此各走各的。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年春與{a_name}合包貨駁分攤船腳時話趕話結了疙瘩，往後只點頭少深交。"
                ),
                note_benefactor_zh: "合雇環島貨駁分攤運費時鬧過彆扭的村鄰".to_string(),
                note_recipient_zh: "早年合包貨駁拆帳留有芥蒂的同村舊識".to_string(),
                warmth_delta: -20,
                vessel_provenance_for_recipient: None,
            },
            3 => {
                let prov = format!("太陽曆{yr_zh}年經{a_name}重纏防水麻繩並修整木柄之鄉村舊器");
                CanonicalArcFact {
                    arc_id,
                    solar_year: ev_year,
                    season_zh: "寒冬",
                    town_slug: town_slug.to_string(),
                    place_zh: format!("{town_zh}村頭炭爐"),
                    benefactor_id: a_id.to_string(),
                    benefactor_name: a_name.to_string(),
                    recipient_id: b_id.to_string(),
                    recipient_name: b_name.to_string(),
                    crisis_setup_zh: format!(
                        "太陽曆{yr_zh}年冬，{b_name}常年順手的【{b_weapon_name}】被海風鹽氣蝕斷鐵銷，寒天封路又進不了主鎮打新"
                    ),
                    action_climax_zh: format!(
                        "{a_name}在自家小炭爐前烤熱舊鐵條，替{b_name}重打鐵銷、纏上油麻護手，只換了半籃蛤蜊與熱酒"
                    ),
                    spoken_line_zh: "荒村離鎮遠，傢伙壞了彼此搭手修修就能再用三年".to_string(),
                    lasting_mark_zh: format!(
                        "那件修補妥當的【{b_weapon_name}】陪著{b_name}撐過好幾個寒冬，兩戶往來越發熟絡"
                    ),
                    ep_benefactor_zh: format!(
                        "太陽曆 {ev_year} 年冬在村頭炭爐幫{b_name}重打【{b_weapon_name}】鐵銷並纏油麻，解了封路之急。"
                    ),
                    ep_recipient_zh: format!(
                        "太陽曆 {ev_year} 年冬封路買不到新件，靠{a_name}在炭爐前重打鐵銷修好【{b_weapon_name}】。"
                    ),
                    note_benefactor_zh: "寒冬封路時曾幫修補隨身傢伙的同村鄰居".to_string(),
                    note_recipient_zh: "隨身器物蝕斷時在炭爐前出手修好的實在村鄰".to_string(),
                    warmth_delta: 36,
                    vessel_provenance_for_recipient: Some(prov),
                }
            }
            _ => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "寒冬",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}村塢草棚"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年冬寒潮南下，{town_zh}近海結起薄冰、漁舟連旬出不得灣，{b_name}家米缸見底又缺治寒咳的苦艾乾草"
                ),
                action_climax_zh: format!(
                    "{a_name}冒著鹹冷北風端來半袋粗麥麵、兩串燻魚與一捆乾艾草塞進門裡，堅持開春捕到頭魚再還"
                ),
                spoken_line_zh: "靠海的小村莊風大孤清，鄰居之間不彼此照應誰都熬不過臘月".to_string(),
                lasting_mark_zh: format!(
                    "那捆艾草與乾糧讓{b_name}一家平安熬到解凍，自此兩家成了{town_zh}最鐵的守望鄰居"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年寒潮封灣，我送去粗麥燻魚與乾艾草幫{b_name}家撐過臘月。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年寒潮斷漁家裡缺糧少藥，靠{a_name}雪中送炭才熬到開春解凍。"
                ),
                note_benefactor_zh: "寒潮封灣時曾送糧送藥接濟的同村老鄰".to_string(),
                note_recipient_zh: "臘月封灣斷炊時送來粗麥與艾草的恩人鄉親".to_string(),
                warmth_delta: 44,
                vessel_provenance_for_recipient: None,
            },
        }
    } else {
        match pick {
            0 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "金秋",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}低窪麥田"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年秋霖連日不止，{town_zh}泥炭谷地積水漫過田埂，{b_name}家剛割下的粗麥垛眼看就要泡爛發芽"
                ),
                action_climax_zh: format!(
                    "{a_name}扛起木叉與竹簍踏著沒踝泥漿趕去田裡，連夜幫{b_name}把濕漉漉的麥捆全數搶運上高地乾棚通風晾曬"
                ),
                spoken_line_zh: "泥炭地秋澇來得比山洪還快，先搶進高棚才保得住口糧".to_string(),
                lasting_mark_zh: format!(
                    "保住那季粗麥讓{b_name}家免於冬荒，自此每逢春耕秋收兩戶總是合夥換工"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年秋澇淹田，我踏泥連夜幫{b_name}搶運粗麥上高棚，保住了全戶過冬糧。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年秋澇積水差點泡爛整季麥垛，靠{a_name}連夜踏泥搶收才免於冬荒。"
                ),
                note_benefactor_zh: "秋澇泥漿裡曾連夜幫搶麥垛的同村鄉親".to_string(),
                note_recipient_zh: "秋雨淹田時連夜搶運粗麥保住口糧的恩人鄉親".to_string(),
                warmth_delta: 44,
                vessel_provenance_for_recipient: None,
            },
            1 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "寒冬",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}北側冷杉林緣"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年深冬大雪壓斷林道，{b_name}進林撿柴採炭時遭幾頭飢餓寒林野狼圍在倒木旁，火把又被雪風打熄"
                ),
                action_climax_zh: format!(
                    "聽見遠處呼救的{a_name}舉起蘸油松明火把、敲著鐵鍋一路大喝衝入雪林，硬把狼群驚散並護著腿軟的{b_name}走回{town_zh}"
                ),
                spoken_line_zh: "舉好松明別回頭跑，背對野狼可就真走不出這片冷杉林了".to_string(),
                lasting_mark_zh: format!(
                    "雪林脫險之後，{b_name}把{a_name}當作自家救命恩人，入林伐木採藥總互留暗記照應"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年雪夜我舉松明火把衝進冷杉林驅散野狼，把受困的{b_name}護送回村。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年雪林裡火把熄滅遭狼群圍困，全靠{a_name}舉火敲鐵衝進來救回一命。"
                ),
                note_benefactor_zh: "雪夜冷杉林裡曾舉火驅狼救出的同村鄉親".to_string(),
                note_recipient_zh: "遭寒林狼群圍困時舉火衝入救命的過命恩人".to_string(),
                warmth_delta: 54,
                vessel_provenance_for_recipient: None,
            },
            2 => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "初春",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}村口木橋"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年開春雪融溪漲，沖垮{town_zh}連往東西官道的獨木橋，{a_name}與{b_name}帶頭合砍松木修橋卻為誰家多出木料、誰家少出工日紅了臉"
                ),
                action_climax_zh: format!(
                    "兩人僵在泥溪邊爭了半天，最後{a_name}自貼兩根上好松椽把橋架通，從此卻覺得{b_name}遇公事太愛躲懶"
                ),
                spoken_line_zh: "橋修好了大家都要走，但往後合夥出料這事我們各自量力而為".to_string(),
                lasting_mark_zh: format!(
                    "木橋至今穩穩橫在溪上，兩戶人家卻因那回出工舊帳在村裡始終隔著一層客氣"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年春修村口木橋時與{b_name}為出料出工爭執，我自貼松椽把橋架完，自此疏淡。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年春合修{town_zh}木橋時因工日折算跟{a_name}鬧得不歡而散，往後見面少話。"
                ),
                note_benefactor_zh: "春修村口木橋時因出料工日鬧過彆扭的村鄰".to_string(),
                note_recipient_zh: "因修橋分攤木料舊帳結下心結的同村街坊".to_string(),
                warmth_delta: -20,
                vessel_provenance_for_recipient: None,
            },
            3 => {
                let prov = if a_craft_metal {
                    format!("太陽曆{yr_zh}年經{a_name}開小炭爐重新退火打直刃口之鄉野舊器")
                } else {
                    format!("太陽曆{yr_zh}年經{a_name}揀選老冷杉芯木重削握柄之鄉野舊器")
                };
                CanonicalArcFact {
                    arc_id,
                    solar_year: ev_year,
                    season_zh: "仲夏",
                    town_slug: town_slug.to_string(),
                    place_zh: format!("{town_zh}打穀場棚"),
                    benefactor_id: a_id.to_string(),
                    benefactor_name: a_name.to_string(),
                    recipient_id: b_id.to_string(),
                    recipient_name: b_name.to_string(),
                    crisis_setup_zh: format!(
                        "太陽曆{yr_zh}年夏農忙採料之際，{b_name}隨身操持的【{b_weapon_name}】崩裂了木柄，山村離五鎮遙遠一時無處購換"
                    ),
                    action_climax_zh: format!(
                        "{a_name}趁傍晚收工後拿出自留乾杉芯木與熟皮筋，在油燈下替{b_name}削柄加固，分文工錢沒收只喝了兩碗麥茶"
                    ),
                    spoken_line_zh: "山村進趟城來回兩三天，傢伙壞了鄉鄰間搭把手就過去了".to_string(),
                    lasting_mark_zh: format!(
                        "修好的【{b_weapon_name}】越用越趁手，{b_name}每逢上山採到好菌草總先留一份給{a_name}"
                    ),
                    ep_benefactor_zh: format!(
                        "太陽曆 {ev_year} 年夏農忙時趁夜幫{b_name}用老杉芯木重修【{b_weapon_name}】，沒誤對方收成。"
                    ),
                    ep_recipient_zh: format!(
                        "太陽曆 {ev_year} 年夏【{b_weapon_name}】斷柄又進不了城，靠{a_name}挑燈削木修牢才沒誤農時。"
                    ),
                    note_benefactor_zh: "農忙時節曾挑燈幫修隨身器物的同村鄰戶".to_string(),
                    note_recipient_zh: "器物斷柄時挑燈用老杉木修好的熱心鄉親".to_string(),
                    warmth_delta: 38,
                    vessel_provenance_for_recipient: Some(prov),
                }
            }
            _ => CanonicalArcFact {
                arc_id,
                solar_year: ev_year,
                season_zh: "仲夏",
                town_slug: town_slug.to_string(),
                place_zh: format!("{town_zh}山徑炭窯"),
                benefactor_id: a_id.to_string(),
                benefactor_name: a_name.to_string(),
                recipient_id: b_id.to_string(),
                recipient_name: b_name.to_string(),
                crisis_setup_zh: format!(
                    "太陽曆{yr_zh}年夏末一場急雨沖塌炭窯側壁，正在窯口清炭的做{b_role}的{b_name}被滾落土石砸傷肩頭、困在悶煙裡"
                ),
                action_climax_zh: format!(
                    "聞聲趕到的做{a_role}的{a_name}顧不得窯壁還在掉土，衝上前扒開碎石木樑硬將{b_name}拖出煙口並敷上隨身止血草葉"
                ),
                spoken_line_zh: "炭毀了明年再燒，人在窯裡嗆暈可就真救不回來了".to_string(),
                lasting_mark_zh: format!(
                    "{b_name}肩傷養好後，兩家在{town_zh}從此不分彼此，凡事總先替對方搭一把手"
                ),
                ep_benefactor_zh: format!(
                    "太陽曆 {ev_year} 年夏末炭窯塌壁，我扒開碎石把被煙嗆傷的{b_name}拖出窯口救治。"
                ),
                ep_recipient_zh: format!(
                    "太陽曆 {ev_year} 年夏末炭窯驟塌我遭碎石壓肩受困，全靠{a_name}冒險扒石相救撿回一命。"
                ),
                note_benefactor_zh: "炭窯塌壁那回親手扒石拖出來的同村鄉親".to_string(),
                note_recipient_zh: "炭窯塌壁受困悶煙時冒險扒石救命的恩人".to_string(),
                warmth_delta: 50,
                vessel_provenance_for_recipient: None,
            },
        }
    }
}
