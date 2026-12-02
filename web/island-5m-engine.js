/* 《奇點世界・銀鷗島》5m×5m 全方塊實尺輿圖引擎（v20261129r2）
 * - 真實 1:1 比例銀鷗島（38,425×38,425 格，1 格 = 5m×5m，1:1 = 160px/格，1m = 32px）
 * - 全尺度方塊金字塔：鳥瞰 256×256 銳利方塊母圖 → 中景 4×4/2×2/1×1 即時 5m 方塊 → 近景手繪水彩 160×160 圖磚
 * - 單格不拼接（屋頂／樹群／岩崖／麥田）× 連續銜接（城牆／圍欄／道路／河流／石橋／木碼頭）
 * - 白鷗港東岸實景拓撲：海灣與木碼頭在東側、澤昂河橫穿南城入海、固定座標商店門牌不跳動
 * - 真正步行串接後端：單擊走（1.4 m/s）、雙擊跑（3.8 m/s）、WASD 走進鄰近街區自動無縫切換節點不回彈
 * - 1m 人形圓（圓內一中文字：玩家＋穩定錨定之實況 NPC），僅朝街門口觸發進屋切純文字層
 */
(function () {
  'use strict';

  var VER = '20261202r93';
  var TILE_M = 5;
  var PERSON_DIAM_M = 1.0;
  var CHUNK_SIZE = 32;
  var MICRO_THRESHOLD_PX = 25;
  var MICRO_FADE_SPAN_PX = 10;
  var DEFAULT_NEAR_PX = 160;
  var MAX_TILE_PX = 360;

  var LUT_DEEP_SEA = 0, LUT_SHALLOW_SEA = 1, LUT_SAND = 2, LUT_MEADOW = 3;
  var LUT_FOREST = 4, LUT_HIGHLAND = 5, LUT_MOUNTAIN = 6, LUT_RIVER = 7;

  var G_SEA = 0, G_SHALLOW = 1, G_SAND = 2, G_GRASS = 3;
  var G_COBBLE = 4, G_FARMLAND = 5, G_FOREST = 6, G_CLIFF = 7, G_MOUNTAIN = 8;

  var OV_RIVER = 1 << 0;
  var OV_ROAD_STONE = 1 << 1;
  var OV_ROAD_DIRT = 1 << 2;
  var OV_WALL = 1 << 3;
  var OV_FENCE = 1 << 4;
  var OV_PIER = 1 << 5;
  var OV_BRIDGE = 1 << 6;

  var BLD_NONE = 0, BLD_ROOF_RED = 1, BLD_ROOF_SLATE = 2, BLD_TOWER = 3;
  var DOOR_N = 0, DOOR_E = 1, DOOR_S = 2, DOOR_W = 3, DOOR_NONE = 255;
  var DOOR_VEC = [[0, -1], [1, 0], [0, 1], [-1, 0]];

  var shared = {
    loading: null,
    ready: false,
    world: null,
    worldTiles: 38425,
    lutSize: 512,
    lutData: null,
    macroImg: null,
    basemap: {
      ready: false,
      version: VER,
      tileSize: 512,
      minZ: 0,
      maxZ: 8,
      avail: {},
      cache: new Map(),
    },
    wghGroundInset: null,
    townGroundInsets: [],
    handAtlas: {
      buildingsImg: null,
      regionalAImg: null,
      regionalBImg: null,
      regionalCImg: null,
      regionalDImg: null,
      packs: {},
      packLoading: {},
      propsImg: null,
      meta: null,
    },
    tiles: {},
    treeSprites: [],
    peakSprites: [],
    boulderSprites: [],
    dirtTileCanvas: null,
    forestDirtTileCanvas: null,
    darkCobbleTile: null,
    meadowCanvas: null,
    hillshadeCanvas: null,
    townSpatial: new Map(),
    townBySlug: new Map(),
    townByCellId: new Map(),
    townBlueprints: new Map(),
    roadBuckets: new Map(),
    passBuckets: new Map(),
    treadTraces: [],
    treadBuckets: new Map(),
    liveVehicles: new Map(),
    bargeSeaAnchorCache: new Map(),
    livePollTimer: null,
    nonAtlasCount: 0,
    riverBuckets: new Map(),
    propBuckets: new Map(),
    propsById: new Map(),
    propsByNode: new Map(),
    chunkCache: new Map(),
    modalCount: 0,
  };

  var PROP_BUCKET_SIZE = 64;
  var PROP_KIND_LABELS = {
    stone_pillar: '路邊界碑',
    wood_signpost: '官道木牌',
    lantern_post: '街燈柱',
    campfire: '營火堆',
    old_well: '古石井',
    tree: '林木物件',
    boulder: '山腳巨岩',
    peak: '花崗山峰',
  };
  var BOULDER_SPECIES = [
    { label: '苔覆花崗巨岩', kindLabel: '山腳巨岩', collide_m: 0.72, desc: '山坡滾落積年的大塊灰花崗岩，背陰處爬滿厚實青苔，岩縫偶爾蓄著隔夜露水。' },
    { label: '裂隙崖石群', kindLabel: '崖邊岩塊', collide_m: 0.78, desc: '被山風與雨水劈出深縫的疊層灰岩，向陽面微溫乾燥，是行旅歇腳避風的天然屏障。' },
    { label: '山腳碎石堆', kindLabel: '落石碎堆', collide_m: 0.56, desc: '由高處岩壁剝落堆積而成的大小石塊，表面佈滿細碎風化苔痕。' },
    { label: '扁平青苔岩臺', kindLabel: '天然岩臺', collide_m: 0.70, desc: '頂面平整寬闊的片狀花崗岩臺，背陰縫隙長著耐寒山苔，過路旅人常在此放下行囊小憩。' },
  ];
  var PEAK_SPECIES = [
    { label: '雙尖花崗峰', kindLabel: '峻嶺山峰', desc: '拔地而起的險峻雙脊花崗主峰，西北向陽岩面泛白，東南背陰山溝深邃陡峭。' },
    { label: '層階石灰山脊', kindLabel: '峻嶺山脊', desc: '層層遞升的寬厚階狀岩脊，地層紋理清晰如巨石梯田。' },
    { label: '峻峭岩崖群', kindLabel: '岩崖絕壁', desc: '犬牙交錯的垂直岩壁與石柱群，岩隙點綴著幾叢耐風高山灌木。' },
    { label: '斜嶺花崗脊', kindLabel: '長脊山脈', desc: '沿著島嶼地脈斜斜延伸的陡峭分水嶺，山脊線宛如刀削。' },
  ];
  var TREE_SPECIES = [
    { label: '百年橡樹', kindLabel: '闊葉林木', collide_m: 0.38, desc: '枝幹虯結的高大橡樹，厚實的樹冠在地上投下陰涼，樹皮縫隙偶見松鼠啃過的橡實碎殼。' },
    { label: '高地青松', kindLabel: '針葉林木', collide_m: 0.36, desc: '迎著海風生長的挺拔青松，深綠針葉間飄著淡淡松脂氣息，樹幹覆著一層乾燥鱗皮。' },
    { label: '海岸橄欖樹', kindLabel: '常綠林木', collide_m: 0.34, desc: '葉面泛著銀綠微光的島嶼橄欖樹，樹姿低展耐風，林蔭底下常長著細碎野草。' },
    { label: '林下灌木叢', kindLabel: '灌木林叢', collide_m: 0, desc: '貼地叢生的低矮常綠灌木，枝葉交錯柔軟，撥開葉梢便可從中穿行。' },
  ];

  var liveState = {
    nodeId: null,
    prevNodeId: null,
    anchorX: 28558.5,
    anchorY: 18199.5,
    nodeShortName: '',
    x: 28558.5,
    y: 18199.5,
    angle: 0,
    targetX: null,
    targetY: null,
    walkPath: [],
    pendingMoveNode: null,
    pendingEnterDoor: null,
    pendingInspectProp: null,
    walkPhase: 0,
    clickRun: false,
    playerChar: '我',
    activeDoor: null,
    transit: null,
    waitingTransit: null,
    lastSyncedX: null,
    lastSyncedY: null,
    lastSyncTs: 0,
    sceneDoors: [],    // [{ tx, ty, side, label, nodeId, bld, streetId }]
    sceneDoorsByKey: new Map(), // "tx,ty" -> door
    townDoorsSig: '',
    sceneExits: [],    // [{ tx, ty, label, dir, to, radius, isFar, distM }]
    scenePeople: [],   // [{ id, name, glyph, x, y, angle, walkPhase, alpha, presenceAlpha, leaving, goalX, goalY, pauseUntil, speed, isPlayerPeer }]
    npcMap: new Map(), // stable id -> live animated NPC state (ZERO teleport on 2s polls!)
    townCrowdMap: new Map(), // stable actor_id -> live real outdoor residents across the whole town/island (ZERO fake crowd!)
    townCrowd: [],
    wildTiles: new Map(), // "tx,ty" -> { g, ov } for wilderness trails/trees around rural nodes
    peopleSig: '',
    autoMoveCooldownUntil: 0,
    lastView: null,
  };

  // True East-Coast White Gull Harbor layout relative to town center [28256, 18199]:
  // East (+X): Eastern Harbor Bay & Piers (dock -> north_lighthouse, linjin_bridge, south_dock)
  // Center (0,0): Compact 3x3 Market Plaza (-1..+1) -> houses & streets immediately visible at 160px!
  // North (-Y): craft_south_st (-5) -> smithy_st (-10) -> north_gate (-15)
  // South (+Y): white_gull_bridge (+5 over Zeon River) -> river_tavern_st (+9) -> tavern_st (+13) -> south_gate (+16)
  // West (-X): citadel_gate (-5) -> rope_ln (-9) -> west_watergate_bridge (-10, +5)
  var WGH_NODE_OFFSETS = {
    'oi:white_gull_harbor:plaza': [0, 0],
    'oi:white_gull_harbor:market_avenue': [5, 0],
    'oi:white_gull_harbor:dock': [11, 0],
    'oi:white_gull_harbor:north_lighthouse': [14, 0],
    'oi:white_gull_harbor:linjin_bridge': [10, 5],
    'oi:white_gull_harbor:south_dock': [11, 10],
    'oi:white_gull_harbor:south_beacon': [14, 10],
    'oi:white_gull_harbor:craft_south_st': [0, -5],
    'oi:white_gull_harbor:smithy_st': [0, -10],
    'oi:white_gull_harbor:north_gate': [0, -15],
    'oi:white_gull_harbor:white_gull_bridge': [0, 5],
    'oi:white_gull_harbor:river_tavern_st': [0, 9],
    'oi:white_gull_harbor:tavern_st': [0, 13],
    'oi:white_gull_harbor:south_gate': [0, 16],
    'oi:white_gull_harbor:citadel_gate': [-5, 0],
    'oi:white_gull_harbor:west_watergate_bridge': [-9, 5],
    'oi:white_gull_harbor:cooper_ln': [5, -5],
    'oi:white_gull_harbor:copper_ln': [5, -8],
    'oi:white_gull_harbor:iron_anvil_ln': [5, -10],
    'oi:white_gull_harbor:lantern_ln': [5, 9],
    'oi:white_gull_harbor:old_well_ln': [5, 13],
    'oi:white_gull_harbor:sail_ln': [-5, -10],
    'oi:white_gull_harbor:salted_fish_ln': [-5, -5],
    'oi:white_gull_harbor:rope_ln': [-9, 0],
    'oi:white_gull_harbor:seabreeze_ln': [-5, 9],
    'oi:white_gull_harbor:south_wall_ln': [-5, 13],
    'oi:white_gull_harbor:saltwave_shack': [11, 2],
    'oi:white_gull_harbor:grain_market_hall': [7, -1],
    'oi:white_gull_harbor:tidewatch_teahouse': [-1, -4],
    // Population v6: White Gull Harbor outer suburbs (strictly OUTSIDE the 2.32 ha stone walls, dy = 18..34!)
    'oi:white_gull_harbor:south_suburb_st': [0, 21],
    'oi:white_gull_harbor:wagon_wright_ln': [-8, 23],
    'oi:white_gull_harbor:south_gate_inn': [1, 20],
    'oi:white_gull_harbor:outer_shipyard_ln': [11, 21],
    'oi:white_gull_harbor:salt_kiln_ln': [11, 25],
    'oi:white_gull_harbor:shipyard_canteen': [9, 19],
  };

  // Population v6 outer-town expansion lanes (strictly on real paved outer roads, ZERO wall/sea overlap!)
  var OUTER_TOWN_EXPANSION_OFFSETS = {
    'oi:gull_tail_port:outer_fishmarket_ln': [0, -15],
    'oi:gull_tail_port:hull_repair_ln': [-8, -19],
    'oi:gull_tail_port:salt_pan_ln': [8, -19],
    'oi:gull_tail_port:south_cape_fishery_ln': [11, -15],
    'oi:west_strait_ferry:north_barge_ln': [1, -15],
    'oi:west_strait_ferry:shallow_ferry_ln': [1, 15],
    'oi:west_strait_ferry:strait_warehouse_ln': [13, 0],
    'oi:greypine_post:relay_stable_ln': [0, 16],
    'oi:greypine_post:greypine_lumber_ln': [0, -16],
    'oi:greypine_post:warm_slope_herb_ln': [-16, 4],
    'oi:north_cape_beacon:leeward_cliff_ln': [-5, 12],
    'oi:north_cape_beacon:whale_oil_store_ln': [5, 12],
  };

  // Permanent 1-tile (5m×5m) landmark shops in White Gull Harbor — NEVER jump houses or block cross-streets!
  // Each sits strictly 1 tile beside its main street with 360° walkable clearance and its single door facing the street.
  var WGH_PERMANENT_SHOPS = [
    { nodeId: 'oi:white_gull_harbor:herb_hall', label: '苦艾草藥堂', dx: 1, dy: -4, door: DOOR_W, bld: BLD_ROOF_SLATE },
    { nodeId: 'oi:white_gull_harbor:tidewatch_teahouse', label: '望潮茶酒樓', dx: -1, dy: -4, door: DOOR_E, bld: BLD_ROOF_SLATE },
    { nodeId: 'oi:white_gull_harbor:bal_forge', label: '巴爾鍛鐵鋪', dx: -1, dy: -9, door: DOOR_E, bld: BLD_ROOF_RED },
    { nodeId: 'oi:white_gull_harbor:civic_hall', label: '市政廳與公庫銀號', dx: -4, dy: -1, door: DOOR_S, bld: BLD_ROOF_SLATE },
    { nodeId: 'oi:white_gull_harbor:grain_market_hall', label: '白鷗市集糧行', dx: 7, dy: -1, door: DOOR_S, bld: BLD_ROOF_RED },
    { nodeId: 'oi:white_gull_harbor:saltwave_shack', label: '鹹浪碼頭酒寮', dx: 11, dy: 2, door: DOOR_W, bld: BLD_ROOF_RED },
    { nodeId: 'oi:white_gull_harbor:rusty_anchor_tavern', label: '鏽錨酒館', dx: -1, dy: 8, door: DOOR_E, bld: BLD_ROOF_RED },
    { nodeId: 'oi:white_gull_harbor:gale_carriage', label: '疾風驛馬行', dx: 1, dy: 12, door: DOOR_W, bld: BLD_ROOF_SLATE },
    { nodeId: 'oi:white_gull_harbor:tally_house', label: '港務記籌寮屋', dx: 9, dy: 10, door: DOOR_E, bld: BLD_ROOF_RED },
    { nodeId: 'oi:white_gull_harbor:north_lighthouse', label: '北防波堤燈塔', dx: 14, dy: 0, door: DOOR_W, door2: DOOR_E, bld: BLD_TOWER },
    { nodeId: 'oi:white_gull_harbor:south_beacon', label: '南棧烽火台', dx: 14, dy: 10, door: DOOR_W, door2: DOOR_E, bld: BLD_TOWER },
    { nodeId: 'oi:white_gull_harbor:south_gate_inn', label: '南關車馬客棧', dx: 1, dy: 20, door: DOOR_W, bld: BLD_ROOF_RED },
    { nodeId: 'oi:white_gull_harbor:shipyard_canteen', label: '船塢熱湯飯寮', dx: 9, dy: 19, door: DOOR_E, bld: BLD_ROOF_RED },
  ];

  // Permanent outdoor public/civic/commercial landmark buildings (visual hubs beside street nodes, no fake indoor portal)
  var WGH_OUTDOOR_LANDMARKS = [
    { label: '內城要塞軍堡', dx: -6, dy: -1, door: DOOR_S, bld: BLD_ROOF_SLATE },
  ];

  function hash2(x, y, seed) {
    var h = Math.imul(x | 0, 374761393) ^ Math.imul(y | 0, 668265263) ^ Math.imul((seed || 1337) | 0, 1442695041);
    h = (h ^ (h >>> 13)) | 0;
    h = Math.imul(h, 1274126177);
    return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
  }

  function smoothNoise(x, y, scale, seed) {
    var sx = x / scale, sy = y / scale;
    var ix = Math.floor(sx), iy = Math.floor(sy);
    var fx = sx - ix, fy = sy - iy;
    var ux = fx * fx * (3 - 2 * fx), uy = fy * fy * (3 - 2 * fy);
    var a = hash2(ix, iy, seed), b = hash2(ix + 1, iy, seed);
    var c = hash2(ix, iy + 1, seed), d = hash2(ix + 1, iy + 1, seed);
    return a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy;
  }

  function loadImage(src) {
    return new Promise(function (resolve, reject) {
      var img = new Image();
      img.onload = function () { resolve(img); };
      img.onerror = function () { reject(new Error('load failed: ' + src)); };
      img.src = src;
    });
  }

  function distSegSq(px, py, ax, ay, bx, by) {
    var dx = bx - ax, dy = by - ay;
    var l2 = dx * dx + dy * dy;
    if (l2 === 0) return (px - ax) * (px - ax) + (py - ay) * (py - ay);
    var t = ((px - ax) * dx + (py - ay) * dy) / l2;
    if (t < 0) t = 0; else if (t > 1) t = 1;
    var cx = ax + t * dx, cy = ay + t * dy;
    return (px - cx) * (px - cx) + (py - cy) * (py - cy);
  }

  function indexPolylineBuckets(buckets, pts, meta, bucketSize, pad) {
    for (var i = 0; i < pts.length - 1; i++) {
      var ax = pts[i][0], ay = pts[i][1], bx = pts[i + 1][0], by = pts[i + 1][1];
      var minBx = Math.floor((Math.min(ax, bx) - pad) / bucketSize);
      var maxBx = Math.floor((Math.max(ax, bx) + pad) / bucketSize);
      var minBy = Math.floor((Math.min(ay, by) - pad) / bucketSize);
      var maxBy = Math.floor((Math.max(ay, by) + pad) / bucketSize);
      var seg = { ax: ax, ay: ay, bx: bx, by: by, meta: meta };
      for (var byi = minBy; byi <= maxBy; byi++) {
        for (var bxi = minBx; bxi <= maxBx; bxi++) {
          var key = bxi + ',' + byi;
          var arr = buckets.get(key);
          if (!arr) { arr = []; buckets.set(key, arr); }
          arr.push(seg);
        }
      }
    }
  }

  function azToTile(pos) {
    if (!shared.world || !Array.isArray(pos) || pos.length < 2) return [28256.5, 18199.5];
    var b = shared.world.bounds;
    var cx = (b.minX + b.maxX) * 0.5;
    var cy = (b.minY + b.maxY) * 0.5;
    var span = shared.world.world_span_km;
    var u = (pos[0] - (cx - span * 0.5)) / span;
    var v = (pos[1] - (cy - span * 0.5)) / span;
    return [
      Math.max(10, Math.min(shared.worldTiles - 10, u * shared.worldTiles)),
      Math.max(10, Math.min(shared.worldTiles - 10, v * shared.worldTiles)),
    ];
  }

  function tileToAz(tx, ty) {
    if (!shared.world) return [1472.9, 700.5];
    var b = shared.world.bounds;
    var cx = (b.minX + b.maxX) * 0.5;
    var cy = (b.minY + b.maxY) * 0.5;
    var span = shared.world.world_span_km;
    return [
      (cx - span * 0.5) + (tx / shared.worldTiles) * span,
      (cy - span * 0.5) + (ty / shared.worldTiles) * span,
    ];
  }

  function sampleLutRaw(lx, ly) {
    var cx = Math.max(0, Math.min(shared.lutSize - 1, lx | 0));
    var cy = Math.max(0, Math.min(shared.lutSize - 1, ly | 0));
    var idx = (cy * shared.lutSize + cx) * 4;
    return { cls: shared.lutData[idx], elev: shared.lutData[idx + 1], cellIdx: shared.lutData[idx + 2] };
  }

  function sampleTerrainAtTile(tx, ty) {
    var fx = (tx + 0.5) / shared.worldTiles * shared.lutSize;
    var fy = (ty + 0.5) / shared.worldTiles * shared.lutSize;
    return sampleLutRaw(Math.floor(fx), Math.floor(fy));
  }

  // Bilinear continuous biome density weights from the 4 surrounding LUT texels
  // Eliminates 90° L-shaped LUT staircases on coastlines, beaches, forests & mountains mathematically!
  function sampleLutBiomeWeights(tx, ty) {
    var fx = (tx + 0.5) / shared.worldTiles * shared.lutSize - 0.5;
    var fy = (ty + 0.5) / shared.worldTiles * shared.lutSize - 0.5;
    var x0 = Math.floor(fx), y0 = Math.floor(fy);
    var ux = fx - x0, uy = fy - y0;
    ux = ux * ux * (3 - 2 * ux);
    uy = uy * uy * (3 - 2 * uy);
    var c00 = sampleLutRaw(x0, y0).cls;
    var c10 = sampleLutRaw(x0 + 1, y0).cls;
    var c01 = sampleLutRaw(x0, y0 + 1).cls;
    var c11 = sampleLutRaw(x0 + 1, y0 + 1).cls;
    var w00 = (1 - ux) * (1 - uy), w10 = ux * (1 - uy), w01 = (1 - ux) * uy, w11 = ux * uy;
    var deepSeaW =
      (c00 === LUT_DEEP_SEA ? w00 : 0) + (c10 === LUT_DEEP_SEA ? w10 : 0) +
      (c01 === LUT_DEEP_SEA ? w01 : 0) + (c11 === LUT_DEEP_SEA ? w11 : 0);
    var shallowW =
      (c00 === LUT_SHALLOW_SEA ? w00 : 0) + (c10 === LUT_SHALLOW_SEA ? w10 : 0) +
      (c01 === LUT_SHALLOW_SEA ? w01 : 0) + (c11 === LUT_SHALLOW_SEA ? w11 : 0);
    var sandW =
      (c00 === LUT_SAND ? w00 : 0) + (c10 === LUT_SAND ? w10 : 0) +
      (c01 === LUT_SAND ? w01 : 0) + (c11 === LUT_SAND ? w11 : 0);
    var forestW =
      (c00 === LUT_FOREST ? w00 : 0) + (c10 === LUT_FOREST ? w10 : 0) +
      (c01 === LUT_FOREST ? w01 : 0) + (c11 === LUT_FOREST ? w11 : 0);
    var mtnW =
      (c00 === LUT_MOUNTAIN ? w00 : (c00 === LUT_HIGHLAND ? w00 * 0.52 : 0)) +
      (c10 === LUT_MOUNTAIN ? w10 : (c10 === LUT_HIGHLAND ? w10 * 0.52 : 0)) +
      (c01 === LUT_MOUNTAIN ? w01 : (c01 === LUT_HIGHLAND ? w01 * 0.52 : 0)) +
      (c11 === LUT_MOUNTAIN ? w11 : (c11 === LUT_HIGHLAND ? w11 * 0.52 : 0));
    var waterW = deepSeaW + shallowW;
    // C-infinity smooth harbor bay coves for all 4 major coastal ports (smooth Gaussian falloff -> ZERO horizontal cutoff lines & ZERO dry-land piers!)
    // 1. White Gull Harbor (east harbor bay — smooth C1 south falloff eliminates detached coastal sand wedge!)
    var wghDx = tx - 28558, wghDy = ty - 18199;
    if (wghDx > 9 && wghDx < 96 && Math.abs(wghDy) < 92) {
      var wghSigY = wghDy <= 0 ? 22 : 36;
      var coveY = Math.exp(-(wghDy * wghDy) / (2 * wghSigY * wghSigY));
      var coveX = Math.max(0, Math.min(1, (wghDx - 11.2) / 5.5));
      var coveW = coveY * coveX * 0.94;
      if (coveW > shallowW) {
        shallowW = Math.min(1, coveW);
        waterW = Math.min(1, deepSeaW + shallowW);
      }
    }
    // 2. Gull Tail Port (south harbor inlet), West Strait Ferry (west inlet), North Cape Beacon (north inlet)
    var portCoves = [
      [20226, 19625, 0, 1, 11.6],
      [6867, 10544, -1, 0, 13.6],
      [17749, 4165, 0, -1, 11.6],
    ];
    for (var pci = 0; pci < portCoves.length; pci++) {
      var pc = portCoves[pci];
      var pdx = tx - pc[0], pdy = ty - pc[1];
      var fwd = pdx * pc[2] + pdy * pc[3];
      var lat = Math.abs(pdx * pc[3] - pdy * pc[2]);
      if (fwd > pc[4] - 6 && fwd < 238 && lat < 110) {
        var sig = 16.5 + Math.max(0, fwd - pc[4]) * 0.24;
        var latG = Math.exp(-(lat * lat) / (2 * sig * sig));
        var fwdRamp = Math.max(0, Math.min(1, (fwd - pc[4]) / 4.8));
        var pCoveW = latG * fwdRamp * 0.95;
        if (pCoveW > shallowW) {
          shallowW = Math.min(1, pCoveW);
          waterW = Math.min(1, deepSeaW + shallowW);
        }
        // Soft golden sandy beach apron framing the harbor inlet shores
        var sandSig = sig * 1.48;
        var sandApron = Math.exp(-(lat * lat) / (2 * sandSig * sandSig)) * Math.max(0, Math.min(1, (fwd - (pc[4] - 3.5)) / 5.5)) * 0.85;
        if (sandApron > sandW) sandW = Math.min(1, sandApron);
      }
    }
    return {
      deepSeaW: deepSeaW,
      shallowW: shallowW,
      waterW: waterW,
      sandW: sandW,
      forestW: forestW,
      mtnW: mtnW,
    };
  }

  // Bilinear continuous elevation heightfield from terrain_lut.png G-channel (0..1)
  function sampleLutElev(tx, ty) {
    var fx = (tx + 0.5) / shared.worldTiles * shared.lutSize - 0.5;
    var fy = (ty + 0.5) / shared.worldTiles * shared.lutSize - 0.5;
    var x0 = Math.floor(fx), y0 = Math.floor(fy);
    var ux = fx - x0, uy = fy - y0;
    ux = ux * ux * (3 - 2 * ux);
    uy = uy * uy * (3 - 2 * uy);
    var e00 = sampleLutRaw(x0, y0).elev;
    var e10 = sampleLutRaw(x0 + 1, y0).elev;
    var e01 = sampleLutRaw(x0, y0 + 1).elev;
    var e11 = sampleLutRaw(x0 + 1, y0 + 1).elev;
    return (e00 * (1 - ux) * (1 - uy) + e10 * ux * (1 - uy) + e01 * (1 - ux) * uy + e11 * ux * uy) / 255.0;
  }

  // Smooth continuous ridged mountain heightfield combining true island macro ridge spine (LUT G-channel) + fine alpine crags!
  function sampleRidgeHeightContinuous(wx, wy) {
    var macroE = sampleLutElev(wx, wy);
    var n1 = smoothNoise(wx, wy, 9.2, 711);
    var n2 = smoothNoise(wx + 27.3, wy - 19.7, 4.2, 719);
    var n3 = smoothNoise(wx - 11.1, wy + 29.4, 2.1, 727);
    var r1 = 1.0 - Math.abs(2.0 * n1 - 1.0);
    var r2 = 1.0 - Math.abs(2.0 * n2 - 1.0);
    var fineRidge = Math.pow(r1, 1.35) * 0.62 + Math.pow(r2, 1.25) * 0.28 + n3 * 0.10;
    return macroE * 0.55 + fineRidge * (0.28 + 0.35 * macroE);
  }

  function buildWhiteGullHarborBlueprint(town) {
    var cx = town.tile[0], cy = town.tile[1];
    var tmap = new Map();
    var labels = new Map();
    var permanentDoors = new Map(); // "tx,ty" -> { nodeId, label, side, bld }

    function setRec(tx, ty, patch) {
      var k = tx + ',' + ty;
      var cur = tmap.get(k) || { g: null, ov: 0, bld: BLD_NONE, door: DOOR_NONE };
      if (patch.g !== undefined && patch.g !== null) cur.g = patch.g;
      if (patch.ov) cur.ov |= patch.ov;
      if (patch.bld !== undefined) cur.bld = patch.bld;
      if (patch.door !== undefined) cur.door = patch.door;
      if (patch.outer !== undefined) cur.outer = !!patch.outer;
      tmap.set(k, cur);
    }

    // 1. Walled harbor city interior [-14..+14, -15..+16] paved in light harbor flagstone (G_COBBLE — zero loose beach sand inside city walls!)
    //    and clean harbor sea basin along eastern seawall edge (dx = +15..+16, G_SHALLOW) so stone quay meets open turquoise sea crisply!
    for (var dy = -15; dy <= 16; dy++) {
      for (var dx = -14; dx <= 14; dx++) {
        setRec(cx + dx, cy + dy, { g: G_COBBLE });
      }
      setRec(cx + 15, cy + dy, { g: G_SHALLOW });
      setRec(cx + 16, cy + dy, { g: G_SHALLOW });
    }

    // 2. Zeon River flowing continuously West -> East: smooth funnel from outer river into straight stone-banked 2-tile city canal & straight out to harbor sea at dx >= 15
    for (var rx = -28; rx <= 15; rx++) {
      if (rx < -14) {
        // Claim bank margin dy=2..9 inside blueprint so outer 6-tile river tapers smoothly into the 2-tile city watergate without a harsh 90-deg T-step
        for (var ryClr = 2; ryClr <= 9; ryClr++) setRec(cx + rx, cy + ryClr, { g: G_GRASS });
        var topR = rx >= -20 ? 5 : 4;
        var botR = rx >= -24 ? 6 : 7;
        for (var ryf = topR; ryf <= botR; ryf++) {
          setRec(cx + rx, cy + ryf, { g: G_GRASS, ov: OV_RIVER });
        }
      } else {
        setRec(cx + rx, cy + 5, { g: rx >= 15 ? G_SHALLOW : G_COBBLE, ov: rx >= 15 ? 0 : OV_RIVER });
        setRec(cx + rx, cy + 6, { g: rx >= 15 ? G_SHALLOW : G_COBBLE, ov: rx >= 15 ? 0 : OV_RIVER });
      }
    }

    // 3. Continuous Dark-Stone Avenues (100% aligned to WGH_NODE_OFFSETS & real South Gate highway HW[0] at [0, +16] — ZERO floating dead-end stubs!)
    // Main North-South Spine inside city walls & gate thresholds (dx = 0: north_gate -15 -> plaza 0 -> bridge +5 -> south_gate +16)
    for (var sy = -15; sy <= 16; sy++) {
      setRec(cx, cy + sy, { ov: OV_ROAD_STONE });
    }
    // Leaner South Gate Outer Suburbs (dy = 17..26, trimmed from 86 -> 42 houses after relocating 44 houses into walled inner alleys!)
    // Natural shoreline outside dx = 14 is governed smoothly by sampleLutBiomeWeights (ZERO artificial vertical sea trench!)
    // Organic feathered meadow apron outside South Gate (ZERO straight knife-cut grass/sand seams!)
    for (var subGy = 17; subGy <= 28; subGy++) {
      for (var subGx = -17; subGx <= 14; subGx++) {
        var curSub = tmap.get((cx + subGx) + ',' + (cy + subGy));
        if (curSub) continue;
        var normSub = Math.hypot((subGx + 1.0) / 16.0, (subGy - 21.8) / 6.4) + (smoothNoise(cx + subGx, cy + subGy, 4.4, 751) - 0.5) * 0.28;
        if (normSub <= 1.0 || (subGx >= -13 && subGx <= 12 && subGy >= 18 && subGy <= 26)) {
          var isCoastSand = subGx >= 13 || (subGx >= 12 && smoothNoise(cx + subGx, cy + subGy, 3.2, 757) > 0.45);
          setRec(cx + subGx, cy + subGy, { g: isCoastSand ? G_SAND : G_GRASS });
        }
      }
    }
    // Compact North-South outer avenues: West Rim (-13), Wagon Wright (-8), South Gate spine (0), Mid-East (6), Outer Shipyard/Salt Kiln coast road (11)
    // NOTE: Do NOT punch a raw hole through the intact eastern South Stone Wall at (10,16); connect Outer Shipyard cleanly via South Gate & cross-streets!
    for (var subY = 17; subY <= 25; subY++) {
      setRec(cx, cy + subY, { g: G_GRASS, ov: OV_ROAD_DIRT });
      if (subY >= 19) {
        setRec(cx + 11, cy + subY, { g: G_GRASS, ov: OV_ROAD_DIRT });
      }
      if (subY >= 21 && subY <= 25) {
        setRec(cx - 13, cy + subY, { g: G_GRASS, ov: OV_ROAD_DIRT });
        setRec(cx - 8, cy + subY, { g: G_GRASS, ov: OV_ROAD_DIRT });
        setRec(cx + 6, cy + subY, { g: G_GRASS, ov: OV_ROAD_DIRT });
      }
    }
    // Clean street spur for shipyard_canteen (9,19) facing east onto Outer Shipyard lane
    setRec(cx + 10, cy + 19, { g: G_GRASS, ov: OV_ROAD_DIRT });
    // Two compact East-West outer cross streets cleanly closed at rim avenues (ZERO dangling road stubs!)
    [21, 25].forEach(function (rySub) {
      for (var subX = -13; subX <= 11; subX++) {
        setRec(cx + subX, cy + rySub, { g: G_GRASS, ov: OV_ROAD_DIRT });
      }
    });
    // Main East-West Avenue inside city walls all the way to the eastern stone seawall pierhead (dy = 0: West Gate -14 -> citadel -5 -> plaza 0 -> dock +11 -> seawall +14)
    for (var sx = -14; sx <= 14; sx++) {
      setRec(cx + sx, cy, { ov: OV_ROAD_STONE });
    }
    // Eastern Waterfront Promenade (dx = 10, dy = -13..+15 crossing Zeon River at stone harbor bridge)
    for (var wy = -13; wy <= 15; wy++) setRec(cx + 10, cy + wy, { g: G_COBBLE, ov: OV_ROAD_STONE });
    // South Pier Stone Quay Approach (dy = 10, dx = 10..14 straight to south seawall pierhead)
    for (var spx = 10; spx <= 14; spx++) setRec(cx + spx, cy + 10, { g: G_COBBLE, ov: OV_ROAD_STONE });
    // Inner Ring Avenues (dx = -9, dx = -5, dx = +5; dy = -13, dy = -10, dy = -5, dy = +9, dy = +13) — fills full walled perimeter cleanly with zero hollow corner bands!
    for (var wy2 = -13; wy2 <= 13; wy2++) {
      setRec(cx - 9, cy + wy2, { ov: OV_ROAD_STONE });
      setRec(cx - 5, cy + wy2, { ov: OV_ROAD_STONE });
      setRec(cx + 5, cy + wy2, { ov: OV_ROAD_STONE });
    }
    for (var wx2 = -9; wx2 <= 10; wx2++) {
      setRec(cx + wx2, cy - 13, { ov: OV_ROAD_STONE });
      setRec(cx + wx2, cy - 10, { ov: OV_ROAD_STONE });
      setRec(cx + wx2, cy - 5, { ov: OV_ROAD_STONE });
      setRec(cx + wx2, cy + 9, { ov: OV_ROAD_STONE });
      setRec(cx + wx2, cy + 13, { ov: OV_ROAD_STONE });
    }

    // Compact 3x3 Market Plaza (-1..+1) so houses & streets stay right inside the 160px viewport!
    for (var py = -1; py <= 1; py++) {
      for (var px = -1; px <= 1; px++) {
        setRec(cx + px, cy + py, { g: G_COBBLE, ov: OV_ROAD_STONE });
      }
    }

    // 4. Continuous Eastern Wooden Harbor Piers jutting EAST off the pass-through seawall gate-towers (dx >= 15 strictly over open harbor water!)
    // North Pier (pass-through North Lighthouse at dx=14, dy=0 -> clean unobstructed wooden pier dx=15..20, T-head dx=20 dy=-2..+2)
    for (var px1 = 15; px1 <= 20; px1++) setRec(cx + px1, cy, { ov: OV_PIER });
    for (var py1 = -2; py1 <= 2; py1++) setRec(cx + 20, cy + py1, { ov: OV_PIER });
    // South Pier (pass-through South Beacon Tower at dx=14, dy=10 -> clean unobstructed wooden pier dx=15..21, T-head dx=21 dy=8..12)
    for (var px2 = 15; px2 <= 21; px2++) setRec(cx + px2, cy + 10, { ov: OV_PIER });
    for (var py3 = 8; py3 <= 12; py3++) setRec(cx + 21, cy + py3, { ov: OV_PIER });

    // 5. Continuous Sea-Reaching Stone City Walls enclosing the ENTIRE Harbor (North -15 extends to dx=+17 & South +16 extends to dx=+18 straight into open sea; old inland dx=+9 wall removed!)
    // Only leave the 1-tile road opening (wx === 0 / wly === 0) and 2-tile Zeon River opening (wly === 5 || wly === 6) so walls run SOLIDLY into gatehouse/watergate flanks with 0.00px gap!
    for (var wx = -14; wx <= 18; wx++) {
      if (wx !== 0) {
        if (wx <= 17) setRec(cx + wx, cy - 15, { ov: OV_WALL });
        setRec(cx + wx, cy + 16, { ov: OV_WALL });
      }
    }
    for (var wly = -15; wly <= 16; wly++) {
      if (wly !== 0 && wly !== 5 && wly !== 6) setRec(cx - 14, cy + wly, { ov: OV_WALL });
    }

    // 6. Auto-add Stone Bridges wherever a road crosses Zeon River!
    tmap.forEach(function (rec) {
      if ((rec.ov & OV_RIVER) && (rec.ov & (OV_ROAD_STONE | OV_ROAD_DIRT))) rec.ov |= OV_BRIDGE;
    });

    // 7. Place the 6 Permanent Enterable Landmark Shops + 2 Outdoor Civic/Market Hall Landmarks!
    WGH_PERMANENT_SHOPS.forEach(function (shop) {
      var stx = cx + shop.dx, sty = cy + shop.dy;
      setRec(stx, sty, { bld: shop.bld, door: shop.door });
      labels.set(stx + ',' + sty, shop.label);
      permanentDoors.set(stx + ',' + sty, {
        tx: stx, ty: sty, side: shop.door, bld: shop.bld,
        label: shop.label, nodeId: shop.nodeId,
      });
    });
    WGH_OUTDOOR_LANDMARKS.forEach(function (lmk) {
      var ltx = cx + lmk.dx, lty = cy + lmk.dy;
      setRec(ltx, lty, { bld: lmk.bld, door: lmk.door });
      labels.set(ltx + ',' + lty, lmk.label);
    });

    // Architectural & port decor props defined BEFORE residential house placement so house loop enforces strict bounding-box clearance (ZERO buried houses under any gate, tower, watergate, or prop!)
    // Note: Founding Stele is already a live interactive world.prop ('prop:oi:white_gull_harbor:plaza:stele') upgraded directly in drawWorldProps — NEVER duplicate it here!
    var decorProps = [
      { key: 'well_plaza_fountain', tx: cx - 0.72, ty: cy - 0.95, sizeTiles: 0.88, rot: 0, padX: 0.55, padY: 0.55 },
      { key: 'wgh_lm_clocktower', tx: cx - 2.25, ty: cy - 1.35, sizeTiles: 1.18, rot: 0, padX: 0.75, padY: 0.75 },
      // Bustling White Gull Harbor central market plaza canopies & merchant cargo stacks (keeps dx=0 & dy=0 avenues wide open!)
      { key: 'strait_canopy_stall', tx: cx + 2.25, ty: cy - 2.15, sizeTiles: 1.32, rot: 0.04, padX: 0.80, padY: 0.75 },
      { key: 'strait_canopy_stall', tx: cx + 2.35, ty: cy + 2.15, sizeTiles: 1.32, rot: -0.04, padX: 0.80, padY: 0.75 },
      { key: 'strait_canopy_stall', tx: cx - 2.35, ty: cy + 2.15, sizeTiles: 1.28, rot: 0.05, padX: 0.80, padY: 0.75 },
      { key: 'barrels_crates', tx: cx + 3.65, ty: cy - 1.85, sizeTiles: 0.92, rot: 0.12, padX: 0.52, padY: 0.52 },
      { key: 'barrels_crates', tx: cx - 3.65, ty: cy + 2.10, sizeTiles: 0.92, rot: -0.10, padX: 0.52, padY: 0.52 },
      { key: 'wgh_lm_north_gate', tx: cx + 0.5, ty: cy - 14.5, sizeTiles: 3.45, rot: 0, padX: 1.95, padY: 1.25, noOvalShadow: true },
      { key: 'wgh_lm_south_gate', tx: cx + 0.5, ty: cy + 16.5, sizeTiles: 3.45, rot: 0, padX: 1.95, padY: 1.95, noOvalShadow: true },
      { key: 'wgh_lm_west_gate', tx: cx - 13.5, ty: cy + 0.5, sizeTiles: 3.30, rot: -Math.PI * 0.5, padX: 1.45, padY: 1.95, noOvalShadow: true },
      { key: 'wgh_lm_watergate_wheel', tx: cx - 12.66, ty: cy + 6.0, sizeTiles: 3.29, rot: 0, padX: 1.75, padY: 1.95, noOvalShadow: true },
      { key: 'wgh_lm_harbor_warehouse', tx: cx + 12.60, ty: cy - 3.6, sizeTiles: 2.35, rot: 0, padX: 1.35, padY: 0.90 },
      { key: 'wgh_lm_harbor_warehouse', tx: cx + 12.60, ty: cy - 11.4, sizeTiles: 2.25, rot: 0, padX: 1.30, padY: 0.90 },
      { key: 'harbor_crane_crates', tx: cx + 13.70, ty: cy - 8.4, sizeTiles: 1.28, rot: -0.55, padX: 0.85, padY: 0.85 },
      { key: 'barrels_crates', tx: cx + 12.10, ty: cy - 7.8, sizeTiles: 0.95, rot: 0.14, padX: 0.55, padY: 0.55 },
      { key: 'strait_canopy_stall', tx: cx + 11.75, ty: cy - 5.6, sizeTiles: 1.28, rot: -0.03, padX: 0.80, padY: 0.75 },
      { key: 'wgh_lm_lighthouse', tx: cx + 14.50, ty: cy + 0.50, sizeTiles: 1.88, rot: 0, doorTx: cx + 14, doorTy: cy },
      { key: 'wgh_lm_south_beacon', tx: cx + 14.50, ty: cy + 10.50, sizeTiles: 1.66, rot: 0, doorTx: cx + 14, doorTy: cy + 10 },
      { key: 'harbor_crane_crates', tx: cx + 13.70, ty: cy - 2.05, sizeTiles: 1.28, rot: 0.72, padX: 0.85, padY: 0.85 },
      { key: 'barrels_crates', tx: cx + 11.75, ty: cy - 1.5, sizeTiles: 0.92, rot: 0.08, padX: 0.52, padY: 0.52 },
      { key: 'strait_canopy_stall', tx: cx + 13.15, ty: cy + 2.35, sizeTiles: 1.32, rot: 0.03, padX: 0.80, padY: 0.76 },
      { key: 'barrels_crates', tx: cx + 13.55, ty: cy + 3.7, sizeTiles: 0.95, rot: -0.12, padX: 0.55, padY: 0.55 },
      { key: 'harbor_crane_crates', tx: cx + 13.70, ty: cy + 8.05, sizeTiles: 1.28, rot: 0.78, padX: 0.85, padY: 0.85 },
      { key: 'barrels_crates', tx: cx + 11.75, ty: cy + 7.9, sizeTiles: 0.92, rot: -0.14, padX: 0.52, padY: 0.52 },
      { key: 'boat_drydock', tx: cx + 12.80, ty: cy + 12.4, sizeTiles: 1.35, rot: 0.14, padX: 0.85, padY: 0.85 },
      { key: 'strait_canopy_stall', tx: cx + 11.65, ty: cy + 13.8, sizeTiles: 1.24, rot: 0.05, padX: 0.78, padY: 0.72 },
      { key: 'fish_rack_yard', tx: cx + 13.10, ty: cy + 14.6, sizeTiles: 1.22, rot: -0.06, padX: 0.78, padY: 0.72 },
    ];

    // 8. Place standalone 1-tile residential houses cleanly along all streets (strict 1-to-1 count = town.roof_count, ZERO unenterable background houses, ZERO buried houses under landmarks!)
    function isRoadAt(rx, ry) {
      var rr = tmap.get(rx + ',' + ry);
      return !!(rr && (rr.ov & (OV_ROAD_STONE | OV_ROAD_DIRT)));
    }
    function overlapsDecorOrProp(htx, hty) {
      var hcx = htx + 0.5, hcy = hty + 0.5;
      for (var di = 0; di < decorProps.length; di++) {
        var dp = decorProps[di];
        var hxPad = (dp.padX || dp.sizeTiles * 0.55) + 0.52;
        var hyPad = (dp.padY || dp.sizeTiles * 0.55) + 0.52;
        if (Math.abs(hcx - dp.tx) < hxPad && Math.abs(hcy - dp.ty) < hyPad) return true;
      }
      return false;
    }
    var wghLaneOffsets = [
      [5, -5], [5, -8], [5, -10], [5, -13], [5, 9], [5, 13],
      [-5, -13], [-5, -10], [-5, -5], [-9, -10], [-9, -5], [-9, 0], [-9, 11], [-5, 9], [-5, 13],
    ];
    var wghCandidates = [];
    var candOccupied = new Set();
    WGH_PERMANENT_SHOPS.forEach(function (shop) { candOccupied.add((cx + shop.dx) + ',' + (cy + shop.dy)); });
    WGH_OUTDOOR_LANDMARKS.forEach(function (lmk) { candOccupied.add((cx + lmk.dx) + ',' + (cy + lmk.dy)); });
    for (var hy = -14; hy <= 15; hy++) {
      for (var hx = -13; hx <= 9; hx++) {
        if (Math.abs(hx) <= 1 && Math.abs(hy) <= 1) continue;
        var htx = cx + hx, hty = cy + hy;
        if (candOccupied.has(htx + ',' + hty)) continue;
        var cur = tmap.get(htx + ',' + hty);
        if (cur && (cur.bld !== BLD_NONE || (cur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_RIVER | OV_PIER)))) continue;
        if (overlapsDecorOrProp(htx, hty)) continue;
        var adjRoad = isRoadAt(htx + 1, hty) || isRoadAt(htx - 1, hty) || isRoadAt(htx, hty + 1) || isRoadAt(htx, hty - 1);
        if (!adjRoad) continue;
        if (candOccupied.has((htx + 1) + ',' + hty) ||
            candOccupied.has((htx - 1) + ',' + hty) ||
            candOccupied.has(htx + ',' + (hty + 1)) ||
            candOccupied.has(htx + ',' + (hty - 1))) continue;
        if (((hx + hy) & 1) !== 0 && hash2(htx, hty, 701) < 0.55) continue;
        var door = DOOR_S;
        if (isRoadAt(htx, hty + 1)) door = DOOR_S;
        else if (isRoadAt(htx, hty - 1)) door = DOOR_N;
        else if (isRoadAt(htx + 1, hty)) door = DOOR_E;
        else if (isRoadAt(htx - 1, hty)) door = DOOR_W;
        var minLaneDist = Infinity;
        for (var li = 0; li < wghLaneOffsets.length; li++) {
          var ld = Math.hypot(hx - wghLaneOffsets[li][0], hy - wghLaneOffsets[li][1]);
          if (ld < minLaneDist) minLaneDist = ld;
        }
        candOccupied.add(htx + ',' + hty);
        wghCandidates.push({
          htx: htx, hty: hty, door: door,
          bld: hash2(htx, hty, 709) < 0.45 ? BLD_ROOF_SLATE : BLD_ROOF_RED,
          laneDist: minLaneDist,
          tie: hash2(htx, hty, 719),
        });
      }
    }
    var wghTargetRes = Math.max(1, town.roof_count || 135);
    wghCandidates.sort(function (a, b) {
      return (a.laneDist - b.laneDist) || (a.tie - b.tie) || (a.htx - b.htx) || (a.hty - b.hty);
    });
    var wghPlacedInner = 0;
    for (var wi = 0; wi < wghCandidates.length && wghPlacedInner < wghTargetRes; wi++) {
      var wc = wghCandidates[wi];
      setRec(wc.htx, wc.hty, { bld: wc.bld, door: wc.door });
      wghPlacedInner++;
    }
    // Second & third pass inside walls: build authentic walled-port terraced rowhouses (2-3 wide along streets) to hit exact town.roof_count (135) cleanly!
    for (var iPass = 0; iPass < 2 && wghPlacedInner < wghTargetRes; iPass++) {
      var wghExtra = [];
      for (var hy2 = -14; hy2 <= 15; hy2++) {
        for (var hx2 = -13; hx2 <= 9; hx2++) {
          if (Math.abs(hx2) <= 1 && Math.abs(hy2) <= 1) continue;
          var htx2 = cx + hx2, hty2 = cy + hy2;
          if (candOccupied.has(htx2 + ',' + hty2)) continue;
          var cur2 = tmap.get(htx2 + ',' + hty2);
          if (cur2 && (cur2.bld !== BLD_NONE || (cur2.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_RIVER | OV_PIER)))) continue;
          if (overlapsDecorOrProp(htx2, hty2)) continue;
          if (!(isRoadAt(htx2 + 1, hty2) || isRoadAt(htx2 - 1, hty2) || isRoadAt(htx2, hty2 + 1) || isRoadAt(htx2, hty2 - 1))) continue;
          var door2 = isRoadAt(htx2, hty2 + 1) ? DOOR_S : isRoadAt(htx2, hty2 - 1) ? DOOR_N : isRoadAt(htx2 + 1, hty2) ? DOOR_E : DOOR_W;
          var minLaneDist2 = Infinity;
          for (var li2 = 0; li2 < wghLaneOffsets.length; li2++) {
            var ld2 = Math.hypot(hx2 - wghLaneOffsets[li2][0], hy2 - wghLaneOffsets[li2][1]);
            if (ld2 < minLaneDist2) minLaneDist2 = ld2;
          }
          wghExtra.push({
            htx: htx2, hty: hty2, door: door2,
            bld: hash2(htx2, hty2, 709) < 0.45 ? BLD_ROOF_SLATE : BLD_ROOF_RED,
            laneDist: minLaneDist2,
            tie: hash2(htx2, hty2, 723 + iPass * 17),
          });
        }
      }
      wghExtra.sort(function (a, b) {
        return (Math.floor(a.laneDist / 2.2) - Math.floor(b.laneDist / 2.2)) || (a.tie - b.tie);
      });
      for (var wei = 0; wei < wghExtra.length && wghPlacedInner < wghTargetRes; wei++) {
        var we = wghExtra[wei];
        var nAdjIn = (candOccupied.has((we.htx + 1) + ',' + we.hty) ? 1 : 0) +
          (candOccupied.has((we.htx - 1) + ',' + we.hty) ? 1 : 0) +
          (candOccupied.has(we.htx + ',' + (we.hty + 1)) ? 1 : 0) +
          (candOccupied.has(we.htx + ',' + (we.hty - 1)) ? 1 : 0);
        // Pass 0 builds neat 2-wide terrace pairs (<=1 neighbor); Pass 1 finishes remaining 3-wide terraces (<=2 neighbors)
        if (iPass === 0 && nAdjIn > 1) continue;
        if (iPass === 1 && nAdjIn > 2) continue;
        candOccupied.add(we.htx + ',' + we.hty);
        setRec(we.htx, we.hty, { bld: we.bld, door: we.door });
        wghPlacedInner++;
      }
    }
    // 8b. Leaner South Gate Suburb: place exact town.outer_roof_count (42) houses across the compact dy=18..26 grid (1-to-1 with remaining outer households!)
    decorProps.push(
      { key: 'campfire_wagon_yard', tx: cx - 10.5, ty: cy + 23.0, sizeTiles: 1.45, rot: 0.05, padX: 0.85, padY: 0.85 },
      { key: 'boat_drydock', tx: cx + 13.0, ty: cy + 22.0, sizeTiles: 1.32, rot: 0.08, padX: 0.82, padY: 0.82 },
      { key: 'fish_rack_yard', tx: cx + 13.0, ty: cy + 25.4, sizeTiles: 1.26, rot: -0.05, padX: 0.78, padY: 0.74 },
      { key: 'barrels_crates', tx: cx - 1.5, ty: cy + 19.5, sizeTiles: 0.90, rot: 0.08, padX: 0.55, padY: 0.55 }
    );
    var wghOuterTarget = Math.max(0, town.outer_roof_count || 42);
    var wghSuburbPlaced = 0;
    for (var sPass = 0; sPass < 3 && wghSuburbPlaced < wghOuterTarget; sPass++) {
      var wghSuburbCands = [];
      for (var shy = 18; shy <= 26; shy++) {
        for (var shx = -14; shx <= 13; shx++) {
          var shtx = cx + shx, shty = cy + shy;
          if (candOccupied.has(shtx + ',' + shty)) continue;
          var scur = tmap.get(shtx + ',' + shty);
          if (scur && (scur.bld !== BLD_NONE || (scur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_RIVER | OV_PIER)))) continue;
          if (overlapsDecorOrProp(shtx, shty)) continue;
          // Keep doorway fronts of south_gate_inn (1,20) and shipyard_canteen (9,19) clear
          if ((shx === 0 && shy === 20) || (shx === 10 && shy === 19)) continue;
          var sAdjRoad = isRoadAt(shtx + 1, shty) || isRoadAt(shtx - 1, shty) || isRoadAt(shtx, shty + 1) || isRoadAt(shtx, shty - 1);
          if (sPass < 2 && !sAdjRoad) continue;
          if (sPass === 2 && !sAdjRoad) {
            var sNear2 = isRoadAt(shtx + 2, shty) || isRoadAt(shtx - 2, shty) || isRoadAt(shtx, shty + 2) || isRoadAt(shtx, shty - 2);
            if (!sNear2) continue;
          }
          wghSuburbCands.push({
            htx: shtx, hty: shty,
            bld: hash2(shtx, shty, 733) < 0.44 ? BLD_ROOF_SLATE : BLD_ROOF_RED,
            tie: hash2(shtx, shty, 739 + sPass * 29),
          });
        }
      }
      wghSuburbCands.sort(function (a, b) { return a.tie - b.tie; });
      for (var swi = 0; swi < wghSuburbCands.length && wghSuburbPlaced < wghOuterTarget; swi++) {
        var swc = wghSuburbCands[swi];
        var ax = swc.htx, ay = swc.hty;
        var nAdjSub = (candOccupied.has((ax + 1) + ',' + ay) ? 1 : 0) +
          (candOccupied.has((ax - 1) + ',' + ay) ? 1 : 0) +
          (candOccupied.has(ax + ',' + (ay + 1)) ? 1 : 0) +
          (candOccupied.has(ax + ',' + (ay - 1)) ? 1 : 0);
        if (sPass === 0 && nAdjSub > 0) continue;
        if (sPass === 1 && nAdjSub > 1) continue;
        if (sPass === 2 && nAdjSub > 2) continue;
        var sDoor = DOOR_S;
        if (isRoadAt(ax, ay + 1)) sDoor = DOOR_S;
        else if (isRoadAt(ax, ay - 1)) sDoor = DOOR_N;
        else if (isRoadAt(ax + 1, ay)) sDoor = DOOR_E;
        else if (isRoadAt(ax - 1, ay)) sDoor = DOOR_W;
        candOccupied.add(ax + ',' + ay);
        setRec(ax, ay, { bld: swc.bld, door: sDoor, outer: true });
        wghSuburbPlaced++;
      }
    }

    // 9. Irrigated Riverbank Wheat Farm outside the West Gate (nestled on fertile Zeon River meadow apron, connected directly to West Gate road — never floating on bare beach sand!)
    for (var my = -10; my <= 2; my++) {
      for (var mx = -28; mx <= -15; mx++) {
        var md = Math.hypot((mx + 21) / 7.2, (my + 4) / 6.2);
        if (md <= 1.05 + (smoothNoise(cx + mx, cy + my, 4.5, 431) - 0.5) * 0.25 || (mx >= -18 && my >= -2 && my <= 2)) {
          var mcur = tmap.get((cx + mx) + ',' + (cy + my));
          if (!mcur || !(mcur.ov & (OV_RIVER | OV_WALL))) {
            setRec(cx + mx, cy + my, { g: G_GRASS });
          }
        }
      }
    }
    // Dirt farm lane connecting West Gate smoothly out to the irrigated wheat farm entrance
    for (var wgx = -18; wgx <= -15; wgx++) {
      setRec(cx + wgx, cy, { g: G_GRASS, ov: OV_ROAD_DIRT });
    }
    [{ x0: -25, y0: -8, w: 8, h: 9 }].forEach(function (fp) {
      for (var fy = 0; fy < fp.h; fy++) {
        for (var fx = 0; fx < fp.w; fx++) {
          var ftx = cx + fp.x0 + fx, fty = cy + fp.y0 + fy;
          var ex = tmap.get(ftx + ',' + fty);
          if (ex && (ex.ov & (OV_RIVER | OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL))) continue;
          var border = fx === 0 || fy === 0 || fx === fp.w - 1 || fy === fp.h - 1;
          var gate = (fx === Math.floor(fp.w / 2) && fy === fp.h - 1) || (fx === fp.w - 1 && fy === Math.floor(fp.h / 2));
          setRec(ftx, fty, border ? { g: G_GRASS, ov: gate ? 0 : OV_FENCE } : { g: G_FARMLAND });
        }
      }
    });

    // Collect all real placed residential houses — 48 EXCLUSIVE Whitegull Harbor roofs (ZERO cross-town overlap) with min-usage balanced + neighborhood anti-repetition!
    var WGH_RES_POOL_RED = [
      'wgh_villa_warm', 'wgh_courtyard_house', 'house_terra_a', 'house_terra_b',
      'wgh_terrace_duplex', 'wgh_dormer_cottage', 'wgh_arch_courtyard', 'wgh_octagonal_bay',
      'wgh_cedar_gable', 'wgh_t_shape_cottage', 'wgh_balcony_house', 'wgh_split_level_red',
      'wgh_striped_awning_shop', 'wgh_cream_plaster_flat', 'town_hip_amber', 'town_garden_patio',
      'town_twin_red_step', 'town_terracotta_lean', 'town_ochre_twin_chimney',
      'wgh_bakery_oven_roof', 'wgh_clock_dormer_house', 'wgh_courtyard_well_villa', 'wgh_red_awning_mercer',
      'wgh_patchwork_ochre', 'wgh_river_balcony_flat', 'wgh_twin_hearth_duplex', 'wgh_corner_shop_l',
      'wgh_ropewalk_narrow', 'wgh_amber_hip_cupola',
    ];
    var WGH_RES_POOL_SLATE = [
      'wgh_sailmaker', 'wgh_narrow_row', 'house_slate_a', 'house_slate_b',
      'wgh_verdigris_manor', 'wgh_blue_dormer_row', 'wgh_slate_l_wing', 'wgh_skylight_atelier',
      'wgh_mossy_slate_gable', 'wgh_twin_gable_timber', 'town_blue_cross_gable', 'town_slate_courtyard',
      'town_blue_veranda',
      'wgh_coopery_longhouse', 'wgh_slate_oct_turret', 'wgh_chandler_canopy', 'wgh_sawtooth_workshop',
      'wgh_herb_conservatory', 'wgh_slate_patio_u',
    ];
    var houseSprites = new Map();
    var houses = [];
    var placedVisuals = [];
    var wghUsageCounts = {};
    function pickDiverseSprite(pool, htx, hty, seed) {
      var nearUsed = new Set();
      var closeUsed = new Set();
      for (var vi = 0; vi < placedVisuals.length; vi++) {
        var pv = placedVisuals[vi];
        var d = Math.hypot(pv.tx - htx, pv.ty - hty);
        if (d <= 4.4) nearUsed.add(pv.sp);
        if (d <= 2.6) closeUsed.add(pv.sp);
      }
      var avail = pool.filter(function (s) { return !nearUsed.has(s); });
      if (avail.length === 0) avail = pool.filter(function (s) { return !closeUsed.has(s); });
      if (avail.length === 0) avail = pool;
      var minUse = Infinity;
      for (var ai = 0; ai < avail.length; ai++) {
        var u = wghUsageCounts[avail[ai]] || 0;
        if (u < minUse) minUse = u;
      }
      var leastUsed = avail.filter(function (s) { return (wghUsageCounts[s] || 0) === minUse; });
      var pick = leastUsed[Math.floor(hash2(htx * 13 + 7, hty * 19 + 3, seed) * leastUsed.length) % leastUsed.length];
      wghUsageCounts[pick] = (wghUsageCounts[pick] || 0) + 1;
      placedVisuals.push({ tx: htx, ty: hty, sp: pick });
      return pick;
    }
    tmap.forEach(function (rec, k) {
      if (rec.bld !== BLD_NONE && !labels.has(k)) {
        var spk = k.split(',');
        var htx = Number(spk[0]), hty = Number(spk[1]);
        houses.push({ tx: htx, ty: hty, bld: rec.bld, door: rec.door, isOuter: !!rec.outer });
        var wPool = rec.bld === BLD_ROOF_SLATE ? WGH_RES_POOL_SLATE : WGH_RES_POOL_RED;
        houseSprites.set(k, pickDiverseSprite(wPool, htx, hty, 911));
      }
    });
    return {
      slug: town.slug, name: town.name,
      minTx: cx - 32, maxTx: cx + 25,
      minTy: cy - 18, maxTy: cy + 29,
      tiles: tmap, labels: labels, permanentDoors: permanentDoors,
      houseSprites: houseSprites, decorProps: decorProps, houses: houses,
    };
  }

  function createRegionalBlueprintCtx(town, halfW, halfH) {
    var cx = town.tile[0], cy = town.tile[1];
    var tmap = new Map(), labels = new Map(), permanentDoors = new Map();
    var landmarkSprites = new Map(), houseSprites = new Map(), shopCoords = new Map(), shopDoorsByKey = new Map();
    var decorProps = [];
    var shopFrontClear = new Set();
    function setRec(tx, ty, patch) {
      var k = tx + ',' + ty;
      var cur = tmap.get(k) || { g: null, ov: 0, bld: BLD_NONE, door: DOOR_NONE };
      if (patch.g !== undefined && patch.g !== null) cur.g = patch.g;
      if (patch.ov) cur.ov |= patch.ov;
      if (patch.clearOv) cur.ov &= ~patch.clearOv;
      if (patch.bld !== undefined) cur.bld = patch.bld;
      if (patch.door !== undefined) cur.door = patch.door;
      if (patch.outer !== undefined) cur.outer = !!patch.outer;
      tmap.set(k, cur);
    }
    function isRoadAt(tx, ty) {
      var rr = tmap.get(tx + ',' + ty);
      return !!(rr && (rr.ov & (OV_ROAD_STONE | OV_ROAD_DIRT)));
    }
    function carvePath(pts, ovFlag, gOpt) {
      for (var i = 0; i < pts.length - 1; i++) {
        var ax = pts[i][0], ay = pts[i][1], bx = pts[i + 1][0], by = pts[i + 1][1];
        // Chebyshev 8-way step count avoids 4-connected stair-stepping on diagonal palisades & walls
        var steps = Math.max(1, Math.abs(bx - ax), Math.abs(by - ay));
        for (var s = 0; s <= steps; s++) {
          var t = s / steps;
          var rx = Math.round(ax + (bx - ax) * t);
          var ry = Math.round(ay + (by - ay) * t);
          setRec(cx + rx, cy + ry, gOpt !== undefined ? { g: gOpt, ov: ovFlag } : { ov: ovFlag });
        }
      }
    }
    function placeShop(subKey, dx, dy, door, bld, label, sprite) {
      var tx = cx + dx, ty = cy + dy;
      var k = tx + ',' + ty;
      setRec(tx, ty, { clearOv: OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_FENCE, bld: bld, door: door });
      labels.set(k, label);
      landmarkSprites.set(k, sprite);
      permanentDoors.set(k, { tx: tx, ty: ty, side: door, bld: bld, label: label });
      var dvS = DOOR_VEC[door];
      if (dvS) {
        var ftx = tx + dvS[0], fty = ty + dvS[1];
        shopFrontClear.add(ftx + ',' + fty);
        // Keep the immediate flanking tiles of the landmark's street front open so residential roofs never crowd the shop entrance or sign!
        shopFrontClear.add((ftx + dvS[1]) + ',' + (fty + dvS[0]));
        shopFrontClear.add((ftx - dvS[1]) + ',' + (fty - dvS[0]));
      }
      if (subKey) {
        shopCoords.set(subKey, [tx + 0.5, ty + 0.5]);
        shopDoorsByKey.set(subKey, {
          tx: tx, ty: ty, side: door, bld: bld, label: label,
          nodeId: 'oi:' + town.slug + ':' + subKey,
        });
      }
    }
    function placeDecor(dx, dy, key, sizeTiles, rot) {
      decorProps.push({ key: key, tx: cx + dx, ty: cy + dy, sizeTiles: sizeTiles || 1.35, rot: rot || 0 });
    }
    function placeHouses(minDx, maxDx, minDy, maxDy, maxH, spritePool, bldFn, allowFn, isOuterFlag) {
      var placed = 0;
      for (var pass = 0; pass < 3 && placed < maxH; pass++) {
        var cands = [];
        for (var dy = minDy; dy <= maxDy; dy++) {
          for (var dx = minDx; dx <= maxDx; dx++) {
            if (allowFn && !allowFn(dx, dy)) continue;
            var htx = cx + dx, hty = cy + dy;
            var cur = tmap.get(htx + ',' + hty);
            if (cur && (cur.bld !== BLD_NONE || cur.g === G_FARMLAND || cur.g === G_SHALLOW || (cur.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_FENCE | OV_PIER | OV_RIVER)))) continue;
            if (shopFrontClear.has(htx + ',' + hty)) continue;
            var adjRoad = isRoadAt(htx + 1, hty) || isRoadAt(htx - 1, hty) || isRoadAt(htx, hty + 1) || isRoadAt(htx, hty - 1);
            if (pass === 0 && !adjRoad) continue;
            if (pass >= 1 && !adjRoad) {
              var near2 = isRoadAt(htx + 2, hty) || isRoadAt(htx - 2, hty) || isRoadAt(htx, hty + 2) || isRoadAt(htx, hty - 2) ||
                isRoadAt(htx + 1, hty + 1) || isRoadAt(htx - 1, hty + 1) || isRoadAt(htx + 1, hty - 1) || isRoadAt(htx - 1, hty - 1);
              if (!near2) continue;
            }
            var nearDecor = false;
            for (var di = 0; di < decorProps.length; di++) {
              var dpR = decorProps[di];
              var radR = Math.max(1.35, (dpR.sizeTiles || 1.35) * 0.58 + 0.52);
              if (Math.abs((htx + 0.5) - dpR.tx) < radR && Math.abs((hty + 0.5) - dpR.ty) < radR) { nearDecor = true; break; }
            }
            if (!nearDecor && shared.propBuckets && shared.propBuckets.size > 0) {
              var nearWp = queryPropsInRect(htx - 0.8, hty - 0.8, htx + 1.8, hty + 1.8);
              for (var wpi = 0; wpi < nearWp.length; wpi++) {
                if (Math.hypot((htx + 0.5) - nearWp[wpi].tx, (hty + 0.5) - nearWp[wpi].ty) < 1.15) { nearDecor = true; break; }
              }
            }
            if (nearDecor) continue;
            cands.push({ htx: htx, hty: hty, dx: dx, dy: dy, score: hash2(htx, hty, town.cell_id + 17 + pass * 31) });
          }
        }
        cands.sort(function (a, b) { return a.score - b.score; });
        for (var i = 0; i < cands.length && placed < maxH; i++) {
          var c = cands[i];
          var htx = c.htx, hty = c.hty;
          var nAdj = ((tmap.get((htx + 1) + ',' + hty)?.bld || 0) !== BLD_NONE ? 1 : 0) +
            ((tmap.get((htx - 1) + ',' + hty)?.bld || 0) !== BLD_NONE ? 1 : 0) +
            ((tmap.get(htx + ',' + (hty + 1))?.bld || 0) !== BLD_NONE ? 1 : 0) +
            ((tmap.get(htx + ',' + (hty - 1))?.bld || 0) !== BLD_NONE ? 1 : 0);
          if (pass === 0 && nAdj > 0) continue;
          if (pass === 1 && nAdj > 1) continue;
          if (pass === 2 && nAdj > 2) continue;
          // Ensure the chosen doorway side is actually walkable (not blocked by an adjacent building/wall/river)
          function canExitSide(exx, exy) {
            var er = tmap.get(exx + ',' + exy);
            if (!er) return true;
            return er.bld === BLD_NONE && !(er.ov & (OV_WALL | OV_FENCE | OV_RIVER));
          }
          var door = DOOR_NONE;
          if (isRoadAt(htx, hty + 1) && canExitSide(htx, hty + 1)) door = DOOR_S;
          else if (isRoadAt(htx, hty - 1) && canExitSide(htx, hty - 1)) door = DOOR_N;
          else if (isRoadAt(htx + 1, hty) && canExitSide(htx + 1, hty)) door = DOOR_E;
          else if (isRoadAt(htx - 1, hty) && canExitSide(htx - 1, hty)) door = DOOR_W;
          else if (canExitSide(htx, hty + 1)) door = DOOR_S;
          else if (canExitSide(htx, hty - 1)) door = DOOR_N;
          else if (canExitSide(htx + 1, hty)) door = DOOR_E;
          else if (canExitSide(htx - 1, hty)) door = DOOR_W;
          if (door === DOOR_NONE) continue;
          var bld = bldFn ? bldFn(htx, hty) : (hash2(htx, hty, town.cell_id) < 0.48 ? BLD_ROOF_SLATE : BLD_ROOF_RED);
          var baseG = (tmap.get(htx + ',' + hty)?.g) || G_GRASS;
          setRec(htx, hty, { g: baseG, bld: bld, door: door, outer: !!isOuterFlag });
          // Town-wide balanced min-usage + neighborhood anti-repetition pick (guarantees 0 duplicates whenever pool.length >= maxH!)
          var usedNearR = new Set();
          var townUseCounts = {};
          houseSprites.forEach(function (usedSp, usedK) {
            townUseCounts[usedSp] = (townUseCounts[usedSp] || 0) + 1;
            var uk = usedK.split(',');
            if (Math.hypot(Number(uk[0]) - htx, Number(uk[1]) - hty) <= 4.2) usedNearR.add(usedSp);
          });
          var rAvail = spritePool.filter(function (s) { return !usedNearR.has(s); });
          if (rAvail.length === 0) rAvail = spritePool;
          var minUseR = Infinity;
          for (var ri = 0; ri < rAvail.length; ri++) {
            var ru = townUseCounts[rAvail[ri]] || 0;
            if (ru < minUseR) minUseR = ru;
          }
          var rLeast = rAvail.filter(function (s) { return (townUseCounts[s] || 0) === minUseR; });
          var sp = rLeast[Math.floor(hash2(htx * 11 + 3, hty * 17 + 5, town.cell_id + 41) * rLeast.length) % rLeast.length];
          houseSprites.set(htx + ',' + hty, sp);
          placed++;
        }
      }
      return placed;
    }
    function finalize(extraR, isForestTown) {
      var houses = [];
      tmap.forEach(function (rec, k) {
        if (rec.bld !== BLD_NONE && !labels.has(k)) {
          var spk = k.split(',');
          houses.push({ tx: Number(spk[0]), ty: Number(spk[1]), bld: rec.bld, door: rec.door, isOuter: !!rec.outer });
        }
      });
      return {
        slug: town.slug, name: town.name,
        cx: cx, cy: cy, isForestTown: !!isForestTown,
        minTx: cx - halfW - extraR, maxTx: cx + halfW + extraR,
        minTy: cy - halfH - extraR, maxTy: cy + halfH + extraR,
        tiles: tmap, labels: labels, permanentDoors: permanentDoors,
        landmarkSprites: landmarkSprites, houseSprites: houseSprites,
        shopCoords: shopCoords, shopDoorsByKey: shopDoorsByKey, decorProps: decorProps, houses: houses,
      };
    }
    return {
      cx: cx, cy: cy, tmap: tmap, shopCoords: shopCoords, decorProps: decorProps,
      setRec: setRec, isRoadAt: isRoadAt, carvePath: carvePath,
      placeShop: placeShop, placeDecor: placeDecor, placeHouses: placeHouses, finalize: finalize,
    };
  }

  // 2. 鷗尾漁港 — 南向彎月黑潮漁灣（北陸面弧形防禦石牆、南面敞開暖沙漁灘＋三座錯落漁棧＋彎月海濱魚市）
  function buildGullTailPortBlueprint(town) {
    var b = createRegionalBlueprintCtx(town, 16, 14);
    var cx = b.cx, cy = b.cy;
    var lm = town.landmarks || ['鷗尾漁港鐵匠鋪', '苦艾草藥堂', '鷗尾漁港木桶酒館', '鷗尾漁港車馬站'];
    // 2. 鷗尾漁港 — 緊湊飽滿之南向石板海港城（北弧牆＋東西雙翼石牆入海、民居延伸至臨港街、南岸魚市與港務作業帶零大空地）
    for (var dy = -12; dy <= 11; dy++) {
      for (var dx = -14; dx <= 14; dx++) {
        var wallY = -10 + Math.round((dx * dx) / 26);
        if (dy < wallY) continue;
        b.setRec(cx + dx, cy + dy, { g: G_COBBLE });
      }
    }
    for (var sdx = -14; sdx <= 14; sdx++) {
      for (var sdy = 12; sdy <= 16; sdy++) {
        b.setRec(cx + sdx, cy + sdy, { g: G_SHALLOW });
      }
    }
    for (var wx = -14; wx <= 14; wx++) {
      var wy = -10 + Math.round((wx * wx) / 26);
      if (Math.abs(wx) > 1) {
        b.setRec(cx + wx, cy + wy, { ov: OV_WALL });
        if (Math.abs(wx) === 14) {
          for (var sideY = wy; sideY <= 15; sideY++) b.setRec(cx + wx, cy + sideY, { ov: OV_WALL });
        }
      }
    }
    b.carvePath([[-12, 9], [-6, 9], [0, 9], [7, 9], [12, 9]], OV_ROAD_STONE);
    b.carvePath([[-12, 4], [-7, 3], [0, 3], [7, 3], [12, 4]], OV_ROAD_STONE);
    b.carvePath([[-10, -2], [-5, -3], [0, -3], [6, -3], [11, -1]], OV_ROAD_STONE);
    b.carvePath([[-7, -6], [-2, -7], [3, -7], [8, -5]], OV_ROAD_STONE);
    b.carvePath([[0, -10], [0, -3], [0, 11]], OV_ROAD_STONE);
    b.carvePath([[-6, -6], [-6, 11]], OV_ROAD_STONE);
    b.carvePath([[6, -5], [6, 3], [7, 4], [7, 11]], OV_ROAD_STONE);
    b.carvePath([[-11, 0], [-11, 9]], OV_ROAD_STONE);
    b.carvePath([[11, 0], [11, 9]], OV_ROAD_STONE);
    for (var py = -1; py <= 1; py++) {
      for (var px = -1; px <= 1; px++) b.setRec(cx + px, cy + py, { g: G_COBBLE, ov: OV_ROAD_STONE });
    }
    // Compact coastal fishing jetties (short straight outer jetties + small center T-jetty; NO ocean-going deep piers)
    [[-6, 15, false], [0, 16, true], [7, 15, false]].forEach(function (pr) {
      for (var psy = 12; psy <= pr[1]; psy++) b.setRec(cx + pr[0], cy + psy, { ov: OV_PIER });
      if (pr[2]) {
        for (var pwx = -1; pwx <= 1; pwx++) b.setRec(cx + pr[0] + pwx, cy + pr[1], { ov: OV_PIER });
      }
    });
    b.placeShop('bal_forge', -8, -4, DOOR_S, BLD_ROOF_SLATE, lm[0], 'forge_shop');
    b.placeShop('herb_hall', 8, -4, DOOR_S, BLD_ROOF_RED, lm[1], 'herb_shop');
    b.placeShop('rusty_anchor_tavern', 3, 2, DOOR_S, BLD_ROOF_RED, lm[2], 'tavern_inn');
    b.placeShop('grain_market_hall', -3, 2, DOOR_S, BLD_ROOF_RED, '漁市鹽糧行', 'gtp_lm_grain_hall');
    b.placeShop('saltwave_shack', -8, 8, DOOR_S, BLD_ROOF_RED, '黑潮魚湯酒寮', 'gtp_lm_saltwave_shack');
    b.placeShop('gale_carriage', -2, -8, DOOR_E, BLD_ROOF_SLATE, lm[3], 'coast_fish_shed');
    b.placeShop('tally_house', 1, 8, DOOR_S, BLD_ROOF_SLATE, '港務記籌寮屋', 'coast_fish_shed');
    b.shopCoords.set('plaza', [cx + 0.5, cy + 0.5]);
    b.shopCoords.set('north_gate', [cx + 0.5, cy - 9.5]);
    b.shopCoords.set('south_gate', [cx + 0.5, cy + 9.5]);
    b.shopCoords.set('dock', [cx + 0.5, cy + 11.5]);
    b.shopCoords.set('smithy_st', [cx - 5.5, cy - 2.5]);
    b.shopCoords.set('tavern_st', [cx + 3.5, cy + 3.5]);
    b.shopCoords.set('net_drying_ln', [cx + 8.5, cy + 3.5]);
    b.shopCoords.set('whalebone_ln', [cx - 8.5, cy - 2.5]);
    b.shopCoords.set('oyster_ln', [cx + 9.5, cy - 1.5]);
    b.shopCoords.set('cliff_steps_ln', [cx - 5.5, cy - 5.5]);
    b.shopCoords.set('kelp_ln', [cx - 9.5, cy + 3.5]);
    // Coastal fishing village waterfront: fish drying racks, fish market stalls, drydock & salt barrels (NO commercial ocean warehouses!)
    b.placeDecor(-3.2, 10.6, 'strait_canopy_stall', 1.32, 0.03);
    b.placeDecor(3.4, 10.6, 'strait_canopy_stall', 1.32, -0.03);
    b.placeDecor(-9.4, 10.6, 'fish_rack_yard', 1.38, 0.04);
    b.placeDecor(9.6, 10.6, 'fish_rack_yard', 1.38, -0.04);
    b.placeDecor(-12.2, 10.5, 'boat_drydock', 1.28, 0.10);
    b.placeDecor(12.0, 10.6, 'strait_canopy_stall', 1.22, -0.06);
    b.placeDecor(-7.5, 10.6, 'barrels_crates', 0.92, -0.08);
    b.placeDecor(8.2, 10.6, 'barrels_crates', 0.92, 0.10);
    b.placeDecor(-1.5, 10.7, 'barrels_crates', 0.92, 0.08);
    b.placeDecor(1.5, 10.7, 'barrels_crates', 0.92, -0.10);
    b.placeDecor(-3.2, 7.6, 'fish_rack_yard', 1.28, 0.05);
    b.placeDecor(3.6, 7.6, 'fish_rack_yard', 1.28, -0.05);
    b.placeDecor(-1.0, -0.6, 'well_plaza_fountain', 1.15, 0);
    // 36 EXCLUSIVE Gull Tail Port coastal fishing roofs (ZERO cross-town overlap)
    var gtpPool = [
      'coast_net_house', 'coast_stilt_hut', 'coast_blue_tile', 'coast_fish_shed',
      'gtp_driftwood_low_gable', 'gtp_seablue_patch_roof', 'gtp_smokehouse_twin_flue', 'gtp_net_awning_shack',
      'gtp_salt_drying_terrace', 'gtp_boatyard_long_shed', 'gtp_oyster_slate_l', 'gtp_weighted_shingle_hip',
      'gtp_cheese_cellar_roof', 'gtp_teal_dormer_cottage', 'gtp_double_fish_barn', 'gtp_tar_canvas_lean',
      'gtp_kelp_thatch_hut', 'gtp_harbor_t_shack', 'gtp_courtyard_net_house', 'gtp_copper_salt_manor',
      'gtp_b_sail_patch_gable', 'gtp_b_oyster_shell_hip', 'gtp_b_twin_net_lean', 'gtp_b_salt_brine_barn',
      'gtp_b_cross_drift_shack', 'gtp_b_aqua_step_gable', 'gtp_b_curved_keel_shed', 'gtp_b_split_blue_wood',
      'gtp_b_oct_fish_pavilion', 'gtp_b_rope_lashed_l', 'gtp_b_blue_awning_bakery', 'gtp_b_triple_gable_row',
      'gtp_b_flat_tar_deck', 'gtp_b_courtyard_salt_inn', 'gtp_b_moss_kelp_t', 'gtp_b_lantern_wharf_hall',
    ];
    b.placeHouses(-13, 13, -9, 8, Math.max(1, town.roof_count || 97), gtpPool, null, function (dx, dy) {
      var wallY = -10 + Math.round((dx * dx) / 26);
      return dy > wallY && dy <= 8 && !(Math.abs(dx) <= 1 && Math.abs(dy) <= 1);
    });
    // Compacted North Gate Outer Suburb (32 outer houses after 36-house inner-wall infill)
    for (var gdy = -23; gdy <= -11; gdy++) {
      for (var gdx = -16; gdx <= 16; gdx++) {
        var gWallY = Math.abs(gdx) <= 14 ? (-10 + Math.round((gdx * gdx) / 26)) : -2;
        if (gdy >= gWallY - 1) continue;
        var gCur = b.tmap.get((cx + gdx) + ',' + (cy + gdy));
        if (!gCur) b.setRec(cx + gdx, cy + gdy, { g: G_GRASS });
      }
    }
    b.carvePath([[0, -10], [0, -20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-13, -15], [0, -15], [13, -15]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-11, -20], [0, -20], [11, -20]], OV_ROAD_DIRT, G_GRASS);
    [-11, -5, 5, 11].forEach(function (gxLane) {
      b.carvePath([[gxLane, -15], [gxLane, -20]], OV_ROAD_DIRT, G_GRASS);
    });
    b.placeDecor(-13.2, -17.5, 'boat_drydock', 1.24, 0.08);
    b.placeDecor(13.2, -17.5, 'fish_rack_yard', 1.24, -0.06);
    b.placeDecor(2.4, -17.2, 'strait_canopy_stall', 1.18, 0.04);
    b.placeDecor(-2.4, -17.2, 'barrels_crates', 0.88, -0.08);
    // Keep Gull Tail Port North Gate throat open (dy = -11..-13 at |dx| <= 1) for welcoming arrival apron
    b.placeHouses(-14, 14, -22, -12, Math.max(0, town.outer_roof_count || 32), gtpPool, null, function (dx, dy) {
      var gWallY2 = Math.abs(dx) <= 14 ? (-10 + Math.round((dx * dx) / 26)) : -2;
      if (Math.abs(dx) <= 1 && dy >= -14) return false;
      return dy <= gWallY2 - 2 && dy >= -22;
    }, true);
    return b.finalize(24);
  }

  // 3. 西峽渡口 — 西岸南北條帶狀海峽渡港（無方城牆、雙西向貨棧長堤、南北順岸商業大道與東坡民居）
  function buildWestStraitFerryBlueprint(town) {
    var b = createRegionalBlueprintCtx(town, 14, 15);
    var cx = b.cx, cy = b.cy;
    var lm = town.landmarks || ['西峽渡口鐵匠鋪', '苦艾草藥堂', '西峽渡口木桶酒館', '西峽渡口車馬站'];
    function isSmoothWaterAt(tx, ty) {
      var bw = sampleLutBiomeWeights(tx, ty);
      var cw = (smoothNoise(tx, ty, 42, 173) - 0.5) * 0.22 + (smoothNoise(tx, ty, 15, 211) - 0.5) * 0.08;
      return (bw.waterW + cw) > 0.50;
    }
    for (var dy = -13; dy <= 13; dy++) {
      var shoreX = -7 + Math.round(Math.sin(dy * 0.20) * 1.4);
      var minShoreX = shoreX - 18;
      for (var dx = minShoreX; dx <= 10; dx++) {
        if (dx < shoreX - 2) {
          // NEVER overwrite natural smooth sea water with G_SAND (must match chunk generator & bare_ground shoreline!)
          if (isSmoothWaterAt(cx + dx, cy + dy)) continue;
        }
        var inCoreCobble = dx >= -5 && dx <= 9 && dy >= -11 && dy <= 11 && dx > shoreX + 1;
        b.setRec(cx + dx, cy + dy, { g: dx <= shoreX + 1 ? G_SAND : (inCoreCobble ? G_COBBLE : G_GRASS) });
      }
    }
    b.carvePath([[-5, -12], [-6, -6], [-6, 0], [-5, 6], [-4, 12]], OV_ROAD_STONE);
    b.carvePath([[-1, -11], [-1, -2]], OV_ROAD_STONE);
    b.carvePath([[-1, 2], [-1, 11]], OV_ROAD_STONE);
    b.carvePath([[3, -11], [4, -4], [3, 2], [4, 11]], OV_ROAD_STONE);
    b.carvePath([[9, -11], [9, 11]], OV_ROAD_STONE);
    b.carvePath([[-5, -11], [9, -11]], OV_ROAD_STONE);
    b.carvePath([[-6, -7], [9, -7]], OV_ROAD_STONE);
    b.carvePath([[-6, 0], [0, 0], [4, 1], [9, 1]], OV_ROAD_STONE);
    b.carvePath([[-5, 7], [9, 7]], OV_ROAD_STONE);
    b.carvePath([[-4, 11], [9, 11]], OV_ROAD_STONE);
    for (var py = -1; py <= 1; py++) {
      for (var px = -2; px <= 1; px++) b.setRec(cx + px, cy + py, { g: G_COBBLE, ov: OV_ROAD_STONE });
    }
    // Dynamic smooth-shoreline stone harbor causeways + seafront promenade + 100% over-water wooden piers!
    // Uses the exact same smooth shoreline function as chunk terrain & bare_ground so piers NEVER sit on dry sand at ANY zoom (50m/20m/10m).
    var wsfPierTips = {};
    [[-3, 4, true], [5, 3, false]].forEach(function (pr) {
      var pdy = pr[0], seaLen = pr[1], isT = pr[2];
      var waterStart = 18;
      for (var sx = 8; sx <= 28; sx++) {
        if (isSmoothWaterAt(cx - sx, cy + pdy)) { waterStart = sx; break; }
      }
      var causewayEnd = Math.max(10, waterStart - 1);
      var pierEnd = waterStart + seaLen;
      wsfPierTips[pdy] = { waterStart: waterStart, causewayEnd: causewayEnd, pierEnd: pierEnd };
      for (var cax = 6; cax <= causewayEnd; cax++) {
        b.setRec(cx - cax, cy + pdy, { g: G_SAND, ov: OV_ROAD_STONE });
      }
      for (var psx = waterStart; psx <= pierEnd; psx++) {
        b.setRec(cx - psx, cy + pdy, { g: G_SHALLOW, ov: OV_PIER });
      }
      if (isT) {
        for (var pwy = -1; pwy <= 1; pwy++) {
          b.setRec(cx - pierEnd, cy + pdy + pwy, { g: G_SHALLOW, ov: OV_PIER });
        }
      }
    });
    // Seafront stone promenade strictly on dry sand just east of the shoreline linking north & south causeways
    var promX = Math.min(wsfPierTips[-3].causewayEnd, wsfPierTips[5].causewayEnd);
    for (var prmy = -3; prmy <= 5; prmy++) {
      var safePromX = promX;
      while (safePromX > 7 && isSmoothWaterAt(cx - safePromX, cy + prmy)) safePromX--;
      b.setRec(cx - safePromX, cy + prmy, { g: G_SAND, ov: OV_ROAD_STONE });
    }
    b.placeShop('gale_carriage', -3, -3, DOOR_W, BLD_ROOF_SLATE, lm[3], 'strait_warehouse');
    b.placeShop('grain_market_hall', 1, -3, DOOR_S, BLD_ROOF_RED, '渡頭茶糧棧', 'wsf_lm_tea_grain_hall');
    b.placeShop('rusty_anchor_tavern', -3, 4, DOOR_W, BLD_ROOF_RED, lm[2], 'strait_guild_inn');
    b.placeShop('bal_forge', 5, -5, DOOR_W, BLD_ROOF_SLATE, lm[0], 'forge_shop');
    b.placeShop('herb_hall', 6, 3, DOOR_W, BLD_ROOF_RED, lm[1], 'strait_teal_manor');
    b.placeShop('tally_house', -7, -2, DOOR_N, BLD_ROOF_SLATE, '港務記籌寮屋', 'coast_fish_shed');
    b.shopCoords.set('plaza', [cx + 0.5, cy + 0.5]);
    b.shopCoords.set('north_gate', [cx - 4.5, cy - 11.5]);
    b.shopCoords.set('south_gate', [cx - 3.5, cy + 11.5]);
    b.shopCoords.set('dock', [cx - promX + 0.5, cy - 2.5]);
    b.shopCoords.set('smithy_st', [cx + 4.5, cy - 4.5]);
    b.shopCoords.set('tavern_st', [cx - 5.5, cy + 4.5]);
    b.shopCoords.set('ferry_row', [cx - 5.5, cy - 5.5]);
    b.shopCoords.set('rope_shed_ln', [cx - 4.5, cy + 7.5]);
    b.shopCoords.set('star_watch_ln', [cx + 4.5, cy + 6.5]);
    b.placeDecor(-promX + 1.8, -4.55, 'harbor_crane_crates', 1.18, 2.55);
    b.placeDecor(-promX + 2.4, 6.85, 'fish_rack_yard', 1.32, 1.52);
    b.placeDecor(-promX + 1.6, 3.45, 'barrels_crates', 0.92, 0.12);
    b.placeDecor(-promX + 1.6, -1.45, 'barrels_crates', 0.92, -0.08);
    b.placeDecor(-1.2, -1.2, 'strait_canopy_stall', 1.38, 0.05);
    b.placeDecor(1.0, 2.6, 'strait_canopy_stall', 1.30, -0.08);
    b.placeDecor(-promX + 2.6, 9.8, 'boat_drydock', 1.30, 1.48);
    // 38 EXCLUSIVE West Strait Ferry continental trade roofs (exceeds 30 houses -> 0 duplicates!)
    var wsfPool = [
      'strait_warehouse', 'strait_guild_inn', 'strait_teal_manor', 'town_mansard_ochre',
      'town_copper_cupola', 'town_teal_l_house',
      'wsf_mansard_indigo', 'wsf_copper_dome_exchange', 'wsf_burgundy_guildhall', 'wsf_hoist_warehouse',
      'wsf_ochre_mansard_l', 'wsf_twin_spire_inn', 'wsf_customs_u_court', 'wsf_striped_silk_arcade',
      'wsf_diamond_slate_manor', 'wsf_verdigris_pavilion', 'wsf_amber_step_gable', 'wsf_glass_atrium_hall',
      'wsf_slate_balcony_suite', 'wsf_dual_copper_warehouse', 'wsf_crimson_hip_turret', 'wsf_continental_row_trio',
      'wsf_b_mansard_copper_cap', 'wsf_b_burgundy_l_exchange', 'wsf_b_oct_clock_hall', 'wsf_b_ochre_arcade_shop',
      'wsf_b_twin_mansard_villa', 'wsf_b_glass_gallery_long', 'wsf_b_turret_t_manor', 'wsf_b_hanseatic_step_pair',
      'wsf_b_verdigris_hip_rotunda', 'wsf_b_customs_ring_depot', 'wsf_b_plum_balcony_house', 'wsf_b_checkered_tile_hall',
      'wsf_b_copper_u_guild', 'wsf_b_dormer_row_inn', 'wsf_b_amber_wing_manor', 'wsf_b_vaulted_copper_shed',
    ];
    // Compacted Outer Districts (28 outer houses after 30-house core infill — paved BEFORE placing houses so roads NEVER clip a house!)
    for (var wdy = -17; wdy <= 17; wdy++) {
      var wShoreX = -7 + Math.round(Math.sin(wdy * 0.20) * 1.4);
      for (var wdx = wShoreX + 2; wdx <= 16; wdx++) {
        if (wdx <= 10 && wdy >= -13 && wdy <= 13) continue;
        if (isSmoothWaterAt(cx + wdx, cy + wdy)) continue;
        if (!b.tmap.get((cx + wdx) + ',' + (cy + wdy))) {
          b.setRec(cx + wdx, cy + wdy, { g: wdx <= wShoreX + 3 ? G_SAND : G_GRASS });
        }
      }
    }
    // North barge expansion roads (dy = -12..-15)
    b.carvePath([[-5, -12], [-4, -15], [14, -15]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[3, -11], [3, -15]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[9, -11], [9, -15]], OV_ROAD_STONE, G_GRASS);
    // South shallow ferry expansion roads (dy = 12..15)
    b.carvePath([[-4, 12], [-3, 15], [14, 15]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[4, 11], [4, 15]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[9, 11], [9, 15]], OV_ROAD_STONE, G_GRASS);
    // East slope strait warehouse avenue (compact closed loop at dx = 14)
    b.carvePath([[14, -15], [14, 15]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[9, -7], [14, -7]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[9, 1], [14, 0]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[9, 7], [14, 7]], OV_ROAD_STONE, G_GRASS);
    b.placeDecor(-1.5, -13.2, 'barrels_crates', 0.90, 0.12);
    b.placeDecor(-0.5, 13.4, 'boat_drydock', 1.22, 1.48);
    b.placeDecor(12.2, -3.5, 'harbor_crane_crates', 1.12, 0.25);
    b.placeHouses(-7, 10, -11, 11, Math.max(1, town.roof_count || 61), wsfPool, null, function (dx, dy) {
      return dx >= -5 && dx <= 10 && !(dx >= -2 && dx <= 1 && Math.abs(dy) <= 1);
    });
    b.placeHouses(-4, 15, -16, 16, Math.max(0, town.outer_roof_count || 28), wsfPool, null, function (dx, dy) {
      var inOldCore = dx <= 10 && dy >= -11 && dy <= 11;
      if (inOldCore) return false;
      return !isSmoothWaterAt(cx + dx, cy + dy) && dx >= -3;
    }, true);
    return b.finalize(20);
  }

  // 4. 灰松林驛 — 密林環抱的開闊林間大驛站（零石板井字格！溫潤夯土大院＋中央篝火馬車廣場＋原木松林驛舍＋天然古松環伺）
  function buildGreypinePostBlueprint(town) {
    var b = createRegionalBlueprintCtx(town, 16, 15);
    var cx = b.cx, cy = b.cy;
    var lm = town.landmarks || ['灰松林驛鐵匠鋪', '苦艾草藥堂', '灰松林驛木桶酒館', '灰松林驛車馬站'];
    for (var dy = -24; dy <= 24; dy++) {
      for (var dx = -26; dx <= 26; dx++) {
        var rNorm = Math.hypot(dx / 13.5, dy / 12.2) + (smoothNoise(cx + dx, cy + dy, 5.5, 673) - 0.5) * 0.34;
        if (rNorm <= 1.0) {
          b.setRec(cx + dx, cy + dy, { g: G_GRASS });
        } else if (Math.abs(dx) > 2 && Math.abs(dy) > 2 && hash2(cx + dx, cy + dy, 683) < 0.76) {
          b.setRec(cx + dx, cy + dy, { g: G_FOREST });
        }
      }
    }
    b.carvePath([[-11, 1], [-6, 0], [0, 0], [6, -1], [11, 0]], OV_ROAD_DIRT);
    b.carvePath([[0, -10], [-1, -5], [0, 0], [1, 5], [0, 10]], OV_ROAD_DIRT);
    b.carvePath([[-6, -5], [0, -6], [6, -4], [7, 2], [2, 6], [-5, 5], [-7, 0], [-6, -5]], OV_ROAD_DIRT);
    // Natural organic forest-waystation crossroads apron (not a huge bald circular slab!)
    for (var py = -2; py <= 2; py++) {
      for (var px = -2; px <= 2; px++) {
        if (Math.abs(px) + Math.abs(py) <= 2) b.setRec(cx + px, cy + py, { g: G_GRASS, ov: OV_ROAD_DIRT });
      }
    }
    [
      [[-10, -6], [-7, -9], [-3, -10]],
      [[3, -10], [8, -8], [11, -4]],
      [[10, 5], [7, 9], [3, 10]],
      [[-3, 10], [-8, 8], [-11, 4]],
    ].forEach(function (arc) { b.carvePath(arc, OV_FENCE); });
    b.placeShop('rusty_anchor_tavern', 4, -3, DOOR_S, BLD_ROOF_RED, lm[2], 'pine_lodge_long');
    b.placeShop('tidewatch_teahouse', -2, 2, DOOR_S, BLD_ROOF_SLATE, '松香茶寮糧棧', 'gp_lm_tea_grain_hall');
    b.placeShop('gale_carriage', -5, 3, DOOR_E, BLD_ROOF_SLATE, lm[3], 'pine_horse_stable');
    b.placeShop('bal_forge', -5, -4, DOOR_S, BLD_ROOF_SLATE, lm[0], 'forge_shop');
    b.placeShop('herb_hall', 5, 4, DOOR_W, BLD_ROOF_RED, lm[1], 'herb_shop');
    b.shopCoords.set('plaza', [cx + 0.5, cy + 0.5]);
    b.shopCoords.set('north_gate', [cx + 0.5, cy - 9.5]);
    b.shopCoords.set('south_gate', [cx + 0.5, cy + 9.5]);
    b.shopCoords.set('smithy_st', [cx - 4.5, cy - 2.5]);
    b.shopCoords.set('tavern_st', [cx + 3.5, cy - 1.5]);
    b.shopCoords.set('pine_resin_ln', [cx + 6.5, cy - 3.5]);
    b.shopCoords.set('sawmill_ln', [cx - 5.5, cy + 4.5]);
    b.shopCoords.set('moss_well_ln', [cx + 4.5, cy + 4.5]);
    b.placeDecor(-0.4, -1.2, 'campfire_wagon_yard', 1.65, 0.08);
    b.placeDecor(2.4, 7.2, 'market_tea_pavilion', 1.35, 0);
    // 林間驛站廣場周邊山貨與旅商小攤（保持中央十字土路與五間商鋪門前暢通）
    b.placeDecor(2.3, 1.8, 'strait_canopy_stall', 1.24, -0.04);
    b.placeDecor(-2.4, -1.8, 'strait_canopy_stall', 1.22, 0.05);
    b.placeDecor(1.8, -2.0, 'barrels_crates', 0.88, 0.12);
    // 36 EXCLUSIVE Greypine Post woodland/elven-waystation roofs (exceeds 27 houses -> 0 duplicates!)
    var gpPool = [
      'pine_log_cabin', 'pine_lodge_long', 'pine_horse_stable', 'pine_charcoal_hut',
      'gp_cedar_moss_gable', 'gp_elven_leaf_pavilion', 'gp_bark_shingle_l', 'gp_herb_drying_lodge',
      'gp_round_woodland_hut', 'gp_curved_eave_hall', 'gp_wheelwright_timber', 'gp_twin_pine_compound',
      'gp_mossy_hip_lodge', 'gp_hex_forest_study', 'gp_ferns_veranda_house', 'gp_split_shingle_t',
      'gp_arched_timber_barn', 'gp_u_courtyard_lodge', 'gp_three_leaf_cluster', 'gp_steep_chalet_pine',
      'gp_b_twin_leaf_cottage', 'gp_b_pine_sawmill_long', 'gp_b_moss_domed_apothecary', 'gp_b_elven_porch_hall',
      'gp_b_oct_ranger_lodge', 'gp_b_vine_arbor_l', 'gp_b_bark_cross_hall', 'gp_b_wagon_canopy_stable',
      'gp_b_tiered_pagoda_wood', 'gp_b_round_bark_twin', 'gp_b_herb_skylight_gable', 'gp_b_courtyard_tree_inn',
      'gp_b_steep_moss_t', 'gp_b_curved_deck_house', 'gp_b_charcoal_log_shed', 'gp_b_petal_pavilion_five',
    ];
    b.placeHouses(-10, 10, -9, 9, Math.max(1, town.roof_count || 27), gpPool, null, function (dx, dy) {
      return Math.hypot(dx, dy) >= 2.8 && Math.hypot(dx / 10.5, dy / 9.5) <= 0.96;
    });
    // Population v6 Three Woodland Suburb Clearings (South Relay Stables, North Lumber Camp, SW Warm Slope Herb Hamlet — cradled inside ancient pine forest!)
    for (var gfy = -28; gfy <= 28; gfy++) {
      for (var gfx = -28; gfx <= 28; gfx++) {
        if (!b.tmap.get((cx + gfx) + ',' + (cy + gfy)) && hash2(cx + gfx, cy + gfy, 689) < 0.78) {
          b.setRec(cx + gfx, cy + gfy, { g: G_FOREST });
        }
      }
    }
    var gpClearings = [
      { cx0: 0, cy0: 17, rx: 11.5, ry: 6.8 },   // relay_stable_ln (south)
      { cx0: 0, cy0: -17, rx: 11.5, ry: 6.8 },  // greypine_lumber_ln (north)
      { cx0: -17, cy0: 4, rx: 6.8, ry: 10.5 },  // warm_slope_herb_ln (southwest)
    ];
    for (var cy2 = -25; cy2 <= 25; cy2++) {
      for (var cx2 = -25; cx2 <= 14; cx2++) {
        for (var ci = 0; ci < gpClearings.length; ci++) {
          var cl = gpClearings[ci];
          var dCl = Math.hypot((cx2 - cl.cx0) / cl.rx, (cy2 - cl.cy0) / cl.ry) + (smoothNoise(cx + cx2, cy + cy2, 4.5, 701 + ci) - 0.5) * 0.24;
          if (dCl <= 1.0) {
            var existingG = b.tmap.get((cx + cx2) + ',' + (cy + cy2));
            if (!existingG || existingG.g === G_FOREST) {
              b.setRec(cx + cx2, cy + cy2, { g: G_GRASS });
            }
          }
        }
      }
    }
    // South relay stables roads (clean closed woodland loop, ZERO dangling stubs)
    b.carvePath([[0, 10], [0, 20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-8, 15], [8, 15]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-8, 20], [8, 20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-8, 15], [-8, 20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[8, 15], [8, 20]], OV_ROAD_DIRT, G_GRASS);
    // North lumber camp roads
    b.carvePath([[0, -10], [0, -20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-8, -15], [8, -15]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-8, -20], [8, -20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-8, -15], [-8, -20]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[8, -15], [8, -20]], OV_ROAD_DIRT, G_GRASS);
    // Southwest warm-slope herb clearing roads
    b.carvePath([[-11, 1], [-16, 1], [-16, 11], [-8, 15]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-21, -3], [-21, 9], [-16, 9]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-16, -3], [-16, 1]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-21, -3], [-16, -3]], OV_ROAD_DIRT, G_GRASS);
    b.carvePath([[-21, 5], [-16, 5]], OV_ROAD_DIRT, G_GRASS);
    b.placeDecor(2.6, 17.5, 'campfire_wagon_yard', 1.48, 0.06);
    b.placeDecor(-2.6, -17.5, 'barrels_crates', 0.94, -0.08);
    b.placeDecor(-18.5, 2.8, 'well_stone', 0.94, 0);
    b.placeHouses(-23, 11, -23, 23, Math.max(0, town.outer_roof_count || 48), gpPool, null, function (dx, dy) {
      if (Math.hypot(dx / 11.2, dy / 10.2) <= 1.0) return false;
      var recG = b.tmap.get((cx + dx) + ',' + (cy + dy));
      return !!(recG && recG.g === G_GRASS);
    }, true);
    return b.finalize(28, true);
  }

  // 5. 北岬燈塔（海風北塢）— 狹長玄武岩斷崖避風凹塢（北面狹窄石灘漁塢、NW 峭壁長明燈塔＋NE 烽火望樓、抗風石屋緊簇）
  function buildNorthCapeBeaconBlueprint(town) {
    var b = createRegionalBlueprintCtx(town, 13, 13);
    var cx = b.cx, cy = b.cy;
    var lm = town.landmarks || ['北岬燈塔鐵匠鋪', '苦艾草藥堂', '北岬燈塔木桶酒館', '北岬燈塔車馬站'];
    // 緊湊全石板北岬石堡港（城牆收緊貼合玄武岩屋群、北岸燈塔與望樓雄踞海堤旁、零荒蕪空地）
    for (var dy = -9; dy <= 7; dy++) {
      for (var dx = -9; dx <= 9; dx++) {
        b.setRec(cx + dx, cy + dy, { g: G_COBBLE });
      }
    }
    for (var ndx = -9; ndx <= 9; ndx++) {
      for (var ndy = -16; ndy <= -10; ndy++) {
        b.setRec(cx + ndx, cy + ndy, { g: G_SHALLOW });
      }
    }
    for (var nwx = -9; nwx <= 9; nwx++) {
      if (nwx !== 0) b.setRec(cx + nwx, cy + 7, { ov: OV_WALL });
    }
    for (var nwy = -16; nwy <= 7; nwy++) {
      b.setRec(cx - 9, cy + nwy, { ov: OV_WALL });
      b.setRec(cx + 9, cy + nwy, { ov: OV_WALL });
    }
    b.carvePath([[-7, -8], [0, -8], [7, -8]], OV_ROAD_STONE);
    b.carvePath([[-7, -2], [-4, -4], [0, -4], [4, -4], [7, -2]], OV_ROAD_STONE);
    b.carvePath([[-7, 3], [0, 3], [7, 3]], OV_ROAD_STONE);
    b.carvePath([[0, -9], [0, 7]], OV_ROAD_STONE);
    b.carvePath([[-7, -2], [-7, 6]], OV_ROAD_STONE);
    b.carvePath([[7, -2], [7, 6]], OV_ROAD_STONE);
    for (var py = -1; py <= 1; py++) {
      for (var px = -1; px <= 1; px++) b.setRec(cx + px, cy + py, { g: G_COBBLE, ov: OV_ROAD_STONE });
    }
    for (var psy = 10; psy <= 16; psy++) b.setRec(cx, cy - psy, { ov: OV_PIER });
    for (var pwx = -1; pwx <= 1; pwx++) b.setRec(cx + pwx, cy - 16, { ov: OV_PIER });
    b.placeShop('rusty_anchor_tavern', -4, 1, DOOR_S, BLD_ROOF_SLATE, lm[2], 'north_driftwood_hall');
    b.placeShop('saltwave_shack', -3, -2, DOOR_S, BLD_ROOF_RED, '避風暖湯灶房', 'ncb_lm_warm_soup_hall');
    b.placeShop('bal_forge', 4, 1, DOOR_S, BLD_ROOF_SLATE, lm[0], 'forge_shop');
    b.placeShop('herb_hall', -3, 5, DOOR_N, BLD_ROOF_RED, lm[1], 'north_turf_hut');
    b.placeShop('gale_carriage', 4, 5, DOOR_N, BLD_ROOF_SLATE, lm[3], 'keep_stone_hall');
    b.placeShop('tally_house', -2, -5, DOOR_S, BLD_ROOF_SLATE, '港務記籌寮屋', 'coast_fish_shed');
    b.placeShop('lighthouse', -6, -6, DOOR_S, BLD_TOWER, '長明燈塔', null);
    b.placeShop('watchtower', 6, -6, DOOR_S, BLD_TOWER, '東北烽火望樓', null);
    b.shopCoords.set('plaza', [cx + 0.5, cy + 0.5]);
    b.shopCoords.set('north_gate', [cx + 0.5, cy - 5.5]);
    b.shopCoords.set('south_gate', [cx + 0.5, cy + 6.5]);
    b.shopCoords.set('dock', [cx + 0.5, cy - 8.5]);
    b.shopCoords.set('smithy_st', [cx + 6.5, cy + 2.5]);
    b.shopCoords.set('tavern_st', [cx - 5.5, cy + 2.5]);
    b.shopCoords.set('beacon_foot_ln', [cx - 5.5, cy - 2.5]);
    b.shopCoords.set('driftwood_ln', [cx + 5.5, cy - 2.5]);
    b.decorProps.push({ key: 'lighthouse_tower', tx: cx - 5.5, ty: cy - 6.0, sizeTiles: 2.15, rot: 0, doorTx: cx - 6, doorTy: cy - 6 });
    b.decorProps.push({ key: 'north_watch_tower', tx: cx + 6.5, ty: cy - 6.0, sizeTiles: 1.65, rot: 0, doorTx: cx + 6, doorTy: cy - 6 });
    b.placeDecor(-3.2, -6.5, 'boat_drydock', 1.28, 0.10);
    b.placeDecor(3.2, -6.4, 'fish_rack_yard', 1.24, -0.06);
    b.placeDecor(2.0, -8.8, 'harbor_crane_crates', 1.22, -0.35);
    b.placeDecor(-2.0, -8.8, 'barrels_crates', 0.92, 0.14);
    b.placeDecor(2.2, -1.6, 'well_stone', 0.92, 0);
    // 北岬石堡廣場避風海味與暖爐攤棚（保持中央石道與各鋪門前暢通）
    b.placeDecor(2.4, 1.5, 'strait_canopy_stall', 1.20, 0.04);
    b.placeDecor(3.7, -1.6, 'strait_canopy_stall', 1.16, -0.05);
    b.placeDecor(-2.0, 1.6, 'barrels_crates', 0.88, -0.08);
    // 36 EXCLUSIVE North Cape Beacon basalt/turf highland roofs (exceeds 22 houses -> 0 duplicates!)
    var ncbPool = [
      'north_basalt_croft', 'north_turf_hut', 'north_driftwood_hall', 'town_stone_slab_cottage',
      'ncb_basalt_slab_croft', 'ncb_nordic_turf_long', 'ncb_rounded_blackhouse', 'ncb_storm_flagstone_l',
      'ncb_turf_stone_split', 'ncb_beacon_keeper_keep', 'ncb_boulder_ridge_hut', 'ncb_driftwood_rib_hall',
      'ncb_double_blackhouse', 'ncb_lichen_slate_hip', 'ncb_turf_l_croft', 'ncb_round_stone_broch',
      'ncb_u_windbreak_yard', 'ncb_peat_smokehouse', 'ncb_cliff_step_slab', 'ncb_heather_ridge_t',
      'ncb_b_turf_oval_croft', 'ncb_b_basalt_cross_keep', 'ncb_b_weighted_drift_shed', 'ncb_b_stone_porch_bunker',
      'ncb_b_twin_turf_long', 'ncb_b_hex_cairn_tower', 'ncb_b_lichen_t_croft', 'ncb_b_heather_boulder_hip',
      'ncb_b_courtyard_fort_o', 'ncb_b_stepped_sod_l', 'ncb_b_iron_strap_barracks', 'ncb_b_rounded_granite_hall',
      'ncb_b_turf_u_shelter', 'ncb_b_split_slate_bunker', 'ncb_b_whalebone_drift_hut', 'ncb_b_brazier_parapet_hall',
    ];
    b.placeHouses(-8, 8, -7, 6, Math.max(1, town.roof_count || 39), ncbPool, function () { return BLD_ROOF_SLATE; }, function (dx, dy) {
      if (Math.abs(dx) <= 1 && Math.abs(dy) <= 1) return false;
      if (dy <= -5 && Math.abs(dx) <= 4) return false;
      return Math.abs(dx) <= 8 && dy >= -7 && dy <= 6;
    });
    // Compacted South Leeward Suburb OUTSIDE South Stone Wall (15 outer houses after 16-house inner-fort infill)
    for (var ndy2 = 8; ndy2 <= 16; ndy2++) {
      for (var ndx2 = -11; ndx2 <= 11; ndx2++) {
        if (!b.tmap.get((cx + ndx2) + ',' + (cy + ndy2))) {
          b.setRec(cx + ndx2, cy + ndy2, { g: G_GRASS });
        }
      }
    }
    b.carvePath([[0, 7], [0, 15]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[-9, 12], [0, 12], [9, 12]], OV_ROAD_STONE, G_GRASS);
    b.carvePath([[-5, 15], [0, 15], [5, 15]], OV_ROAD_DIRT, G_GRASS);
    [-5, 5].forEach(function (nxLane) {
      b.carvePath([[nxLane, 12], [nxLane, 15]], OV_ROAD_DIRT, G_GRASS);
    });
    b.placeDecor(7.6, 13.8, 'barrels_crates', 0.90, 0.10);
    b.placeDecor(-7.6, 13.8, 'well_stone', 0.88, 0);
    // Keep North Cape Beacon South Gate throat open (dy = 8..10 at |dx| <= 1) so no cottage crowds the gatehouse
    b.placeHouses(-10, 10, 10, 16, Math.max(0, town.outer_roof_count || 15), ncbPool, function () { return BLD_ROOF_SLATE; }, function (dx, dy) {
      if (Math.abs(dx) <= 1 && dy <= 10) return false;
      return dy >= 10 && dy <= 16 && Math.abs(dx) <= 10;
    }, true);
    return b.finalize(18);
  }

  // 6. 29 座鄉野聚落全數去方格化 — 依 5 大地域原型與各村種子長出獨有有機骨架與屋舍風格
  function buildRuralVillageBlueprint(town) {
    var b = createRegionalBlueprintCtx(town, 9, 9);
    var cx = b.cx, cy = b.cy;
    var tName = town.name || '';
    var ruralKind = 'farmstead';
    if (town.has_port || /[灣塢濱]/.test(tName)) ruralKind = 'wharf';
    else if (town.walled || /[堡寨哨崖石]/.test(tName)) ruralKind = 'keep';
    else if (/[林松炭橡煤]/.test(tName)) ruralKind = 'woodland';
    else if (/[橋溪河泉谷集]/.test(tName)) ruralKind = 'market';
    else ruralKind = 'farmstead';

    var flipX = (town.cell_id % 2 === 0) ? 1 : -1;
    var flipY = (town.cell_id % 3 === 0) ? 1 : -1;
    var rpdx0 = town.coast_dir === 'east' ? 1 : (town.coast_dir === 'west' ? -1 : 0);
    var rpdy0 = town.coast_dir === 'south' ? 1 : (town.coast_dir === 'north' ? -1 : 0);
    var hasNearSea = false;
    if (ruralKind === 'wharf' && (rpdx0 !== 0 || rpdy0 !== 0)) {
      for (var cs = 4; cs <= 14; cs++) {
        var sc0 = sampleTerrainAtTile(cx + rpdx0 * cs, cy + rpdy0 * cs).cls;
        if (sc0 === LUT_SHALLOW_SEA || sc0 === LUT_DEEP_SEA) { hasNearSea = true; break; }
      }
    }
    var baseG = ((ruralKind === 'wharf' && hasNearSea) || sampleTerrainAtTile(cx, cy).cls === LUT_SAND) ? G_SAND : G_GRASS;
    var isForestSite = (ruralKind === 'woodland') || (sampleLutBiomeWeights(cx, cy).forestW >= 0.28);
    var pool = ['farm_thatch_a', 'farm_thatch_b', 'farm_timber_barn', 'house_wood_a', 'rural_thatch_dormer', 'rural_stone_barn', 'town_hip_amber', 'town_terracotta_lean'];
    // Exact 1-to-1 residential roof count (ZERO unenterable background houses!)
    var maxH = Math.max(1, town.roof_count || 1);
    var hasWorkshop = (town.roof_count || 0) >= 8;
    var clearRx = (isForestSite && ruralKind !== 'keep' && ruralKind !== 'wharf') ? (maxH >= 8 ? 7.6 : 6.6) : (maxH >= 8 ? 8.8 : 7.8);
    var clearRy = (isForestSite && ruralKind !== 'keep' && ruralKind !== 'wharf') ? (maxH >= 8 ? 7.2 : 6.2) : (maxH >= 8 ? 8.2 : 7.2);

    for (var dy = -9; dy <= 9; dy++) {
      for (var dx = -9; dx <= 9; dx++) {
        var nr = Math.hypot(dx / clearRx, dy / clearRy) + (smoothNoise(cx + dx, cy + dy, 4.5, town.cell_id + 13) - 0.5) * 0.28;
        if (nr <= 1.0) b.setRec(cx + dx, cy + dy, { g: baseG });
      }
    }

    var keepR = maxH <= 5 ? 5 : 6;
    if (ruralKind === 'wharf') {
      var pdx = rpdx0, pdy = rpdy0;
      if (pdx !== 0) {
        b.carvePath([[0, -6], [-pdx, -2], [0, 2], [-pdx, 6]], OV_ROAD_DIRT);
        b.carvePath([[-pdx * 5, 0], [0, 0], [pdx * 4, 0]], OV_ROAD_DIRT);
      } else {
        b.carvePath([[-6, 0], [-2, -pdy], [2, 0], [6, -pdy]], OV_ROAD_DIRT);
        b.carvePath([[0, -pdy * 5], [0, 0], [0, pdy * 4]], OV_ROAD_DIRT);
      }
      if (hasNearSea) {
        for (var ps = 4; ps <= 11; ps++) b.setRec(cx + pdx * ps, cy + pdy * ps, { ov: OV_PIER });
        for (var pt2 = -1; pt2 <= 1; pt2++) b.setRec(cx + pdx * 11 + pdy * pt2, cy + pdy * 11 + pdx * pt2, { ov: OV_PIER });
        b.placeDecor(2.4 * flipX, 1.8 * flipY, 'fish_rack_yard', 1.30, 0.08 * flipX);
        b.placeDecor(-2.8 * flipX, 2.8 * flipY, 'boat_drydock', 1.25, -0.10 * flipX);
      } else {
        // Inland boatyard & coastal-supply hamlet (ZERO artificial isolated grass-lawn swimming-pool pond!)
        var bDirX = pdx !== 0 ? pdx : (pdy === 0 ? flipX : 0);
        var bDirY = pdy !== 0 ? pdy : 0;
        b.placeDecor(bDirX * 3.8 + (bDirX === 0 ? 1.8 * flipX : 0), bDirY * 3.8 + (bDirY === 0 ? 1.8 * flipY : 0), 'boat_drydock', 1.30, bDirX !== 0 ? 0.06 * flipY : 1.52);
        b.placeDecor(bDirX * 2.4 - (bDirX === 0 ? 2.1 * flipX : 0), bDirY * 2.4 - (bDirY === 0 ? 2.0 * flipY : 0), 'strait_canopy_stall', 1.22, 0.04 * flipX);
        b.placeDecor(2.4 * flipX, -2.0 * flipY, 'fish_rack_yard', 1.26, 0.08 * flipX);
        b.placeDecor(-2.4 * flipX, 2.2 * flipY, 'barrels_crates', 0.92, -0.10 * flipX);
      }
      pool = ['coast_net_house', 'coast_stilt_hut', 'coast_blue_tile', 'coast_fish_shed', 'house_wood_a'];
    } else if (ruralKind === 'woodland') {
      for (var wfy = -13; wfy <= 13; wfy++) {
        for (var wfx = -13; wfx <= 13; wfx++) {
          var wfd = Math.hypot(wfx / 6.6, wfy / 6.2) + (smoothNoise(cx + wfx, cy + wfy, 4.2, town.cell_id + 5) - 0.5) * 0.34;
          if (wfd > 1.0 && Math.abs(wfx) > 2 && Math.abs(wfy) > 2 && hash2(cx + wfx, cy + wfy, town.cell_id + 31) < 0.74) {
            b.setRec(cx + wfx, cy + wfy, { g: G_FOREST });
          }
        }
      }
      b.carvePath([[-6 * flipX, -2 * flipY], [-2 * flipX, 0], [0, 0], [3 * flipX, 1 * flipY], [6 * flipX, -1 * flipY]], OV_ROAD_DIRT);
      b.carvePath([[0, -5 * flipY], [0, 0], [1 * flipX, 5 * flipY]], OV_ROAD_DIRT);
      // Place campfire wagon yard & supply crates together in open clearing beside crossroads (never displacing cottages!)
      b.placeDecor(2.4 * flipX, -2.5 * flipY, 'campfire_wagon_yard', 1.40, 0.06 * flipX);
      b.placeDecor(3.7 * flipX, -2.7 * flipY, 'barrels_crates', 0.90, 0.12 * flipX);
      pool = ['pine_log_cabin', 'pine_lodge_long', 'pine_charcoal_hut', 'pine_horse_stable', 'house_wood_b'];
    } else if (ruralKind === 'keep') {
      // Compact 45-degree symmetric stone keep with >=1.5-tile roof clearance from every perimeter wall (ZERO roof-wall clipping!)
      var kr = keepR;
      var kc = kr === 5 ? 2 : 3;
      var kIn = kr - 1;
      var kMan = kr === 5 ? 6 : 8;
      for (var kdy = -kIn; kdy <= kIn; kdy++) {
        for (var kdx = -kIn; kdx <= kIn; kdx++) {
          if (Math.abs(kdx) + Math.abs(kdy) <= kMan) b.setRec(cx + kdx, cy + kdy, { g: G_COBBLE });
        }
      }
      b.carvePath([[-kr, -kc], [-kc, -kr], [kc, -kr], [kr, -kc], [kr, kc], [kc, kr], [-kc, kr], [-kr, kc], [-kr, -kc]], OV_WALL);
      b.setRec(cx, cy + kr, { clearOv: OV_WALL, g: G_COBBLE, ov: OV_ROAD_STONE });
      b.carvePath([[0, kr + 1], [0, 0], [-(kr - 3) * flipX, -1], [(kr - 3) * flipX, -1]], OV_ROAD_STONE);
      for (var kpy = -1; kpy <= 1; kpy++) {
        for (var kpx = -1; kpx <= 1; kpx++) {
          if (Math.abs(kpx) + Math.abs(kpy) <= 1) b.setRec(cx + kpx, cy + kpy, { g: G_COBBLE, ov: OV_ROAD_STONE });
        }
      }
      if (hasWorkshop) {
        b.placeShop('workshop', -2 * flipX, -2, DOOR_S, BLD_ROOF_RED, tName + '百工農具集坊', 'keep_stone_hall');
      }
      b.placeDecor((kr - 2.3) * flipX, -(kr - 2.3), 'north_watch_tower', 1.38, 0);
      b.placeDecor(-(kr - 2.4) * flipX, (kr - 2.5), 'well_stone', 0.90, 0);
      b.placeDecor((kr - 2.4) * flipX, (kr - 2.5), 'barrels_crates', 0.88, -0.10 * flipX);
      pool = ['keep_barracks', 'north_basalt_croft', 'keep_stone_hall', 'house_slate_b'];
    } else if (ruralKind === 'market') {
      // Rural / forest market hamlet: organic packed-earth trails & natural trampled crossroad clearing (never grey stone or rigid square slabs!)
      b.carvePath([[-7 * flipX, 2 * flipY], [-3 * flipX, 0], [0, 0], [4 * flipX, -1 * flipY], [7 * flipX, -3 * flipY]], OV_ROAD_DIRT);
      b.carvePath([[0, 0], [1 * flipX, 3 * flipY], [3 * flipX, 6 * flipY]], OV_ROAD_DIRT);
      b.carvePath([[0, 0], [-1 * flipX, -4 * flipY], [-3 * flipX, -6 * flipY]], OV_ROAD_DIRT);
      for (var mpy = -1; mpy <= 1; mpy++) {
        for (var mpx = -1; mpx <= 1; mpx++) {
          if (Math.abs(mpx) + Math.abs(mpy) <= 1) b.setRec(cx + mpx, cy + mpy, { g: G_GRASS, ov: OV_ROAD_DIRT });
        }
      }
      if (hasWorkshop) {
        b.placeShop('workshop', -2 * flipX, -2 * flipY, flipY > 0 ? DOOR_S : DOOR_N, BLD_ROOF_RED, tName + '百工農具集坊', 'market_hall');
      }
      b.placeDecor(2.2 * flipX, -2.0 * flipY, 'strait_canopy_stall', 1.32, 0.05);
      if (isForestSite) {
        b.placeDecor(-2.0 * flipX, 1.9 * flipY, 'well_stone', 0.96, 0);
        b.placeDecor(3.5 * flipX, -2.5 * flipY, 'barrels_crates', 0.90, -0.08 * flipX);
        pool = ['pine_log_cabin', 'house_wood_a', 'house_wood_b', 'farm_thatch_a', 'farm_timber_barn'];
      } else {
        b.placeDecor(-2.2 * flipX, 2.0 * flipY, 'well_plaza_fountain', 1.06, 0);
        pool = ['farm_thatch_a', 'farm_thatch_b', 'wgh_villa_warm', 'house_terra_a', 'house_wood_a'];
      }
    } else {
      b.carvePath([[-6 * flipX, 1 * flipY], [-2 * flipX, 0], [1 * flipX, -1 * flipY], [6 * flipX, -2 * flipY]], OV_ROAD_DIRT);
      b.carvePath([[0, 0], [0, 5 * flipY]], OV_ROAD_DIRT);
      for (var fpy = -1; fpy <= 1; fpy++) {
        for (var fpx = -1; fpx <= 1; fpx++) {
          if (Math.abs(fpx) + Math.abs(fpy) <= 1) b.setRec(cx + fpx, cy + fpy, { g: G_GRASS, ov: OV_ROAD_DIRT });
        }
      }
      var pBaseX = flipX > 0 ? 4 : -9;
      var pBaseY = flipY > 0 ? 1 : -5;
      for (var pfy = 0; pfy < 5; pfy++) {
        for (var pfx = 0; pfx < 6; pfx++) {
          var ptx = cx + pBaseX + pfx, pty = cy + pBaseY + pfy;
          var pex = b.tmap.get(ptx + ',' + pty);
          if (pex && (pex.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL))) continue;
          var pBorder = pfx === 0 || pfy === 0 || pfx === 5 || pfy === 4;
          var pGate = (flipX > 0 ? pfx === 0 : pfx === 5) && pfy === 2;
          b.setRec(ptx, pty, pBorder ? { g: G_GRASS, ov: pGate ? 0 : OV_FENCE } : { g: G_FARMLAND });
        }
      }
      b.placeDecor(2.4 * flipX, -3.2 * flipY, 'farm_windmill_silo', 1.55, 0.20 * flipX);
      pool = ['farm_thatch_a', 'farm_thatch_b', 'farm_timber_barn', 'house_wood_a'];
    }

    var placedInCore = b.placeHouses(-7, 7, -7, 7, maxH, pool, null, function (dx, dy) {
      if (ruralKind === 'keep') {
        var safeR = keepR - 2;
        var safeMan = keepR === 5 ? 5 : 6;
        return Math.abs(dx) <= safeR && Math.abs(dy) <= safeR && (Math.abs(dx) + Math.abs(dy)) <= safeMan && !(Math.abs(dx) <= 1 && Math.abs(dy) <= 1);
      }
      var maxRad = maxH >= 8 ? 7.4 : 6.4;
      return Math.hypot(dx, dy) >= 2.0 && Math.hypot(dx, dy) <= maxRad;
    });
    // For stone keeps (e.g. 青苔溪集 11 hh, 雷原石寨 7 hh, 風語橋哨 7 hh) whose household count exceeds inner-wall capacity,
    // extend a natural South-Gate village lane outside the stone ramparts so 100% of households get 1-to-1 real houses with ZERO wall clipping!
    if (ruralKind === 'keep' && placedInCore < maxH) {
      var remainKeep = maxH - placedInCore;
      for (var oy = keepR + 1; oy <= keepR + 8; oy++) {
        for (var ox = -6; ox <= 6; ox++) {
          if (!b.tmap.get((cx + ox) + ',' + (cy + oy))) {
            b.setRec(cx + ox, cy + oy, { g: G_GRASS });
          }
        }
      }
      b.carvePath([[0, keepR + 1], [0, keepR + 7]], OV_ROAD_DIRT, G_GRASS);
      b.carvePath([[-5, keepR + 3], [5, keepR + 3]], OV_ROAD_DIRT, G_GRASS);
      b.carvePath([[-4, keepR + 6], [4, keepR + 6]], OV_ROAD_DIRT, G_GRASS);
      var keepOuterPool = ['farm_thatch_a', 'farm_thatch_b', 'house_wood_a', 'rural_stone_barn', 'north_basalt_croft'];
      b.placeHouses(-5, 5, keepR + 2, keepR + 7, remainKeep, keepOuterPool, null, function (dx, dy) {
        return dy >= keepR + 2 && dy <= keepR + 7 && Math.abs(dx) <= 5;
      });
    } else if (placedInCore < maxH) {
      // Fallback outer village trail ring if a dense hamlet (9-11 hh) still needs 1-2 extra cottages
      var remainRural = maxH - placedInCore;
      b.carvePath([[-7, 0], [7, 0]], OV_ROAD_DIRT, baseG);
      b.carvePath([[0, -7], [0, 7]], OV_ROAD_DIRT, baseG);
      b.placeHouses(-8, 8, -8, 8, remainRural, pool, null, function (dx, dy) {
        var rCls = sampleTerrainAtTile(cx + dx, cy + dy).cls;
        return rCls !== LUT_SHALLOW_SEA && rCls !== LUT_DEEP_SEA && Math.hypot(dx, dy) >= 2.0 && Math.hypot(dx, dy) <= 8.2;
      });
    }
    return b.finalize(ruralKind === 'woodland' || ruralKind === 'keep' ? 16 : 12, isForestSite && ruralKind !== 'keep' && ruralKind !== 'wharf');
  }

  function buildTownBlueprint(town) {
    if (town.slug === 'white_gull_harbor') return buildWhiteGullHarborBlueprint(town);
    if (town.slug === 'gull_tail_port') return buildGullTailPortBlueprint(town);
    if (town.slug === 'west_strait_ferry') return buildWestStraitFerryBlueprint(town);
    if (town.slug === 'greypine_post') return buildGreypinePostBlueprint(town);
    if (town.slug === 'north_cape_beacon') return buildNorthCapeBeaconBlueprint(town);
    return buildRuralVillageBlueprint(town);
  }

  function findNearbyTowns(tx, ty) {
    var bx = Math.floor(tx / 1024), by = Math.floor(ty / 1024), out = [];
    for (var dy = -1; dy <= 1; dy++) {
      for (var dx = -1; dx <= 1; dx++) {
        var arr = shared.townSpatial.get((bx + dx) + ',' + (by + dy));
        if (arr) for (var i = 0; i < arr.length; i++) out.push(arr[i]);
      }
    }
    return out;
  }

  function getChunk(cx, cy) {
    var key = cx + ',' + cy;
    var cached = shared.chunkCache.get(key);
    if (cached) {
      shared.chunkCache.delete(key);
      shared.chunkCache.set(key, cached);
      return cached;
    }

    var baseTx = cx * CHUNK_SIZE, baseTy = cy * CHUNK_SIZE;
    var ground = new Uint8Array(CHUNK_SIZE * CHUNK_SIZE);
    var overlay = new Uint8Array(CHUNK_SIZE * CHUNK_SIZE);
    var building = new Uint8Array(CHUNK_SIZE * CHUNK_SIZE);
    var doors = new Uint8Array(CHUNK_SIZE * CHUNK_SIZE);
    doors.fill(DOOR_NONE);
    var cellIds = new Uint8Array(CHUNK_SIZE * CHUNK_SIZE);

    var nearTowns = findNearbyTowns(baseTx + 16, baseTy + 16);
    var activeBps = [];
    for (var ti = 0; ti < nearTowns.length; ti++) {
      var t = nearTowns[ti];
      var bp = shared.townBlueprints.get(t.slug);
      if (!bp && Math.abs(t.tile[0] - (baseTx + 16)) < 70 && Math.abs(t.tile[1] - (baseTy + 16)) < 70) {
        bp = buildTownBlueprint(t);
        shared.townBlueprints.set(t.slug, bp);
      }
      if (bp && bp.maxTx >= baseTx && bp.minTx < baseTx + CHUNK_SIZE && bp.maxTy >= baseTy && bp.minTy < baseTy + CHUNK_SIZE) {
        activeBps.push(bp);
      }
    }

    var rbx = Math.floor((baseTx + 16) / 128), rby = Math.floor((baseTy + 16) / 128);
    var roadSegs = [], passSegs = [], riverSegs = [];
    for (var rdy = -1; rdy <= 1; rdy++) {
      for (var rdx = -1; rdx <= 1; rdx++) {
        var bk = (rbx + rdx) + ',' + (rby + rdy);
        var rs = shared.roadBuckets.get(bk);
        if (rs) for (var a = 0; a < rs.length; a++) roadSegs.push(rs[a]);
        var ps = shared.passBuckets.get(bk);
        if (ps) for (var pi3 = 0; pi3 < ps.length; pi3++) passSegs.push(ps[pi3]);
        var rvs = shared.riverBuckets.get(bk);
        if (rvs) for (var b = 0; b < rvs.length; b++) riverSegs.push(rvs[b]);
      }
    }
    var chunkProps = shared.propBuckets.size > 0
      ? queryPropsInRect(baseTx - 6, baseTy - 6, baseTx + CHUNK_SIZE + 6, baseTy + CHUNK_SIZE + 6)
      : [];

    for (var ly = 0; ly < CHUNK_SIZE; ly++) {
      var ty = baseTy + ly;
      for (var lx = 0; lx < CHUNK_SIZE; lx++) {
        var tx = baseTx + lx;
        var idx = ly * CHUNK_SIZE + lx;
        var lut = sampleTerrainAtTile(tx, ty);
        cellIds[idx] = lut.cellIdx;
        var g = G_GRASS, ov = 0, bld = BLD_NONE, door = DOOR_NONE;

        // Smooth bilinear coastline + continuous biome density (ZERO 375m L-shaped LUT staircases on sea/beach/forest/mountains!)
        var bw = sampleLutBiomeWeights(tx, ty);
        var coastWave = (smoothNoise(tx, ty, 42, 173) - 0.5) * 0.22 + (smoothNoise(tx, ty, 15, 211) - 0.5) * 0.08;
        if (bw.waterW + coastWave > 0.50) {
          g = (bw.deepSeaW + coastWave * 0.55 > 0.48) ? G_SEA : G_SHALLOW;
        } else if (lut.cls === LUT_RIVER) {
          g = G_GRASS; ov |= OV_RIVER;
        } else {
          var mNoise = (smoothNoise(tx, ty, 11, 71) - 0.5) * 0.44 + (smoothNoise(tx, ty, 4.8, 72) - 0.5) * 0.22;
          var fNoise = smoothNoise(tx, ty, 11, 83) * 0.44 + smoothNoise(tx, ty, 4.8, 91) * 0.28;
          var rockScore = bw.mtnW + mNoise;
          var forestScore = bw.forestW * 0.68 + fNoise;
          var landFrac = Math.max(0.25, 1.0 - bw.waterW);
          var sandScore = (bw.sandW / landFrac) + coastWave * 0.55;
          if (rockScore > 0.54) g = G_MOUNTAIN;
          else if (rockScore > 0.40) g = G_CLIFF;
          else if (sandScore > 0.48) g = G_SAND;
          else if (forestScore > 0.55) g = G_FOREST;
          else g = G_GRASS;
        }

        if (g !== G_SEA && g !== G_SHALLOW && riverSegs.length) {
          for (var ri = 0; ri < riverSegs.length; ri++) {
            var rv = riverSegs[ri];
            var rw = rv.meta.width_tiles || 3;
            var rDistSq = distSegSq(tx + 0.5, ty + 0.5, rv.ax, rv.ay, rv.bx, rv.by);
            if (rDistSq <= rw * rw) {
              ov |= OV_RIVER;
              if (g === G_FOREST || g === G_CLIFF || g === G_MOUNTAIN) g = G_GRASS;
              break;
            } else if (g === G_SAND) {
              // Natural fertile riparian grass verge nourished along coastal riverbanks
              var bankR = rw + 2.2 + (smoothNoise(tx, ty, 6.5, 513) - 0.5) * 2.6;
              if (rDistSq <= bankR * bankR) g = G_GRASS;
            }
          }
        }
        if ((g === G_CLIFF || g === G_MOUNTAIN) && chunkProps.length > 0) {
          for (var cpi = 0; cpi < chunkProps.length; cpi++) {
            var cp = chunkProps[cpi];
            var pdx = (tx + 0.5) - cp.tx, pdy = (ty + 0.5) - cp.ty;
            var pDistSq = pdx * pdx + pdy * pdy;
            // Carve organic walkable pass clearing around persistent mountain landmarks (stone pillars, milestones, steles)
            if (pDistSq <= 8.5 + smoothNoise(tx, ty, 4.2, 811) * 3.2) {
              g = G_GRASS;
              break;
            }
          }
        }
        if (g !== G_SEA && g !== G_SHALLOW && passSegs.length) {
          // Real mountain passes & timber river bridges along island corridors (ZERO painted dirt highways on meadows!)
          for (var psi = 0; psi < passSegs.length; psi++) {
            var pseg = passSegs[psi];
            var pSq = distSegSq(tx + 0.5, ty + 0.5, pseg.ax, pseg.ay, pseg.bx, pseg.by);
            if ((ov & OV_RIVER) && pSq <= 1.25) {
              ov |= OV_BRIDGE;
              break;
            }
            if ((g === G_MOUNTAIN || g === G_CLIFF) && pSq <= (4.0 + smoothNoise(tx, ty, 4.2, 811) * 2.2)) {
              g = G_GRASS;
              break;
            }
          }
        }
        if (g !== G_SEA && g !== G_SHALLOW && roadSegs.length) {
          for (var di = 0; di < roadSegs.length; di++) {
            var rd = roadSegs[di];
            var dSq = distSegSq(tx + 0.5, ty + 0.5, rd.ax, rd.ay, rd.bx, rd.by);
            if (dSq <= 0.65) {
              ov |= OV_ROAD_DIRT;
              if (g === G_FOREST || g === G_CLIFF || g === G_MOUNTAIN) g = G_GRASS;
              if (ov & OV_RIVER) ov |= OV_BRIDGE;
              break;
            } else if ((g === G_CLIFF || g === G_MOUNTAIN) && dSq <= (2.3 + smoothNoise(tx, ty, 4.2, 811) * 1.9)) {
              // Carve organic winding mountain-pass shoulder (~7.6–10.2m verge) so roadside pillars, boulders & cliffs frame the pass cleanly!
              g = G_GRASS;
            }
          }
        }

        if (activeBps.length) {
          var tk = tx + ',' + ty;
          for (var bi = 0; bi < activeBps.length; bi++) {
            var rec = activeBps[bi].tiles.get(tk);
            if (rec) {
              if (rec.g !== null) {
                // Keep outer highways clear of procedural town perimeter forest rings
                if (rec.g === G_FOREST && (ov & (OV_ROAD_DIRT | OV_ROAD_STONE | OV_RIVER))) {
                  g = G_GRASS;
                } else {
                  g = rec.g;
                }
                // Keep canalized city river strictly inside blueprint river tiles (no island-wide 8-tile river flooding houses!)
                if (!(rec.ov & OV_RIVER)) ov &= ~(OV_RIVER | OV_BRIDGE);
              } else if (g === G_FOREST || g === G_CLIFF) g = G_GRASS;
              if (rec.ov) ov = (ov & ~OV_ROAD_DIRT) | rec.ov;
              if (rec.bld !== BLD_NONE) {
                bld = rec.bld;
                door = rec.door !== undefined ? rec.door : DOOR_S;
              }
            }
          }
        }

        ground[idx] = g;
        overlay[idx] = ov;
        building[idx] = bld;
        doors[idx] = door;
      }
    }

    // Build procedural floating-point Tree Objects (chunk.trees) with real trunk collision & organic edge scatter!
    var trees = [];
    for (var tly = 0; tly < CHUNK_SIZE; tly++) {
      var tty = baseTy + tly;
      for (var tlx = 0; tlx < CHUNK_SIZE; tlx++) {
        var ttx = baseTx + tlx;
        var tidx = tly * CHUNK_SIZE + tlx;
        var tg = ground[tidx], tov = overlay[tidx], tbld = building[tidx];
        if (tbld !== BLD_NONE || (tov & (OV_RIVER | OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_PIER | OV_BRIDGE | OV_FENCE))) continue;
        var isForestTile = (tg === G_FOREST);
        var isEdgeScatter = false;
        if (!isForestTile && tg === G_GRASS) {
          var adjF =
            (tlx > 0 && ground[tidx - 1] === G_FOREST) ||
            (tlx + 1 < CHUNK_SIZE && ground[tidx + 1] === G_FOREST) ||
            (tly > 0 && ground[tidx - CHUNK_SIZE] === G_FOREST) ||
            (tly + 1 < CHUNK_SIZE && ground[tidx + CHUNK_SIZE] === G_FOREST);
          if (activeBps.length === 0) {
            // Feather forest borders naturally with sparse standalone meadow edge trees (kills 5m grid staircase!)
            if (adjF && hash2(ttx, tty, 829) < 0.24) isEdgeScatter = true;
          } else {
            // Forest settlements live AMONG the trees: feather clearing rims & scatter sparse shade trees in open yards
            var inForestTown = false;
            var clearFromCenter = true;
            for (var fbi = 0; fbi < activeBps.length; fbi++) {
              var fbp = activeBps[fbi];
              if (fbp.isForestTown) {
                inForestTown = true;
                if (Math.hypot(ttx - fbp.cx, tty - fbp.cy) < 2.4) clearFromCenter = false;
              }
            }
            if (adjF && hash2(ttx, tty, 829) < 0.24) {
              isEdgeScatter = true;
            } else if (inForestTown && clearFromCenter && hash2(ttx, tty, 887) < 0.14) {
              isEdgeScatter = true;
            }
            if (isEdgeScatter) {
              // Strict physical clearance inside settlements: never touch roads, buildings, doorsteps, or props!
              var blockedYard = false;
              for (var ny = -1; ny <= 1 && !blockedYard; ny++) {
                for (var nx = -1; nx <= 1; nx++) {
                  if (nx === 0 && ny === 0) continue;
                  var nlx = tlx + nx, nly = tly + ny;
                  if (nlx < 0 || nlx >= CHUNK_SIZE || nly < 0 || nly >= CHUNK_SIZE) continue;
                  var nidx = nly * CHUNK_SIZE + nlx;
                  if (building[nidx] !== BLD_NONE) { blockedYard = true; break; }
                  if ((nx === 0 || ny === 0) && (overlay[nidx] & (OV_ROAD_DIRT | OV_ROAD_STONE | OV_WALL | OV_FENCE | OV_RIVER | OV_PIER))) {
                    blockedYard = true; break;
                  }
                }
              }
              if (!blockedYard) {
                for (var cbi = 0; cbi < activeBps.length && !blockedYard; cbi++) {
                  var cbp = activeBps[cbi];
                  var dps = cbp.decorProps || [];
                  for (var dpi = 0; dpi < dps.length; dpi++) {
                    if (Math.hypot(ttx + 0.5 - dps[dpi].tx, tty + 0.5 - dps[dpi].ty) < 2.15) { blockedYard = true; break; }
                  }
                }
              }
              if (blockedYard) isEdgeScatter = false;
            }
          }
        } else if (!isForestTile && (tg === G_SAND || tg === G_COBBLE) && activeBps.length > 0) {
          // Sparse coastal olive/shade courtyard trees inside walled harbor town residential blocks (keeps clear of open harbor quay!)
          for (var bpi = 0; bpi < activeBps.length; bpi++) {
            var abp = activeBps[bpi];
            if (abp.slug === 'white_gull_harbor') {
              var wghT = shared.townBySlug.get('white_gull_harbor');
              if (wghT) {
                var wdx = ttx - wghT.tile[0], wdy = tty - wghT.tile[1];
                if (wdx >= -12 && wdx <= 8 && wdy >= -13 && wdy <= 14 && (Math.abs(wdx) > 2 || Math.abs(wdy) > 2)) {
                  if (hash2(ttx, tty, 913) < 0.10) isEdgeScatter = true;
                }
              }
            }
          }
        }
        if (!isForestTile && !isEdgeScatter) continue;

        var nF = (tly > 0 ? ground[tidx - CHUNK_SIZE] === G_FOREST : true);
        var sF = (tly + 1 < CHUNK_SIZE ? ground[tidx + CHUNK_SIZE] === G_FOREST : true);
        var wF = (tlx > 0 ? ground[tidx - 1] === G_FOREST : true);
        var eF = (tlx + 1 < CHUNK_SIZE ? ground[tidx + 1] === G_FOREST : true);
        var isIso = isEdgeScatter || (!nF && !sF && !wF && !eF);
        var count = isIso ? 1 : ((nF && sF && wF && eF) ? 2 : 1);

        for (var ci = 0; ci < count; ci++) {
          var jx = isIso ? ((hash2(ttx, tty, 701) - 0.5) * (isEdgeScatter ? 0.45 : 0.12)) : ((hash2(ttx * 3 + ci, tty * 5 + 1, 701) - 0.5) * 0.52);
          var jy = isIso ? ((hash2(ttx, tty, 709) - 0.5) * (isEdgeScatter ? 0.45 : 0.12)) : ((hash2(ttx * 5 + 2, tty * 3 + ci, 709) - 0.5) * 0.52);
          var ptx = ttx + 0.5 + jx, pty = tty + 0.5 + jy;
          // Keep tree trunks strictly clear of roads & persistent landmarks (e.g. stone pillars)
          var tooCloseRoad = false;
          for (var dri = 0; dri < roadSegs.length; dri++) {
            var rds = roadSegs[dri];
            if (distSegSq(ptx, pty, rds.ax, rds.ay, rds.bx, rds.by) < 0.95) { tooCloseRoad = true; break; }
          }
          if (tooCloseRoad) continue;
          var hKind = hash2(ttx * 5 + ci * 13, tty * 7 + 3, 733);
          var spIdx = isIso ? (hKind < 0.52 ? 0 : (hKind < 0.85 ? 2 : 1)) : (hKind < 0.34 ? 0 : (hKind < 0.60 ? 1 : (hKind < 0.82 ? 2 : 3)));
          var spMeta = TREE_SPECIES[spIdx] || TREE_SPECIES[0];
          var crownM = isIso
            ? (4.6 + hash2(ttx, tty, 719) * 1.1)
            : (ci === 0 ? (5.6 + hash2(ttx, tty, 719) * 1.35) : (4.2 + hash2(ttx + 9, tty + 4, 727) * 1.1));
          trees.push({
            id: 'tree:' + ttx + ':' + tty + ':' + ci,
            kind: 'tree',
            kindLabel: spMeta.kindLabel,
            label: spMeta.label,
            desc: spMeta.desc,
            tx: ptx,
            ty: pty,
            crown_m: crownM,
            collide_m: spMeta.collide_m,
            spIdx: spIdx,
            sway: (hash2(ttx * 11 + ci, tty * 17, 743) - 0.5) * 0.26,
          });
        }
      }
    }
    if (trees.length > 1) trees.sort(function (a, b) { return a.ty - b.ty; });

    // Build 3-tier procedural floating-point Mountain Peaks & Foothill Boulder Objects (chunk.rocks — Approach A!)
    //  Tier 3: Colossal Alpine Peaks (35m–55m = 7–11 tiles wide!) on 5×5 macro-lattice deep inside mountain massifs
    //  Tier 2: Foothill Crags & Cliff Spurs (15m–25m = 3–5 tiles wide!) framing mountain skirts & pass walls
    //  Tier 1: Mossy Pass-Shoulder Boulders (2.5m–4.3m) with circular collision & click-to-inspect!
    var rocks = [];
    for (var rly = 0; rly < CHUNK_SIZE; rly++) {
      var rty = baseTy + rly;
      for (var rlx = 0; rlx < CHUNK_SIZE; rlx++) {
        var rtx = baseTx + rlx;
        var ridx = rly * CHUNK_SIZE + rlx;
        var rg = ground[ridx], rov = overlay[ridx], rbld = building[ridx];
        if (rbld !== BLD_NONE || (rov & (OV_RIVER | OV_ROAD_STONE | OV_ROAD_DIRT | OV_WALL | OV_PIER | OV_BRIDGE))) continue;

        var isRockTile = (rg === G_MOUNTAIN || rg === G_CLIFF);
        if (isRockTile) {
          var adjGrassR =
            (rlx > 0 && ground[ridx - 1] !== G_MOUNTAIN && ground[ridx - 1] !== G_CLIFF) ||
            (rlx + 1 < CHUNK_SIZE && ground[ridx + 1] !== G_MOUNTAIN && ground[ridx + 1] !== G_CLIFF) ||
            (rly > 0 && ground[ridx - CHUNK_SIZE] !== G_MOUNTAIN && ground[ridx - CHUNK_SIZE] !== G_CLIFF) ||
            (rly + 1 < CHUNK_SIZE && ground[ridx + CHUNK_SIZE] !== G_MOUNTAIN && ground[ridx + CHUNK_SIZE] !== G_CLIFF);

          // Check distance to nearest road/pass centerline (keeps giant peaks behind the pass wall, never covering the pass!)
          var minRdSq = 9999;
          for (var rdi = 0; rdi < roadSegs.length; rdi++) {
            var rds2 = roadSegs[rdi];
            var ds = distSegSq(rtx + 0.5, rty + 0.5, rds2.ax, rds2.ay, rds2.bx, rds2.by);
            if (ds < minRdSq) minRdSq = ds;
          }
          for (var pdi = 0; pdi < passSegs.length; pdi++) {
            var pds2 = passSegs[pdi];
            var dsp = distSegSq(rtx + 0.5, rty + 0.5, pds2.ax, pds2.ay, pds2.bx, pds2.by);
            if (dsp < minRdSq) minRdSq = dsp;
          }

          var locElev = sampleLutElev(rtx + 0.5, rty + 0.5);
          // Tier 3: Colossal Multi-Tile Alpine Peaks (32m–48m = 6.4–9.6 tiles wide!) strictly >= 5.3 tiles clear of roads so spires never poke onto the highway!
          var modX5 = ((rtx % 5) + 5) % 5, modY5 = ((rty % 5) + 5) % 5;
          var isMacroPeak = (!adjGrassR && minRdSq >= 28.0) &&
            ((modX5 === 0 && modY5 === 0) || (modX5 === 2 && modY5 === 3 && hash2(rtx, rty, 953) < 0.72));
          if (isMacroPeak) {
            var p3x = rtx + 0.5 + (hash2(rtx * 3 + 1, rty * 5 + 2, 911) - 0.5) * 1.8;
            var p3y = rty + 0.5 + (hash2(rtx * 5 + 3, rty * 3 + 7, 919) - 0.5) * 1.8;
            var hp3 = hash2(rtx * 7 + 3, rty * 11 + 5, 971);
            var spP3 = locElev > 0.62 ? (hp3 < 0.38 ? 0 : (hp3 < 0.72 ? 3 : (hp3 < 0.88 ? 1 : 2))) : Math.floor(hp3 * 4);
            var pm3 = PEAK_SPECIES[spP3] || PEAK_SPECIES[0];
            var sz3 = 32.0 + locElev * 10.0 + hash2(rtx, rty, 977) * 8.0; // 32m–50m (6.4–10 tiles wide!)
            rocks.push({
              id: 'peak3:' + rtx + ':' + rty,
              kind: 'peak',
              isPeak: true,
              tier: 3,
              kindLabel: pm3.kindLabel,
              label: pm3.label,
              desc: pm3.desc,
              tx: p3x,
              ty: p3y,
              size_m: sz3,
              collide_m: sz3 * 0.20,
              spIdx: spP3,
              sway: (hash2(rtx * 13, rty * 19, 983) - 0.5) * 0.08,
            });
          }

          // Tier 2: Foothill Crags & Cliff Spurs — compact pass-edge walls (10–15.5m, >=2.05 tiles clear of road) + denser interior crags (16–24m)!
          var modX3 = ((rtx % 3) + 3) % 3, modY3 = ((rty % 3) + 3) % 3;
          var isEdgeCrag = adjGrassR && minRdSq >= 4.2 && hash2(rtx, rty, 967) < 0.64;
          var isInnerCrag = !adjGrassR && minRdSq >= 6.8 && (
            (modX3 === 1 && modY3 === 1 && hash2(rtx, rty, 961) < 0.68) ||
            (modX3 === 0 && modY3 === 2 && hash2(rtx, rty, 963) < 0.56)
          );
          if (isEdgeCrag || isInnerCrag) {
            var p2x = rtx + 0.5 + (hash2(rtx * 5 + 1, rty * 7 + 3, 913) - 0.5) * 0.78;
            var p2y = rty + 0.5 + (hash2(rtx * 7 + 2, rty * 5 + 9, 921) - 0.5) * 0.78;
            var hp2 = hash2(rtx * 11 + 2, rty * 13 + 7, 973);
            var spP2 = isEdgeCrag ? (hp2 < 0.45 ? 2 : (hp2 < 0.80 ? 1 : 3)) : Math.floor(hp2 * 4);
            var pm2 = PEAK_SPECIES[spP2] || PEAK_SPECIES[2];
            var sz2 = isEdgeCrag
              ? (10.0 + hash2(rtx, rty, 979) * 5.5)  // 10m–15.5m (2.0–3.1 tiles; hugs pass shoulder without touching road!)
              : (16.0 + hash2(rtx, rty, 979) * 8.0); // 16m–24m (3.2–4.8 tiles; seamless transition into Tier 3 main peaks!)
            rocks.push({
              id: 'peak2:' + rtx + ':' + rty,
              kind: 'peak',
              isPeak: true,
              tier: 2,
              kindLabel: pm2.kindLabel,
              label: pm2.label,
              desc: pm2.desc,
              tx: p2x,
              ty: p2y,
              size_m: sz2,
              collide_m: sz2 * 0.16,
              spIdx: spP2,
              sway: (hash2(rtx * 17, rty * 23, 987) - 0.5) * 0.10,
            });
          }
        } else if (rg === G_GRASS && activeBps.length === 0) {
          // Tier 1: Organic mossy foothill boulders (2.5m–4.3m) scattered along mountain-pass verges & foothill transitions!
          var adjRock =
            (rlx > 0 && (ground[ridx - 1] === G_MOUNTAIN || ground[ridx - 1] === G_CLIFF)) ||
            (rlx + 1 < CHUNK_SIZE && (ground[ridx + 1] === G_MOUNTAIN || ground[ridx + 1] === G_CLIFF)) ||
            (rly > 0 && (ground[ridx - CHUNK_SIZE] === G_MOUNTAIN || ground[ridx - CHUNK_SIZE] === G_CLIFF)) ||
            (rly + 1 < CHUNK_SIZE && (ground[ridx + CHUNK_SIZE] === G_MOUNTAIN || ground[ridx + CHUNK_SIZE] === G_CLIFF));
          if (!adjRock || hash2(rtx, rty, 941) >= 0.44) continue;

          var bjx = (hash2(rtx, rty, 929) - 0.5) * 0.62;
          var bjy = (hash2(rtx, rty, 937) - 0.5) * 0.62;
          var btx = rtx + 0.5 + bjx, bty = rty + 0.5 + bjy;
          var tooCloseRdB = false;
          for (var rbi = 0; rbi < roadSegs.length; rbi++) {
            var rdsB = roadSegs[rbi];
            if (distSegSq(btx, bty, rdsB.ax, rdsB.ay, rdsB.bx, rdsB.by) < 1.05) { tooCloseRdB = true; break; }
          }
          if (tooCloseRdB) continue;
          var nearLandmark = false;
          if (shared.propBuckets.size > 0) {
            var lProps = queryPropsInRect(btx - 1.2, bty - 1.2, btx + 1.2, bty + 1.2);
            for (var lpi = 0; lpi < lProps.length; lpi++) {
              if (Math.hypot(btx - lProps[lpi].tx, bty - lProps[lpi].ty) < 0.95) { nearLandmark = true; break; }
            }
          }
          if (nearLandmark) continue;

          var spB = Math.floor(hash2(rtx * 5, rty * 7, 947) * 4);
          var bMeta = BOULDER_SPECIES[spB] || BOULDER_SPECIES[0];
          var bSz = 2.5 + hash2(rtx + 3, rty + 9, 991) * 1.8;
          rocks.push({
            id: 'boulder:' + rtx + ':' + rty,
            kind: 'boulder',
            isPeak: false,
            tier: 1,
            kindLabel: bMeta.kindLabel,
            label: bMeta.label,
            desc: bMeta.desc,
            tx: btx,
            ty: bty,
            size_m: bSz,
            collide_m: bMeta.collide_m * (bSz / 3.0),
            spIdx: spB,
            sway: (hash2(rtx * 17, rty * 23, 997) - 0.5) * 0.14,
          });
        }
      }
    }
    if (rocks.length > 1) rocks.sort(function (a, b) { return a.ty - b.ty; });

    var chunk = { cx: cx, cy: cy, ground: ground, overlay: overlay, building: building, doors: doors, cellIds: cellIds, trees: trees, rocks: rocks };
    shared.chunkCache.set(key, chunk);
    if (shared.chunkCache.size > 256) shared.chunkCache.delete(shared.chunkCache.keys().next().value);
    return chunk;
  }

  function sampleTileFull(tx, ty) {
    if (!shared.ready || tx < 0 || ty < 0 || tx >= shared.worldTiles || ty >= shared.worldTiles) {
      return { g: G_SEA, ov: 0, bld: BLD_NONE, door: DOOR_NONE, cellId: 255 };
    }
    var cx = Math.floor(tx / CHUNK_SIZE), cy = Math.floor(ty / CHUNK_SIZE);
    var ch = getChunk(cx, cy);
    var idx = (ty - cy * CHUNK_SIZE) * CHUNK_SIZE + (tx - cx * CHUNK_SIZE);
    var g = ch.ground[idx], ov = ch.overlay[idx], bld = ch.building[idx], door = ch.doors[idx];
    if (liveState.wildTiles.size > 0 && bld === BLD_NONE) {
      var wt = liveState.wildTiles.get(tx + ',' + ty);
      if (wt) {
        if (wt.g !== undefined && wt.g !== null && g !== G_SEA && g !== G_SHALLOW) g = wt.g;
        if (wt.ov) ov |= wt.ov;
      }
    }
    return { g: g, ov: ov, bld: bld, door: door, cellId: ch.cellIds[idx] };
  }

  function isSolidAtWorldPoint(wx, wy) {
    var tx = Math.floor(wx), ty = Math.floor(wy);
    var t = sampleTileFull(tx, ty);
    if (t.ov & (OV_BRIDGE | OV_PIER)) return false;
    if (t.g === G_SEA || t.g === G_SHALLOW || (t.ov & OV_RIVER)) return true;
    // Buildings are solid; mountain & cliff ground is hikeable at slower slope footing while granite peak spires & boulders enforce real circular collision in canStandAt!
    if (t.bld !== BLD_NONE) return true;
    if (t.ov & OV_WALL) {
      var fx = wx - tx, fy = wy - ty;
      return fx > 0.25 && fx < 0.75 && fy > 0.25 && fy < 0.75;
    }
    if (t.ov & OV_FENCE) {
      var fx2 = wx - tx, fy2 = wy - ty;
      return fx2 > 0.34 && fx2 < 0.66 && fy2 > 0.34 && fy2 < 0.66;
    }
    return false;
  }

  function queryPropsInRect(minTx, minTy, maxTx, maxTy) {
    if (shared.propBuckets.size === 0) return [];
    var bx0 = Math.floor(minTx / PROP_BUCKET_SIZE);
    var bx1 = Math.floor(maxTx / PROP_BUCKET_SIZE);
    var by0 = Math.floor(minTy / PROP_BUCKET_SIZE);
    var by1 = Math.floor(maxTy / PROP_BUCKET_SIZE);
    var out = [];
    for (var by = by0; by <= by1; by++) {
      for (var bx = bx0; bx <= bx1; bx++) {
        var arr = shared.propBuckets.get(bx + ',' + by);
        if (!arr) continue;
        for (var i = 0; i < arr.length; i++) {
          var p = arr[i];
          if (p.tx >= minTx && p.tx <= maxTx && p.ty >= minTy && p.ty <= maxTy) out.push(p);
        }
      }
    }
    if (out.length > 1) out.sort(function (a, b) { return a.ty - b.ty; });
    return out;
  }

  function getSpecialSitesList() {
    var out = [];
    if (shared.world && Array.isArray(shared.world.cells)) {
      if (!shared._staticSpecialSites) {
        var stList = [];
        for (var sci = 0; sci < shared.world.cells.length; sci++) {
          var scCell = shared.world.cells[sci];
          if (!scCell || !Array.isArray(scCell.center_tile)) continue;
          var stt = scCell.title || '';
          if (scCell.cell_id === 4529) {
            stList.push({ kind: 'coal_pit', tx: scCell.center_tile[0], ty: scCell.center_tile[1], seed: 4529 });
          } else if (stt.indexOf('封村') >= 0 || stt.indexOf('舊址') >= 0) {
            stList.push({ kind: 'ruin', tx: scCell.center_tile[0], ty: scCell.center_tile[1], seed: scCell.cell_id });
          }
        }
        shared._staticSpecialSites = stList;
      }
      for (var i = 0; i < shared._staticSpecialSites.length; i++) out.push(shared._staticSpecialSites[i]);
    }
    if (Array.isArray(shared.dynamicSites)) {
      for (var j = 0; j < shared.dynamicSites.length; j++) out.push(shared.dynamicSites[j]);
    }
    return out;
  }

  function queryTreesInRect(minTx, minTy, maxTx, maxTy) {
    if (!shared.ready) return [];
    var cx0 = Math.max(0, Math.floor(minTx / CHUNK_SIZE));
    var cx1 = Math.min(Math.floor((shared.worldTiles - 1) / CHUNK_SIZE), Math.floor(maxTx / CHUNK_SIZE));
    var cy0 = Math.max(0, Math.floor(minTy / CHUNK_SIZE));
    var cy1 = Math.min(Math.floor((shared.worldTiles - 1) / CHUNK_SIZE), Math.floor(maxTy / CHUNK_SIZE));

    // Collect active dynamic tread trails overlapping this rect so real trodden footpaths & wagon trails naturally part the forest!
    var activeTreads = [];
    if (shared.treadBuckets && shared.treadBuckets.size > 0) {
      var TB = 128;
      var tgx0 = Math.floor((minTx - 2.5) / TB), tgx1 = Math.floor((maxTx + 2.5) / TB);
      var tgy0 = Math.floor((minTy - 2.5) / TB), tgy1 = Math.floor((maxTy + 2.5) / TB);
      var seenTr = new Set();
      for (var tgy = tgy0; tgy <= tgy1; tgy++) {
        for (var tgx = tgx0; tgx <= tgx1; tgx++) {
          var tArr = shared.treadBuckets.get(tgx + ',' + tgy);
          if (!tArr) continue;
          for (var ti = 0; ti < tArr.length; ti++) {
            var tr = tArr[ti];
            if (seenTr.has(tr)) continue;
            seenTr.add(tr);
            if (tr.heat < 14 || tr.maxX < minTx - 2.5 || tr.minX > maxTx + 2.5 || tr.maxY < minTy - 2.5 || tr.minY > maxTy + 2.5) continue;
            var clearR = tr.heat >= 160 ? 1.20 : (tr.heat >= 60 ? 0.95 : 0.72);
            activeTreads.push({ pts: tr.pts, clearSq: clearR * clearR, minX: tr.minX - clearR, maxX: tr.maxX + clearR, minY: tr.minY - clearR, maxY: tr.maxY + clearR });
          }
        }
      }
    }

    // Keep trees cleanly outside active sealed ruins & bandit camps (ZERO trees growing through raider hut roofs!)
    var activeSites = [];
    var allSitesT = getSpecialSitesList();
    for (var sti = 0; sti < allSitesT.length; sti++) {
      var stObj = allSitesT[sti];
      if (stObj.tx < minTx - 5.5 || stObj.tx > maxTx + 5.5 || stObj.ty < minTy - 5.5 || stObj.ty > maxTy + 5.5) continue;
      activeSites.push(stObj);
    }

    var out = [];
    for (var cy = cy0; cy <= cy1; cy++) {
      for (var cx = cx0; cx <= cx1; cx++) {
        var ch = getChunk(cx, cy);
        var arr = ch.trees;
        if (!arr || !arr.length) continue;
        for (var i = 0; i < arr.length; i++) {
          var t = arr[i];
          if (t.tx < minTx || t.tx > maxTx || t.ty < minTy || t.ty > maxTy) continue;
          if (activeSites.length > 0) {
            var inSite = false;
            for (var asi = 0; asi < activeSites.length; asi++) {
              var sdx = t.tx - activeSites[asi].tx, sdy = t.ty - activeSites[asi].ty;
              if (sdx * sdx + sdy * sdy < 23.04) { inSite = true; break; }
            }
            if (inSite) continue;
          }
          if (activeTreads.length > 0) {
            var cleared = false;
            for (var ai = 0; ai < activeTreads.length && !cleared; ai++) {
              var at = activeTreads[ai];
              if (t.tx < at.minX || t.tx > at.maxX || t.ty < at.minY || t.ty > at.maxY) continue;
              var pts = at.pts;
              for (var pi = 0; pi < pts.length - 1; pi++) {
                if (distSegSq(t.tx, t.ty, pts[pi][0], pts[pi][1], pts[pi + 1][0], pts[pi + 1][1]) <= at.clearSq) {
                  cleared = true;
                  break;
                }
              }
            }
            if (cleared) continue;
          }
          out.push(t);
        }
      }
    }
    if (out.length > 1) out.sort(function (a, b) { return a.ty - b.ty; });
    return out;
  }

  function queryRocksInRect(minTx, minTy, maxTx, maxTy) {
    if (!shared.ready) return [];
    var cx0 = Math.max(0, Math.floor(minTx / CHUNK_SIZE));
    var cx1 = Math.min(Math.floor((shared.worldTiles - 1) / CHUNK_SIZE), Math.floor(maxTx / CHUNK_SIZE));
    var cy0 = Math.max(0, Math.floor(minTy / CHUNK_SIZE));
    var cy1 = Math.min(Math.floor((shared.worldTiles - 1) / CHUNK_SIZE), Math.floor(maxTy / CHUNK_SIZE));

    var nearProps = shared.propBuckets.size > 0
      ? queryPropsInRect(minTx - 5.5, minTy - 5.5, maxTx + 5.5, maxTy + 5.5)
      : [];
    var activeTreads = [];
    if (shared.treadBuckets && shared.treadBuckets.size > 0) {
      var TB = 128;
      var tgx0 = Math.floor((minTx - 4.0) / TB), tgx1 = Math.floor((maxTx + 4.0) / TB);
      var tgy0 = Math.floor((minTy - 4.0) / TB), tgy1 = Math.floor((maxTy + 4.0) / TB);
      var seenTr = new Set();
      for (var tgy = tgy0; tgy <= tgy1; tgy++) {
        for (var tgx = tgx0; tgx <= tgx1; tgx++) {
          var tArr = shared.treadBuckets.get(tgx + ',' + tgy);
          if (!tArr) continue;
          for (var ti = 0; ti < tArr.length; ti++) {
            var tr = tArr[ti];
            if (seenTr.has(tr)) continue;
            seenTr.add(tr);
            if (tr.heat < 14 || tr.maxX < minTx - 4.0 || tr.minX > maxTx + 4.0 || tr.maxY < minTy - 4.0 || tr.minY > maxTy + 4.0) continue;
            activeTreads.push({ pts: tr.pts, minX: tr.minX - 4.0, maxX: tr.maxX + 4.0, minY: tr.minY - 4.0, maxY: tr.maxY + 4.0 });
          }
        }
      }
    }

    var out = [];
    for (var cy = cy0; cy <= cy1; cy++) {
      for (var cx = cx0; cx <= cx1; cx++) {
        var ch = getChunk(cx, cy);
        var arr = ch.rocks;
        if (!arr || !arr.length) continue;
        for (var i = 0; i < arr.length; i++) {
          var r = arr[i];
          if (r.tx < minTx || r.tx > maxTx || r.ty < minTy || r.ty > maxTy) continue;
          var blocked = false;
          if (nearProps.length > 0) {
            var pClearSq = r.isPeak ? 20.25 : 2.25; // Keep 4.5-tile peak halo & 1.5-tile boulder halo around mountain pillars/steles
            for (var npi = 0; npi < nearProps.length; npi++) {
              var np = nearProps[npi];
              var pdx = r.tx - np.tx, pdy = r.ty - np.ty;
              if (pdx * pdx + pdy * pdy < pClearSq) { blocked = true; break; }
            }
          }
          if (!blocked && activeTreads.length > 0) {
            var tClearSq = r.isPeak ? 12.25 : 1.44;
            for (var ai = 0; ai < activeTreads.length && !blocked; ai++) {
              var at = activeTreads[ai];
              if (r.tx < at.minX || r.tx > at.maxX || r.ty < at.minY || r.ty > at.maxY) continue;
              var pts = at.pts;
              for (var pi = 0; pi < pts.length - 1; pi++) {
                if (distSegSq(r.tx, r.ty, pts[pi][0], pts[pi][1], pts[pi + 1][0], pts[pi + 1][1]) < tClearSq) {
                  blocked = true;
                  break;
                }
              }
            }
          }
          if (blocked) continue;
          out.push(r);
        }
      }
    }
    if (out.length > 1) out.sort(function (a, b) { return a.ty - b.ty; });
    return out;
  }

  function resolvePropSprite(prop) {
    if (!prop) return null;
    if (prop.kind === 'stone_pillar') return shared.tiles.stone_pillar || null;
    return shared.tiles[prop.kind] || null;
  }

  // Authoritative island-wide solid collision hulls for ALL architectural decor landmarks, towers, warehouses, cranes & site huts
  // (Pass-through archways such as city gates & watergate wheel are intentionally omitted so roads/rivers pass cleanly through!)
  var DECOR_COLLISION_RULES = {
    wgh_lm_lighthouse: { shape: 'circle', r: 0.50 },
    wgh_lm_south_beacon: { shape: 'circle', r: 0.50 },
    lighthouse_tower: { shape: 'circle', r: 0.80 },
    north_watch_tower: { shape: 'circle', r: 0.62 },
    wgh_lm_clocktower: { shape: 'circle', r: 0.46 },
    wgh_lm_harbor_warehouse: { shape: 'box', hx: 1.02, hy: 0.48 },
    well_plaza_fountain: { shape: 'circle', r: 0.36 },
    well_stone: { shape: 'circle', r: 0.34 },
    barrels_crates: { shape: 'circle', r: 0.32 },
    campfire_ring: { shape: 'circle', r: 0.36 },
    harbor_crane_crates: { shape: 'circle', r: 0.44 },
    boat_drydock: { shape: 'circle', r: 0.48 },
    farm_windmill_silo: { shape: 'circle', r: 0.56 },
    market_tea_pavilion: { shape: 'circle', r: 0.52 },
    strait_canopy_stall: { shape: 'circle', r: 0.46 },
    fish_rack_yard: { shape: 'circle', r: 0.42 },
    campfire_wagon_yard: { shape: 'circle', r: 0.54 },
    ruin_house: { shape: 'circle', r: 0.60 },
    pine_charcoal_hut: { shape: 'circle', r: 0.54 },
  };

  function getSpecialSiteDecorItems(site) {
    if (!site) return [];
    if (site.kind === 'coal_pit') {
      return [
        { key: 'harbor_crane_crates', tx: site.tx + 1.5, ty: site.ty - 0.9, sizeTiles: 1.40, rot: -0.22 },
        { key: 'ruin_house', tx: site.tx - 2.8, ty: site.ty - 2.0, sizeTiles: 1.70, rot: -0.24 },
        { key: 'pine_charcoal_hut', tx: site.tx + 2.8, ty: site.ty - 1.9, sizeTiles: 1.55, rot: 0.10 },
        { key: 'ruin_house', tx: site.tx - 2.3, ty: site.ty + 2.4, sizeTiles: 1.65, rot: 1.48 },
        { key: 'ruin_house', tx: site.tx + 2.6, ty: site.ty + 2.2, sizeTiles: 1.60, rot: 3.06 },
      ];
    }
    if (site.kind === 'ruin') {
      var rSeed = (site.seed || 17) % 4;
      var baseAng = rSeed * 0.45;
      return [
        { key: 'well_stone', tx: site.tx + 0.15, ty: site.ty - 0.10, sizeTiles: 0.96, rot: 0 },
        { key: 'barrels_crates', tx: site.tx + 1.35, ty: site.ty + 0.65, sizeTiles: 0.86, rot: baseAng + 0.35 },
        { key: 'ruin_house', tx: site.tx - 2.6, ty: site.ty - 2.0, sizeTiles: 1.72, rot: baseAng - 0.22 },
        { key: 'ruin_house', tx: site.tx + 2.5, ty: site.ty - 1.7, sizeTiles: 1.58, rot: baseAng + 1.52 },
        { key: 'ruin_house', tx: site.tx - 2.2, ty: site.ty + 2.3, sizeTiles: 1.64, rot: baseAng + 3.08 },
        { key: 'ruin_house', tx: site.tx + 2.7, ty: site.ty + 2.1, sizeTiles: 1.68, rot: baseAng + 4.65 },
      ];
    }
    if (site.kind === 'camp') {
      return [
        { key: 'campfire_wagon_yard', tx: site.tx - 0.2, ty: site.ty - 0.5, sizeTiles: 1.85, rot: 0.10 },
        { key: 'pine_charcoal_hut', tx: site.tx - 3.0, ty: site.ty - 2.2, sizeTiles: 1.55, rot: -0.22 },
        { key: 'pine_charcoal_hut', tx: site.tx + 2.9, ty: site.ty - 1.8, sizeTiles: 1.48, rot: 1.55 },
        { key: 'strait_canopy_stall', tx: site.tx - 2.4, ty: site.ty + 2.2, sizeTiles: 1.52, rot: 0.12 },
        { key: 'barrels_crates', tx: site.tx + 1.4, ty: site.ty + 0.8, sizeTiles: 0.90, rot: -0.18 },
        { key: 'north_watch_tower', tx: site.tx + 2.8, ty: site.ty + 2.0, sizeTiles: 1.45, rot: 0 },
      ];
    }
    return [];
  }

  function hitsDecorHull(wx, wy, dp, padR) {
    var rule = dp && DECOR_COLLISION_RULES[dp.key];
    if (!rule) return false;
    if (rule.shape === 'box') {
      return Math.abs(wx - dp.tx) < (rule.hx + padR) && Math.abs(wy - dp.ty) < (rule.hy + padR);
    }
    return Math.hypot(wx - dp.tx, wy - dp.ty) < (rule.r + padR);
  }

  function isBlockedByDecor(wx, wy, padR) {
    var nearTowns = findNearbyTowns(Math.floor(wx), Math.floor(wy));
    for (var ti = 0; ti < nearTowns.length; ti++) {
      var tw = nearTowns[ti];
      var dbp = shared.townBlueprints.get(tw.slug);
      if (!dbp) { dbp = buildTownBlueprint(tw); shared.townBlueprints.set(tw.slug, dbp); }
      if (!dbp || !Array.isArray(dbp.decorProps)) continue;
      for (var di = 0; di < dbp.decorProps.length; di++) {
        if (hitsDecorHull(wx, wy, dbp.decorProps[di], padR)) return true;
      }
    }
    var sites = getSpecialSitesList();
    for (var si = 0; si < sites.length; si++) {
      var site = sites[si];
      if (Math.abs(wx - site.tx) > 6 || Math.abs(wy - site.ty) > 6) continue;
      var sitems = getSpecialSiteDecorItems(site);
      for (var sj = 0; sj < sitems.length; sj++) {
        if (hitsDecorHull(wx, wy, sitems[sj], padR)) return true;
      }
    }
    return false;
  }

  function findTowerDoorAtWorldPoint(wx, wy) {
    var nearTowns = findNearbyTowns(Math.floor(wx), Math.floor(wy));
    for (var ti = 0; ti < nearTowns.length; ti++) {
      var tw = nearTowns[ti];
      var dbp = shared.townBlueprints.get(tw.slug);
      if (!dbp || !Array.isArray(dbp.decorProps)) continue;
      for (var di = 0; di < dbp.decorProps.length; di++) {
        var dp = dbp.decorProps[di];
        if (dp.doorTx === undefined || dp.doorTy === undefined) continue;
        var hitR = Math.max(1.05, (dp.sizeTiles || 1.8) * 0.56);
        if (Math.hypot(wx - dp.tx, wy - dp.ty) <= hitR) {
          return { tx: dp.doorTx, ty: dp.doorTy };
        }
      }
    }
    return null;
  }

  function canStandAt(wx, wy) {
    var r = (PERSON_DIAM_M * 0.5) / TILE_M;
    if (isSolidAtWorldPoint(wx - r, wy - r) ||
        isSolidAtWorldPoint(wx + r, wy - r) ||
        isSolidAtWorldPoint(wx - r, wy + r) ||
        isSolidAtWorldPoint(wx + r, wy + r)) {
      return false;
    }
    // Universal solid architectural collision for ALL town landmarks, lighthouses, beacon towers, warehouses, cranes & wilderness ruins!
    if (isBlockedByDecor(wx, wy, r)) return false;
    // Real circular collision against persistent world props (stone pillars, steles, wells, etc.)
    if (shared.propBuckets.size > 0) {
      var nearProps = queryPropsInRect(wx - 2, wy - 2, wx + 2, wy + 2);
      for (var i = 0; i < nearProps.length; i++) {
        var p = nearProps[i];
        if (!p.collide_m || p.collide_m <= 0) continue;
        var minDist = (p.collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
        if (Math.hypot(wx - p.tx, wy - p.ty) < minDist) return false;
      }
    }
    // Real circular tree-trunk collision (small trunk hull lets player weave smoothly under wide canopies!)
    var nearTrees = queryTreesInRect(wx - 1.2, wy - 1.2, wx + 1.2, wy + 1.2);
    for (var ti = 0; ti < nearTrees.length; ti++) {
      var tr = nearTrees[ti];
      if (!tr.collide_m || tr.collide_m <= 0) continue;
      var minTrunk = (tr.collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
      if (Math.hypot(wx - tr.tx, wy - tr.ty) < minTrunk) return false;
    }
    // Real circular mountain-peak, crag & foothill-boulder collision
    var nearRocks = queryRocksInRect(wx - 3.6, wy - 3.6, wx + 3.6, wy + 3.6);
    for (var ri = 0; ri < nearRocks.length; ri++) {
      var rk = nearRocks[ri];
      if (!rk.collide_m || rk.collide_m <= 0) continue;
      var minRk = (rk.collide_m + PERSON_DIAM_M * 0.5) / TILE_M;
      if (Math.hypot(wx - rk.tx, wy - rk.ty) < minRk) return false;
    }
    return true;
  }

  function findNearestWalkable(wx, wy) {
    if (canStandAt(wx, wy)) return [wx, wy];
    var bx = Math.floor(wx), by = Math.floor(wy);
    for (var r = 1; r <= 12; r++) {
      for (var dy = -r; dy <= r; dy++) {
        for (var dx = -r; dx <= r; dx++) {
          if (Math.abs(dx) !== r && Math.abs(dy) !== r) continue;
          if (canStandAt(bx + dx + 0.5, by + dy + 0.5)) return [bx + dx + 0.5, by + dy + 0.5];
        }
      }
    }
    return [wx, wy];
  }

  function blockColorOf(t) {
    if (t.bld === BLD_ROOF_RED) return '#b45e3c';
    if (t.bld === BLD_ROOF_SLATE) return '#6f828e';
    if (t.ov & OV_WALL) return '#565450';
    if (t.ov & OV_BRIDGE) return '#b5a385';
    if (t.ov & OV_PIER) return '#9c784e';
    if (t.ov & OV_FENCE) return '#845e35';
    if (t.ov & OV_RIVER) return '#78c0d0';
    if (t.ov & OV_ROAD_STONE) return '#c2b090';
    if (t.ov & OV_ROAD_DIRT) return '#8d6f49';
    switch (t.g) {
      case G_SEA: return '#619eac';
      case G_SHALLOW: return '#8bcfd2';
      case G_SAND: return '#f2dfa8';
      case G_COBBLE: return '#c0ad8c';
      case G_FARMLAND: return '#b6853c';
      case G_FOREST: return '#596830';
      case G_CLIFF: return '#968d78';
      case G_MOUNTAIN: return '#7e7666';
      default: return '#b0ad57';
    }
  }

  function tileImageForGround(g) {
    switch (g) {
      case G_SEA: case G_SHALLOW: return shared.tiles.sea;
      case G_SAND: return shared.tiles.sand;
      case G_COBBLE: return shared.tiles.cobble;
      case G_FARMLAND: return shared.tiles.farmland;
      case G_FOREST: return shared.tiles.forest;
      case G_CLIFF: return shared.tiles.cliff;
      case G_MOUNTAIN: return shared.tiles.mountain;
      default: return shared.tiles.grass;
    }
  }

  // Raw 8-neighbor mask including direct diagonal neighbors (for organic 45° trails & continuous landforms)
  function rawMask8(tx, ty, testFn) {
    var m = 0;
    if (testFn(tx, ty - 1)) m |= 1;      // N
    if (testFn(tx + 1, ty)) m |= 2;      // E
    if (testFn(tx, ty + 1)) m |= 4;      // S
    if (testFn(tx - 1, ty)) m |= 8;      // W
    if (testFn(tx + 1, ty - 1)) m |= 16; // NE
    if (testFn(tx + 1, ty + 1)) m |= 32; // SE
    if (testFn(tx - 1, ty + 1)) m |= 64; // SW
    if (testFn(tx - 1, ty - 1)) m |= 128;// NW
    return m;
  }

  // Build organic rounded road clip path supporting BOTH cardinal AND 45° diagonal seamless connections!
  function buildOrganicRoadPath(ctx, sx, sy, s, rawM, widthFrac) {
    var cx = sx + s * 0.5, cy = sy + s * 0.5, half = s * widthFrac * 0.5, pad = 0.8;
    ctx.beginPath();
    ctx.moveTo(cx + half, cy);
    ctx.arc(cx, cy, half, 0, Math.PI * 2);
    if (rawM & 1) ctx.rect(cx - half, sy - pad, half * 2, s * 0.5 + pad);
    if (rawM & 2) ctx.rect(cx, cy - half, s * 0.5 + pad, half * 2);
    if (rawM & 4) ctx.rect(cx - half, cy, half * 2, s * 0.5 + pad);
    if (rawM & 8) ctx.rect(sx - pad, cy - half, s * 0.5 + pad, half * 2);
    // Diagonal 45° arms (smooth continuous ribbon straight through tile corners!)
    var diagHalf = half * 0.7071;
    function addDiag(txCorner, tyCorner) {
      var dx = txCorner - cx, dy = tyCorner - cy;
      var nx = -dy / Math.hypot(dx, dy) * half, ny = dx / Math.hypot(dx, dy) * half;
      ctx.moveTo(cx + nx, cy + ny);
      ctx.lineTo(txCorner + nx, tyCorner + ny);
      ctx.lineTo(txCorner - nx, tyCorner - ny);
      ctx.lineTo(cx - nx, cy - ny);
      ctx.closePath();
    }
    if (rawM & 16) addDiag(sx + s + pad, sy - pad);
    if (rawM & 32) addDiag(sx + s + pad, sy + s + pad);
    if (rawM & 64) addDiag(sx - pad, sy + s + pad);
    if (rawM & 128) addDiag(sx - pad, sy - pad);
  }

  // Build organic scalloped silhouette for continuous tree seas & mountain ridges:
  // Flush full-bleed along any side/corner touching the same landform, organically curved lobes on exposed grass edges!
  function buildOrganicMassPath(ctx, tx, ty, sx, sy, s, m, insetFrac, isCanopy, appendPath) {
    var pad = 0.8;
    var hasN = (m & 1) !== 0, hasE = (m & 2) !== 0, hasS = (m & 4) !== 0, hasW = (m & 8) !== 0;
    var rIn = s * insetFrac;
    var x0 = hasW ? (sx - pad) : (sx + rIn);
    var y0 = hasN ? (sy - pad) : (sy + rIn);
    var x1 = hasE ? (sx + s + pad) : (sx + s - rIn);
    var y1 = hasS ? (sy + s + pad) : (sy + s - rIn);
    var cr = Math.min((x1 - x0) * 0.45, (y1 - y0) * 0.45, s * (isCanopy ? 0.34 : 0.28));
    var rTL = (!hasN && !hasW) ? cr : 0;
    var rTR = (!hasN && !hasE) ? cr : 0;
    var rBR = (!hasS && !hasE) ? cr : 0;
    var rBL = (!hasS && !hasW) ? cr : 0;

    if (!appendPath) ctx.beginPath();
    ctx.roundRect(x0, y0, Math.max(2, x1 - x0), Math.max(2, y1 - y0), [rTL, rTR, rBR, rBL]);

    // Add organic overlapping tree-crown puffs or rocky buttress lobes along exposed faces to kill straight grid lines!
    var cx = sx + s * 0.5, cy = sy + s * 0.5;
    var h1 = hash2(tx, ty, 311), h2 = hash2(tx, ty, 521), h3 = hash2(tx, ty, 739);
    if (isCanopy) {
      var puffR = s * (0.24 + h1 * 0.08);
      if (!hasN) {
        ctx.moveTo(cx - s * 0.16 + puffR, y0 + s * 0.14); ctx.arc(cx - s * 0.16, y0 + s * 0.14, puffR, 0, Math.PI * 2);
        ctx.moveTo(cx + s * 0.18 + puffR * 0.9, y0 + s * 0.16); ctx.arc(cx + s * 0.18, y0 + s * 0.16, puffR * 0.9, 0, Math.PI * 2);
      }
      if (!hasS) {
        ctx.moveTo(cx - s * 0.14 + puffR * 0.92, y1 - s * 0.14); ctx.arc(cx - s * 0.14, y1 - s * 0.14, puffR * 0.92, 0, Math.PI * 2);
        ctx.moveTo(cx + s * 0.18 + puffR, y1 - s * 0.15); ctx.arc(cx + s * 0.18, y1 - s * 0.15, puffR, 0, Math.PI * 2);
      }
      if (!hasW) {
        ctx.moveTo(x0 + s * 0.15 + puffR * 0.95, cy - s * 0.15); ctx.arc(x0 + s * 0.15, cy - s * 0.15, puffR * 0.95, 0, Math.PI * 2);
        ctx.moveTo(x0 + s * 0.14 + puffR * 0.88, cy + s * 0.17); ctx.arc(x0 + s * 0.14, cy + s * 0.17, puffR * 0.88, 0, Math.PI * 2);
      }
      if (!hasE) {
        ctx.moveTo(x1 - s * 0.15 + puffR * 0.92, cy - s * 0.16); ctx.arc(x1 - s * 0.15, cy - s * 0.16, puffR * 0.92, 0, Math.PI * 2);
        ctx.moveTo(x1 - s * 0.14 + puffR * 0.96, cy + s * 0.16); ctx.arc(x1 - s * 0.14, cy + s * 0.16, puffR * 0.96, 0, Math.PI * 2);
      }
      if (!hasN && !hasE && !hasS && !hasW) {
        // Standalone shade tree: lush round 4-lobe watercolor canopy
        var rC = s * (0.36 + h2 * 0.06);
        ctx.moveTo(cx + rC, cy); ctx.arc(cx, cy, rC, 0, Math.PI * 2);
      }
    } else {
      // Mountain / cliff irregular craggy lobes
      var rR = s * (0.20 + h3 * 0.08);
      if (!hasN) { ctx.moveTo(cx + (h1 - 0.5) * s * 0.24 + rR, y0 + s * 0.16); ctx.arc(cx + (h1 - 0.5) * s * 0.24, y0 + s * 0.16, rR, 0, Math.PI * 2); }
      if (!hasS) { ctx.moveTo(cx + (h2 - 0.5) * s * 0.24 + rR, y1 - s * 0.16); ctx.arc(cx + (h2 - 0.5) * s * 0.24, y1 - s * 0.16, rR, 0, Math.PI * 2); }
      if (!hasW) { ctx.moveTo(x0 + s * 0.16 + rR, cy + (h2 - 0.5) * s * 0.24); ctx.arc(x0 + s * 0.16, cy + (h2 - 0.5) * s * 0.24, rR, 0, Math.PI * 2); }
      if (!hasE) { ctx.moveTo(x1 - s * 0.16 + rR, cy + (h1 - 0.5) * s * 0.24); ctx.arc(x1 - s * 0.16, cy + (h1 - 0.5) * s * 0.24, rR, 0, Math.PI * 2); }
    }
  }

  function neighborMask8(tx, ty, testFn) {
    var n = testFn(tx, ty - 1), e = testFn(tx + 1, ty), s = testFn(tx, ty + 1), w = testFn(tx - 1, ty);
    var m = (n ? 1 : 0) | (e ? 2 : 0) | (s ? 4 : 0) | (w ? 8 : 0);
    if (n && e && testFn(tx + 1, ty - 1)) m |= 16;
    if (s && e && testFn(tx + 1, ty + 1)) m |= 32;
    if (s && w && testFn(tx - 1, ty + 1)) m |= 64;
    if (n && w && testFn(tx - 1, ty - 1)) m |= 128;
    return m;
  }

  function neighborMask(tx, ty, maskBits) {
    return neighborMask8(tx, ty, function (x, y) { return (sampleTileFull(x, y).ov & maskBits) !== 0; });
  }

  function buildRibbonPath(ctx, sx, sy, s, m, widthFrac) {
    var cx = sx + s * 0.5, cy = sy + s * 0.5, w = s * widthFrac, half = w * 0.5, pad = 0.6;
    ctx.beginPath();
    ctx.rect(cx - half, cy - half, w, w);
    if (m & 1) ctx.rect(cx - half, sy - pad, w, s * 0.5 + pad);
    if (m & 2) ctx.rect(cx, cy - half, s * 0.5 + pad, w);
    if (m & 4) ctx.rect(cx - half, cy, w, s * 0.5 + pad);
    if (m & 8) ctx.rect(sx - pad, cy - half, s * 0.5 + pad, w);
    if (m & 16) ctx.rect(cx, sy - pad, s * 0.5 + pad, s * 0.5 + pad);
    if (m & 32) ctx.rect(cx, cy, s * 0.5 + pad, s * 0.5 + pad);
    if (m & 64) ctx.rect(sx - pad, cy, s * 0.5 + pad, s * 0.5 + pad);
    if (m & 128) ctx.rect(sx - pad, sy - pad, s * 0.5 + pad, s * 0.5 + pad);
  }

  function drawContinuousRibbon(ctx, sx, sy, s, m, widthFrac, fillStyle, edgeStyle, edgeWidth) {
    var cx = sx + s * 0.5, cy = sy + s * 0.5, w = s * widthFrac, half = w * 0.5;
    ctx.save();
    if (fillStyle) {
      buildRibbonPath(ctx, sx, sy, s, m, widthFrac);
      ctx.fillStyle = fillStyle;
      ctx.fill();
    }
    if (edgeStyle && edgeWidth > 0.4) {
      ctx.strokeStyle = edgeStyle;
      ctx.lineWidth = edgeWidth;
      ctx.beginPath();
      if (!(m & 1)) { ctx.moveTo(cx - half, cy - half); ctx.lineTo(cx + half, cy - half); }
      if (!(m & 4)) { ctx.moveTo(cx - half, cy + half); ctx.lineTo(cx + half, cy + half); }
      if (!(m & 8)) { ctx.moveTo(cx - half, cy - half); ctx.lineTo(cx - half, cy + half); }
      if (!(m & 2)) { ctx.moveTo(cx + half, cy - half); ctx.lineTo(cx + half, cy + half); }
      if (m & 1) {
        if (!(m & 128)) { ctx.moveTo(cx - half, sy); ctx.lineTo(cx - half, cy - half); }
        if (!(m & 16))  { ctx.moveTo(cx + half, sy); ctx.lineTo(cx + half, cy - half); }
      }
      if (m & 4) {
        if (!(m & 64)) { ctx.moveTo(cx - half, cy + half); ctx.lineTo(cx - half, sy + s); }
        if (!(m & 32)) { ctx.moveTo(cx + half, cy + half); ctx.lineTo(cx + half, sy + s); }
      }
      if (m & 8) {
        if (!(m & 128)) { ctx.moveTo(sx, cy - half); ctx.lineTo(cx - half, cy - half); }
        if (!(m & 64))  { ctx.moveTo(sx, cy + half); ctx.lineTo(cx - half, cy + half); }
      }
      if (m & 2) {
        if (!(m & 16)) { ctx.moveTo(cx + half, cy - half); ctx.lineTo(sx + s, cy - half); }
        if (!(m & 32)) { ctx.moveTo(cx + half, cy + half); ctx.lineTo(sx + s, cy + half); }
      }
      ctx.stroke();
    }
    ctx.restore();
  }

  function rawMask8(tx, ty, maskBits) {
    var has = function (x, y) { return (sampleTileFull(x, y).ov & maskBits) !== 0; };
    return (has(tx, ty - 1) ? 1 : 0) |
      (has(tx + 1, ty) ? 2 : 0) |
      (has(tx, ty + 1) ? 4 : 0) |
      (has(tx - 1, ty) ? 8 : 0) |
      (has(tx + 1, ty - 1) ? 16 : 0) |
      (has(tx + 1, ty + 1) ? 32 : 0) |
      (has(tx - 1, ty + 1) ? 64 : 0) |
      (has(tx - 1, ty - 1) ? 128 : 0);
  }

  function strokeOrganicRoadTile(ctx, sx, sy, s, m, widthFrac, style) {
    var cx = sx + s * 0.5, cy = sy + s * 0.5;
    var lw = s * widthFrac;
    ctx.save();
    ctx.strokeStyle = style;
    ctx.fillStyle = style;
    ctx.lineWidth = lw;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    // Solid interior courtyard quadrants so multi-tile plazas never show pinholes
    var pad = 0.7;
    if ((m & 1) && (m & 2) && (m & 16)) ctx.fillRect(cx - pad, sy - pad, s * 0.5 + pad * 2, s * 0.5 + pad * 2);
    if ((m & 4) && (m & 2) && (m & 32)) ctx.fillRect(cx - pad, cy - pad, s * 0.5 + pad * 2, s * 0.5 + pad * 2);
    if ((m & 4) && (m & 8) && (m & 64)) ctx.fillRect(sx - pad, cy - pad, s * 0.5 + pad * 2, s * 0.5 + pad * 2);
    if ((m & 1) && (m & 8) && (m & 128)) ctx.fillRect(sx - pad, sy - pad, s * 0.5 + pad * 2, s * 0.5 + pad * 2);
    // Smooth 8-way continuous capsule strokes (cardinals + true 45-deg diagonals, ZERO bowties!)
    ctx.beginPath();
    var any = false;
    if (m & 1) { ctx.moveTo(cx, cy); ctx.lineTo(cx, sy); any = true; }
    if (m & 2) { ctx.moveTo(cx, cy); ctx.lineTo(sx + s, cy); any = true; }
    if (m & 4) { ctx.moveTo(cx, cy); ctx.lineTo(cx, sy + s); any = true; }
    if (m & 8) { ctx.moveTo(cx, cy); ctx.lineTo(sx, cy); any = true; }
    if ((m & 16) && !(m & 1) && !(m & 2)) { ctx.moveTo(cx, cy); ctx.lineTo(sx + s, sy); any = true; }
    if ((m & 32) && !(m & 4) && !(m & 2)) { ctx.moveTo(cx, cy); ctx.lineTo(sx + s, sy + s); any = true; }
    if ((m & 64) && !(m & 4) && !(m & 8)) { ctx.moveTo(cx, cy); ctx.lineTo(sx, sy + s); any = true; }
    if ((m & 128) && !(m & 1) && !(m & 8)) { ctx.moveTo(cx, cy); ctx.lineTo(sx, sy); any = true; }
    if (!any) { ctx.moveTo(cx, cy); ctx.lineTo(cx + 0.1, cy); }
    ctx.stroke();
    ctx.restore();
  }

  // Per-context cached CanvasPattern pool (eliminates 240+ createPattern/frame GC & upload stalls!)
  var patternCacheByCtx = new WeakMap();
  function getCachedPattern(ctx, img) {
    if (!ctx || !img) return null;
    var map = patternCacheByCtx.get(ctx);
    if (!map) { map = new WeakMap(); patternCacheByCtx.set(ctx, map); }
    var pat = map.get(img);
    if (!pat) {
      pat = ctx.createPattern(img, 'repeat');
      if (pat) map.set(img, pat);
    }
    return pat;
  }

  // Cached text width lookup so CJK nameplates never re-measure every frame
  var textWidthCache = new Map();
  function measureTextCached(ctx, font, text) {
    var k = font + '|' + text;
    var w = textWidthCache.get(k);
    if (w !== undefined) return w;
    ctx.font = font;
    w = ctx.measureText(text).width;
    if (textWidthCache.size > 1500) textWidthCache.clear();
    textWidthCache.set(k, w);
    return w;
  }

  // Hand-inked antique parchment cartographic nameplate positioned cleanly off the roof on the street (supports horizontal & vertical!)
  function drawCartographicNameplate(ctx, text, ax, ay, isLandmark, isActive, align, clampX) {
    if (!text) return;
    var font = isLandmark
      ? '700 11.5px "Noto Serif TC", "Songti TC", Georgia, serif'
      : '600 10.5px "Noto Serif TC", "Songti TC", Georgia, serif';
    var isVert = (align === 'vertical');
    var chars = isVert ? Array.from(String(text)) : null;
    var lineH = isLandmark ? 12.5 : 11.5;
    var boxW, boxH, cx, x0, y0;
    if (isVert) {
      boxW = isLandmark ? 19 : 17;
      boxH = Math.ceil(chars.length * lineH + 10);
      cx = ax;
      x0 = Math.round(cx - boxW * 0.5);
      y0 = Math.round(ay - boxH * 0.5);
    } else {
      var tw = measureTextCached(ctx, font, text);
      var padX = isLandmark ? 9 : 7;
      boxW = Math.ceil(tw + padX * 2);
      boxH = isLandmark ? 20 : 18;
      cx = ax;
      if (align === 'left') {
        cx = ax + boxW * 0.5;
        if (typeof clampX === 'number') cx = Math.min(cx, clampX);
      } else if (align === 'right') {
        cx = ax - boxW * 0.5;
        if (typeof clampX === 'number') cx = Math.max(cx, clampX);
      }
      x0 = Math.round(cx - boxW * 0.5);
      y0 = Math.round(ay - boxH * 0.5);
    }
    ctx.save();
    // Subtle warm sepia paper cast shadow (NO expensive shadowBlur!)
    ctx.fillStyle = 'rgba(38, 25, 14, 0.26)';
    ctx.beginPath();
    ctx.roundRect(x0 + 1.5, y0 + 2, boxW, boxH, 3);
    ctx.fill();
    // Aged parchment paper body
    ctx.fillStyle = isActive
      ? 'rgba(255, 245, 218, 0.96)'
      : (isLandmark ? 'rgba(247, 236, 208, 0.94)' : 'rgba(245, 235, 212, 0.90)');
    ctx.strokeStyle = isActive
      ? '#9b5c1c'
      : (isLandmark ? 'rgba(104, 62, 26, 0.88)' : 'rgba(108, 76, 44, 0.72)');
    ctx.lineWidth = isLandmark ? 1.35 : 1.0;
    ctx.beginPath();
    ctx.roundRect(x0, y0, boxW, boxH, 3);
    ctx.fill();
    ctx.stroke();
    // Inner cartographic hairline rule on landmarks / active signs
    if (isLandmark || isActive) {
      ctx.strokeStyle = isActive ? 'rgba(196, 134, 48, 0.55)' : 'rgba(148, 102, 54, 0.36)';
      ctx.lineWidth = 0.8;
      ctx.strokeRect(x0 + 2, y0 + 2, boxW - 4, boxH - 4);
    }
    // Hand-inked serif text in warm sepia ink
    ctx.font = font;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillStyle = isLandmark ? '#3c1e0c' : '#322112';
    if (isVert) {
      var startY = y0 + 5 + lineH * 0.5;
      for (var ci = 0; ci < chars.length; ci++) {
        ctx.fillText(chars[ci], cx, startY + ci * lineH);
      }
    } else {
      ctx.fillText(text, cx, ay + 0.5);
    }
    ctx.restore();
  }

  // Prevent adjacent street nameplates (e.g. two vertical signs on the same avenue) from ever overlapping!
  function resolveNameplateCollisions(ctx, plates) {
    if (!plates || plates.length < 2) return;
    var boxes = [];
    for (var i = 0; i < plates.length; i++) {
      var p = plates[i];
      var font = p.isLandmark
        ? '700 11.5px "Noto Serif TC", "Songti TC", Georgia, serif'
        : '600 10.5px "Noto Serif TC", "Songti TC", Georgia, serif';
      var isVert = (p.align === 'vertical');
      var w, h, cx = p.x, cy = p.y;
      if (isVert) {
        w = p.isLandmark ? 19 : 17;
        h = Math.ceil(Array.from(String(p.text || '')).length * (p.isLandmark ? 12.5 : 11.5) + 10);
      } else {
        w = Math.ceil(measureTextCached(ctx, font, p.text || '') + (p.isLandmark ? 18 : 14));
        h = p.isLandmark ? 20 : 18;
        if (p.align === 'left') {
          cx = p.x + w * 0.5;
          if (typeof p.clampX === 'number') cx = Math.min(cx, p.clampX);
        } else if (p.align === 'right') {
          cx = p.x - w * 0.5;
          if (typeof p.clampX === 'number') cx = Math.max(cx, p.clampX);
        }
      }
      boxes.push({ p: p, cx: cx, cy: cy, w: w, h: h, isVert: isVert });
    }
    for (var a = 0; a < boxes.length; a++) {
      for (var b = 0; b < a; b++) {
        var ba = boxes[a], bb = boxes[b];
        var ox = (ba.w + bb.w) * 0.5 + 4 - Math.abs(ba.cx - bb.cx);
        var oy = (ba.h + bb.h) * 0.5 + 4 - Math.abs(ba.cy - bb.cy);
        if (ox > 0 && oy > 0) {
          if (ba.isVert && bb.isVert) {
            var dirX = (ba.cx >= bb.cx) ? 1 : -1;
            var shiftX = ox * 0.52;
            ba.cx += dirX * shiftX; ba.p.x += dirX * shiftX;
            bb.cx -= dirX * shiftX; bb.p.x -= dirX * shiftX;
          } else {
            var dirY = (ba.cy >= bb.cy) ? 1 : -1;
            var shiftY = oy * 0.55;
            ba.cy += dirY * shiftY; ba.p.y += dirY * shiftY;
            bb.cy -= dirY * shiftY; bb.p.y -= dirY * shiftY;
          }
        }
      }
    }
  }

  // Anchor doorplate strictly outside the building's full sprite bounding box on the street (mathematically ZERO roof overlap at any zoom!)
  function doorplateAnchorForTile(hsx, hsy, s, doorSide, bGeom, tx, ty, textLen) {
    var cx = bGeom ? bGeom.cx : (hsx + s * 0.5);
    var cy = bGeom ? bGeom.cy : (hsy + s * 0.5);
    var roofHW = bGeom ? bGeom.halfW : s * 0.50;
    var roofHH = bGeom ? bGeom.halfH : s * 0.50;
    if (doorSide === DOOR_N) {
      return { x: cx, y: Math.min(cy - roofHH - 16, hsy - 16), align: 'center', clampX: null };
    }
    if (doorSide === DOOR_S) {
      return { x: cx, y: Math.max(cy + roofHH + 16, hsy + s + 16), align: 'center', clampX: null };
    }
    if (doorSide === DOOR_E || doorSide === DOOR_W) {
      var isE = (doorSide === DOOR_E);
      if (s < 120) {
        var streetX = isE ? (hsx + s * 1.5) : (hsx - s * 0.5);
        var ftx = typeof tx === 'number' ? (tx + (isE ? 1 : -1)) : null;
        var vertClear = true;
        if (ftx !== null && typeof ty === 'number') {
          var tN = sampleTileFull(ftx, ty - 1);
          var tS = sampleTileFull(ftx, ty + 1);
          if ((tN && tN.bld !== BLD_NONE) || (tS && tS.bld !== BLD_NONE)) vertClear = false;
        }
        if (vertClear && (!textLen || textLen <= 6)) {
          return { x: streetX, y: cy, align: 'vertical', clampX: null };
        }
        // If north/south neighbor on the street has a house or label is long (>6 chars), use open N/S side cleanly off the roof!
        if (typeof tx === 'number' && typeof ty === 'number') {
          var belowSelf = sampleTileFull(tx, ty + 1);
          if (!belowSelf || belowSelf.bld === BLD_NONE) {
            return { x: cx, y: Math.max(cy + roofHH + 13, hsy + s + 13), align: 'center', clampX: null };
          }
          var aboveSelf = sampleTileFull(tx, ty - 1);
          if (!aboveSelf || aboveSelf.bld === BLD_NONE) {
            return { x: cx, y: Math.min(cy - roofHH - 13, hsy - 13), align: 'center', clampX: null };
          }
        }
        return { x: streetX, y: cy, align: 'vertical', clampX: null };
      }
      return isE
        ? { x: Math.max(cx + roofHW + 10, hsx + s + 10), y: cy, align: 'left', clampX: null }
        : { x: Math.min(cx - roofHW - 10, hsx - 10), y: cy, align: 'right', clampX: null };
    }
    return { x: cx, y: Math.max(cy + roofHH + 13, hsy + s + 13), align: 'center', clampX: null };
  }

  // Subtle ground-level weathered flagstone threshold step for Canvas 2D fallback (drawn UNDER roof eaves!)
  var fallbackDoorIdleCanvas = null;
  var fallbackDoorActiveCanvas = null;
  function getFallbackDoorCanvas(active) {
    if (active && fallbackDoorActiveCanvas) return fallbackDoorActiveCanvas;
    if (!active && fallbackDoorIdleCanvas) return fallbackDoorIdleCanvas;
    var w = 64, h = 28;
    var c = document.createElement('canvas');
    c.width = w; c.height = h;
    var g = c.getContext('2d');
    g.fillStyle = active ? 'rgba(138, 88, 28, 0.24)' : 'rgba(34, 24, 14, 0.16)';
    g.beginPath(); g.roundRect(5, 8, w - 10, h - 12, 4); g.fill();
    g.fillStyle = active ? '#ebd8a8' : 'rgba(192, 176, 148, 0.90)';
    g.strokeStyle = active ? 'rgba(148, 88, 22, 0.90)' : 'rgba(64, 48, 32, 0.62)';
    g.lineWidth = active ? 1.8 : 1.4;
    g.beginPath(); g.roundRect(7, 6, w - 14, h - 12, 3.5); g.fill(); g.stroke();
    g.strokeStyle = active ? 'rgba(128, 80, 24, 0.32)' : 'rgba(68, 52, 36, 0.22)';
    g.lineWidth = 1.0;
    g.beginPath();
    g.moveTo(w * 0.36, 7); g.lineTo(w * 0.36, h - 7);
    g.moveTo(w * 0.64, 7); g.lineTo(w * 0.64, h - 7);
    g.stroke();
    if (active) fallbackDoorActiveCanvas = c; else fallbackDoorIdleCanvas = c;
    return c;
  }

  function doorRotationForSide(side) {
    if (side === DOOR_N) return Math.PI;
    if (side === DOOR_E) return -Math.PI * 0.5;
    if (side === DOOR_W) return Math.PI * 0.5;
    return 0; // DOOR_S
  }

  // Detect whether a dirt path tile lies in forest terrain or a woodland settlement (uses darker damp humus earth!)
  function isForestDirtAt(tx, ty) {
    var bw = sampleLutBiomeWeights(tx, ty);
    if (bw && bw.forestW >= 0.26) return true;
    var near = findNearbyTowns(tx, ty);
    for (var i = 0; i < near.length; i++) {
      var bp = shared.townBlueprints.get(near[i].slug);
      if (bp && bp.isForestTown && tx >= bp.minTx && tx <= bp.maxTx && ty >= bp.minTy && ty <= bp.maxTy) {
        return true;
      }
    }
    return false;
  }

  // Procedural seamless packed-earth & damp forest-soil tile generator (ZERO beach-sand reuse!)
  function buildProceduralDirtTile(isForestSoil) {
    var sz = 160;
    var cv = document.createElement('canvas');
    cv.width = sz; cv.height = sz;
    var g = cv.getContext('2d');
    var img = g.createImageData(sz, sz);
    var d = img.data;
    // Rich warm packed-earth (#8d6f49) vs deeper damp woodland humus soil (#685038)
    var baseR = isForestSoil ? 104 : 142;
    var baseG = isForestSoil ? 81 : 112;
    var baseB = isForestSoil ? 56 : 74;
    var tau = Math.PI * 2;
    for (var y = 0; y < sz; y++) {
      var wy = (y / sz) * tau;
      for (var x = 0; x < sz; x++) {
        var wx = (x / sz) * tau;
        // Seamless toroidal multi-octave mottled soil variation
        var n1 = Math.sin(wx * 2 + 0.4) * Math.cos(wy * 2 - 0.7) + Math.sin((wx + wy) * 3) * 0.5;
        var n2 = Math.cos(wx * 5 - wy * 3 + 1.1) * 0.55 + Math.sin(wx * 4 + wy * 6 - 0.8) * 0.45;
        var grain = (hash2(x, y, isForestSoil ? 3109 : 2917) - 0.5) * 16;
        var delta = n1 * 7.5 + n2 * 5.0 + grain;
        var idx = (y * sz + x) * 4;
        d[idx] = Math.max(0, Math.min(255, Math.round(baseR + delta)));
        d[idx + 1] = Math.max(0, Math.min(255, Math.round(baseG + delta * 0.84)));
        d[idx + 2] = Math.max(0, Math.min(255, Math.round(baseB + delta * 0.64)));
        d[idx + 3] = 255;
      }
    }
    g.putImageData(img, 0, 0);
    // Scattered fine grit pebbles & (for forest soil) subtle fallen leaf / needle flecks with wrap-around
    var speckCount = isForestSoil ? 190 : 150;
    for (var i = 0; i < speckCount; i++) {
      var sx = hash2(i, 11, isForestSoil ? 4111 : 4001) * sz;
      var sy = hash2(i, 23, isForestSoil ? 4127 : 4019) * sz;
      var r = 0.8 + hash2(i, 37, 4057) * (isForestSoil ? 1.9 : 1.5);
      var kind = hash2(i, 53, 4073);
      if (isForestSoil && kind < 0.30) {
        g.fillStyle = kind < 0.15 ? 'rgba(134, 92, 46, 0.34)' : 'rgba(84, 72, 36, 0.36)';
      } else if (kind < 0.65) {
        g.fillStyle = isForestSoil ? 'rgba(66, 48, 30, 0.36)' : 'rgba(98, 74, 46, 0.32)';
      } else {
        g.fillStyle = isForestSoil ? 'rgba(132, 108, 78, 0.24)' : 'rgba(170, 142, 102, 0.28)';
      }
      for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
          var px = sx + ox * sz, py = sy + oy * sz;
          if (px < -4 || px > sz + 4 || py < -4 || py > sz + 4) continue;
          g.beginPath();
          g.ellipse(px, py, r * 1.25, r * 0.82, kind * Math.PI, 0, tau);
          g.fill();
        }
      }
    }
    return cv;
  }

  // Pre-tinted opaque dark-granite stone tile (eliminates alpha-stacking triangles in 3×3 stone plazas & intersections!)
  function getDarkCobbleTile() {
    if (shared.darkCobbleTile) return shared.darkCobbleTile;
    var src = shared.tiles.cobble;
    if (!src) return null;
    var w = src.naturalWidth || src.width || 160;
    var h = src.naturalHeight || src.height || 160;
    var c = document.createElement('canvas');
    c.width = w; c.height = h;
    var g = c.getContext('2d');
    g.drawImage(src, 0, 0, w, h);
    g.fillStyle = 'rgba(42, 46, 54, 0.36)';
    g.fillRect(0, 0, w, h);
    shared.darkCobbleTile = c;
    return c;
  }

  function drawTileOverlay(ctx, tx, ty, sx, sy, s, ov) {
    if (ov & OV_RIVER) {
      var rm = neighborMask8(tx, ty, function (x, y) {
        var nt = sampleTileFull(x, y);
        return (nt.ov & OV_RIVER) !== 0 || nt.g <= G_SHALLOW;
      });
      var selfTileR = sampleTileFull(tx, ty);
      var bankCol = (selfTileR && selfTileR.g === G_COBBLE) ? '#7f796e' : '#c7b48a';
      drawContinuousRibbon(ctx, sx, sy, s, rm, 0.90, bankCol, null, 0);
      ctx.save();
      buildRibbonPath(ctx, sx, sy, s, rm, 0.74);
      ctx.clip();
      var seaNatR = shared.tiles.sea.naturalWidth || 160;
      var oxR = sx - tx * s, oyR = sy - ty * s;
      var rvPat = getCachedPattern(ctx, shared.tiles.sea);
      if (rvPat && rvPat.setTransform && typeof DOMMatrix !== 'undefined') {
        var scRv = (s * 2.15) / seaNatR;
        rvPat.setTransform(new DOMMatrix().translate(oxR, oyR).scale(scRv, scRv));
        ctx.fillStyle = rvPat;
        ctx.fillRect(sx - 1, sy - 1, s + 2, s + 2);
        var scRv2 = (s * 3.07) / seaNatR;
        rvPat.setTransform(new DOMMatrix().translate(oxR, oyR).rotate(31).scale(scRv2, scRv2));
        ctx.save();
        ctx.globalAlpha *= 0.45;
        ctx.fillStyle = rvPat;
        ctx.fillRect(sx - 1, sy - 1, s + 2, s + 2);
        ctx.restore();
      } else {
        ctx.drawImage(shared.tiles.sea, sx, sy, s + 0.6, s + 0.6);
      }
      ctx.restore();
      drawContinuousRibbon(ctx, sx, sy, s, rm, 0.74, null, 'rgba(42, 74, 86, 0.52)', Math.max(1, s * 0.015));
    }
    if (ov & OV_ROAD_DIRT) {
      var dm8 = rawMask8(tx, ty, OV_ROAD_DIRT | OV_ROAD_STONE | OV_BRIDGE | OV_PIER);
      var isFSoil = isForestDirtAt(tx, ty);
      var dirtSrc = isFSoil ? (shared.forestDirtTileCanvas || shared.dirtTileCanvas) : shared.dirtTileCanvas;
      var oxD = sx - tx * s, oyD = sy - ty * s;
      var dirtPat = dirtSrc ? getCachedPattern(ctx, dirtSrc) : null;
      if (dirtPat && dirtPat.setTransform && typeof DOMMatrix !== 'undefined') {
        var scDt = (s * 1.65) / (dirtSrc.naturalWidth || dirtSrc.width || 160);
        dirtPat.setTransform(new DOMMatrix().translate(oxD, oyD).scale(scDt, scDt));
      }
      // Soft trampled grass-earth verge + compact authentic soil path (narrower in woodland!)
      strokeOrganicRoadTile(ctx, sx, sy, s, dm8, isFSoil ? 0.78 : 0.84, isFSoil ? 'rgba(54, 46, 26, 0.40)' : 'rgba(84, 68, 42, 0.34)');
      strokeOrganicRoadTile(ctx, sx, sy, s, dm8, isFSoil ? 0.66 : 0.74, dirtPat || (isFSoil ? '#685138' : '#8e704a'));
    }
    if (ov & OV_ROAD_STONE) {
      var sm8 = rawMask8(tx, ty, OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER);
      var oxC = sx - tx * s, oyC = sy - ty * s;
      var darkCobSrc = getDarkCobbleTile() || shared.tiles.cobble;
      var cobPatMicro = darkCobSrc ? getCachedPattern(ctx, darkCobSrc) : null;
      if (cobPatMicro && cobPatMicro.setTransform && typeof DOMMatrix !== 'undefined') {
        var scCm = (s * 1.15) / (darkCobSrc.naturalWidth || darkCobSrc.width || 160);
        cobPatMicro.setTransform(new DOMMatrix().translate(oxC, oyC).scale(scCm, scCm));
      }
      strokeOrganicRoadTile(ctx, sx, sy, s, sm8, 0.88, '#4a463f');
      strokeOrganicRoadTile(ctx, sx, sy, s, sm8, 0.82, cobPatMicro || '#8c867a');
    }
    if (ov & OV_BRIDGE) {
      var bm = neighborMask(tx, ty, OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE);
      var horiz = ((bm & 2) || (bm & 8)) && !((bm & 1) || (bm & 4));
      ctx.save();
      if (horiz) {
        ctx.fillStyle = 'rgba(20, 32, 42, 0.35)';
        ctx.fillRect(sx - 0.5, sy + s * 0.08, s + 1.0, s * 0.92);
        ctx.drawImage(shared.tiles.cobble, sx - 0.5, sy + s * 0.04, s + 1.0, s * 0.92);
      } else {
        ctx.fillStyle = 'rgba(20, 32, 42, 0.35)';
        ctx.fillRect(sx + s * 0.06, sy - 0.5, s * 0.92, s + 1.0);
        ctx.drawImage(shared.tiles.cobble, sx + s * 0.04, sy - 0.5, s * 0.92, s + 1.0);
      }
      ctx.strokeStyle = '#3f352b';
      ctx.lineWidth = Math.max(1.5, s * 0.035);
      ctx.beginPath();
      if (horiz) {
        ctx.moveTo(sx - 0.5, sy + s * 0.08); ctx.lineTo(sx + s + 0.5, sy + s * 0.08);
        ctx.moveTo(sx - 0.5, sy + s * 0.92); ctx.lineTo(sx + s + 0.5, sy + s * 0.92);
      } else {
        ctx.moveTo(sx + s * 0.08, sy - 0.5); ctx.lineTo(sx + s * 0.08, sy + s + 0.5);
        ctx.moveTo(sx + s * 0.92, sy - 0.5); ctx.lineTo(sx + s * 0.92, sy + s + 0.5);
      }
      ctx.stroke();
      ctx.restore();
    }
    if (ov & OV_PIER) {
      var pm = neighborMask(tx, ty, OV_PIER | OV_ROAD_STONE);
      drawContinuousRibbon(ctx, sx + s * 0.04, sy + s * 0.05, s, pm, 0.66, 'rgba(14, 34, 46, 0.34)', null, 0);
      ctx.save();
      buildRibbonPath(ctx, sx, sy, s, pm, 0.66);
      ctx.clip();
      // Rich hand-painted timber deck planks (cross-planks perpendicular to pier direction)
      var isHorizPier = ((pm & 2) || (pm & 8)) && !((pm & 1) && (pm & 4));
      var planks = s >= 70 ? 8 : 5;
      var stepP = s / planks;
      for (var pi = 0; pi < planks; pi++) {
        var shade = hash2(tx * 11 + pi, ty * 7 + (isHorizPier ? 1 : 2), 613);
        var tone = shade < 0.33 ? '#9f7b52' : (shade < 0.66 ? '#b08b60' : '#947049');
        ctx.fillStyle = tone;
        if (isHorizPier) {
          ctx.fillRect(sx + pi * stepP, sy, stepP + 0.5, s);
          ctx.strokeStyle = 'rgba(54, 36, 18, 0.42)';
          ctx.lineWidth = Math.max(0.8, s * 0.008);
          ctx.beginPath(); ctx.moveTo(sx + pi * stepP, sy); ctx.lineTo(sx + pi * stepP, sy + s); ctx.stroke();
        } else {
          ctx.fillRect(sx, sy + pi * stepP, s, stepP + 0.5);
          ctx.strokeStyle = 'rgba(54, 36, 18, 0.42)';
          ctx.lineWidth = Math.max(0.8, s * 0.008);
          ctx.beginPath(); ctx.moveTo(sx, sy + pi * stepP); ctx.lineTo(sx + s, sy + pi * stepP); ctx.stroke();
        }
      }
      ctx.restore();
      drawContinuousRibbon(ctx, sx, sy, s, pm, 0.66, null, '#46301b', Math.max(1.2, s * 0.018));
      // Corner wooden pilings for handcrafted harbor detail
      if (s >= 42) {
        var pr2 = Math.max(2.2, s * 0.045);
        var pOff = s * 0.31;
        var pPts = [
          [sx + s * 0.5 - pOff, sy + s * 0.5 - pOff],
          [sx + s * 0.5 + pOff, sy + s * 0.5 - pOff],
          [sx + s * 0.5 - pOff, sy + s * 0.5 + pOff],
          [sx + s * 0.5 + pOff, sy + s * 0.5 + pOff],
        ];
        ctx.save();
        ctx.fillStyle = '#6f4c2a';
        ctx.strokeStyle = '#2d1c0c';
        ctx.lineWidth = Math.max(0.9, s * 0.012);
        for (var pk = 0; pk < 4; pk++) {
          ctx.beginPath(); ctx.arc(pPts[pk][0], pPts[pk][1], pr2, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
        }
        ctx.restore();
      }
    }
    if (ov & OV_WALL) {
      var wm8 = rawMask8(tx, ty, OV_WALL);
      var cx = sx + s * 0.5, cy = sy + s * 0.5;
      var traceMicro8 = function (ox, oy) {
        ctx.beginPath();
        var anyW = false;
        if (wm8 & 1) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(cx + ox, sy + oy); anyW = true; }
        if (wm8 & 2) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(sx + s + ox, cy + oy); anyW = true; }
        if (wm8 & 4) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(cx + ox, sy + s + oy); anyW = true; }
        if (wm8 & 8) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(sx + ox, cy + oy); anyW = true; }
        if ((wm8 & 16) && !(wm8 & 1) && !(wm8 & 2)) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(sx + s + ox, sy + oy); anyW = true; }
        if ((wm8 & 32) && !(wm8 & 4) && !(wm8 & 2)) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(sx + s + ox, sy + s + oy); anyW = true; }
        if ((wm8 & 64) && !(wm8 & 4) && !(wm8 & 8)) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(sx + ox, sy + s + oy); anyW = true; }
        if ((wm8 & 128) && !(wm8 & 1) && !(wm8 & 8)) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(sx + ox, sy + oy); anyW = true; }
        if (!anyW) { ctx.moveTo(cx + ox, cy + oy); ctx.lineTo(cx + ox + 0.1, cy + oy); }
      };
      var wThick = s * 0.48;
      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      // 1. Cast shadow
      traceMicro8(s * 0.07, s * 0.08);
      ctx.strokeStyle = 'rgba(20, 18, 16, 0.34)';
      ctx.lineWidth = wThick + Math.max(2, s * 0.06);
      ctx.stroke();
      // 2. Dark masonry outline
      traceMicro8(0, 0);
      ctx.strokeStyle = '#2b2723';
      ctx.lineWidth = wThick + Math.max(2.4, s * 0.055);
      ctx.stroke();
      // 3. World-locked stone rampart body
      var oxW = sx - tx * s, oyW = sy - ty * s;
      var wallPat = shared.tiles.cobble ? getCachedPattern(ctx, shared.tiles.cobble) : null;
      if (wallPat && wallPat.setTransform && typeof DOMMatrix !== 'undefined') {
        var scWm = (s * 1.1) / (shared.tiles.cobble.naturalWidth || 160);
        wallPat.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scWm, scWm));
      }
      ctx.strokeStyle = wallPat || '#8e8679';
      ctx.lineWidth = wThick;
      ctx.stroke();
      ctx.strokeStyle = 'rgba(84, 88, 92, 0.42)';
      ctx.lineWidth = wThick;
      ctx.stroke();
      // 4. Sunlit NW limestone parapet ridge
      traceMicro8(-s * 0.04, -s * 0.05);
      ctx.strokeStyle = 'rgba(236, 226, 206, 0.36)';
      ctx.lineWidth = Math.max(1.2, wThick * 0.24);
      ctx.stroke();
      ctx.restore();
      // Corner bastion cap ONLY on straight-wall corners & gate endpoints (never on 45-deg curved wall runs!)
      var hasDiagW = (wm8 & 240) !== 0 && (
        ((wm8 & 16) && !(wm8 & 1) && !(wm8 & 2)) ||
        ((wm8 & 32) && !(wm8 & 4) && !(wm8 & 2)) ||
        ((wm8 & 64) && !(wm8 & 4) && !(wm8 & 8)) ||
        ((wm8 & 128) && !(wm8 & 1) && !(wm8 & 8))
      );
      if (s >= 32 && !hasDiagW && (wm8 & 15) !== 5 && (wm8 & 15) !== 10) {
        var bw = s * 0.56;
        var bx0 = cx - bw * 0.5, by0 = cy - bw * 0.5;
        ctx.save();
        ctx.beginPath();
        ctx.rect(bx0, by0, bw, bw);
        ctx.clip();
        ctx.drawImage(shared.tiles.cobble, sx, sy, s + 0.6, s + 0.6);
        ctx.fillStyle = 'rgba(78, 82, 88, 0.44)';
        ctx.fillRect(bx0, by0, bw, bw);
        ctx.restore();
        ctx.strokeStyle = '#2b2723';
        ctx.lineWidth = Math.max(1.2, s * 0.02);
        ctx.strokeRect(bx0, by0, bw, bw);
        var innerPad = bw * 0.16;
        ctx.strokeStyle = 'rgba(232, 224, 210, 0.42)';
        ctx.lineWidth = Math.max(0.8, s * 0.012);
        ctx.strokeRect(bx0 + innerPad, by0 + innerPad, bw - innerPad * 2, bw - innerPad * 2);
      }
    }
    if (ov & OV_FENCE) {
      var fm8 = rawMask8(tx, ty, OV_FENCE);
      var fcx = sx + s * 0.5, fcy = sy + s * 0.5;
      var traceFence8 = function (ox, oy) {
        ctx.beginPath();
        var anyF = false;
        if (fm8 & 1) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(fcx + ox, sy + oy); anyF = true; }
        if (fm8 & 2) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(sx + s + ox, fcy + oy); anyF = true; }
        if (fm8 & 4) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(fcx + ox, sy + s + oy); anyF = true; }
        if (fm8 & 8) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(sx + ox, fcy + oy); anyF = true; }
        if ((fm8 & 16) && !(fm8 & 1) && !(fm8 & 2)) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(sx + s + ox, sy + oy); anyF = true; }
        if ((fm8 & 32) && !(fm8 & 4) && !(fm8 & 2)) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(sx + s + ox, sy + s + oy); anyF = true; }
        if ((fm8 & 64) && !(fm8 & 4) && !(fm8 & 8)) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(sx + ox, sy + s + oy); anyF = true; }
        if ((fm8 & 128) && !(fm8 & 1) && !(fm8 & 8)) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(sx + ox, sy + oy); anyF = true; }
        if (!anyF) { ctx.moveTo(fcx + ox, fcy + oy); ctx.lineTo(fcx + ox + 0.1, fcy + oy); }
      };
      var fThick = Math.max(2.4, s * 0.16);
      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      traceFence8(s * 0.03, s * 0.04);
      ctx.strokeStyle = 'rgba(20, 16, 10, 0.28)';
      ctx.lineWidth = fThick + Math.max(1.5, s * 0.03);
      ctx.stroke();
      traceFence8(0, 0);
      ctx.strokeStyle = '#3e2a16';
      ctx.lineWidth = fThick + Math.max(1.8, s * 0.035);
      ctx.stroke();
      ctx.strokeStyle = '#9a7144';
      ctx.lineWidth = fThick;
      ctx.stroke();
      ctx.strokeStyle = 'rgba(218, 184, 134, 0.42)';
      ctx.lineWidth = Math.max(0.8, fThick * 0.28);
      ctx.stroke();
      if (s >= 28) {
        var pr = Math.max(2.2, s * 0.068);
        ctx.fillStyle = '#6c4a28';
        ctx.strokeStyle = '#2d1c0c';
        ctx.lineWidth = Math.max(0.9, s * 0.012);
        ctx.beginPath(); ctx.arc(fcx, fcy, pr, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
      }
      ctx.restore();
    }
  }

  function requestBasemapTile(z, tx, ty) {
    var bm = shared.basemap;
    var key = z + '/' + tx + '/' + ty;
    var entry = bm.cache.get(key);
    if (entry) {
      // Touch LRU order
      bm.cache.delete(key);
      bm.cache.set(key, entry);
      return entry;
    }
    var img = new Image();
    img.decoding = 'async';
    entry = { img: img, loaded: false, failed: false };
    img.onload = function () { entry.loaded = true; };
    img.onerror = function () { entry.failed = true; };
    img.src = '/maps/basemap/' + z + '/' + tx + '/' + ty + '.webp?v=' + bm.version;
    bm.cache.set(key, entry);
    if (bm.cache.size > 240) {
      var iter = bm.cache.keys();
      var k0 = iter.next().value;
      while (k0 && (k0 === '0/0/0' || k0.indexOf('1/') === 0)) {
        k0 = iter.next().value;
      }
      if (k0) bm.cache.delete(k0);
    }
    return entry;
  }

  function hasBasemapTile(z, tx, ty) {
    var setZ = shared.basemap.avail[z];
    return !!(setZ && setZ.has(tx + '/' + ty));
  }

  // Layer 1: Google-Maps-style Sparse Multi-Level Static Basemap Pyramid (Landmass + Nearshore)
  // Renders strictly BELOW the transparent 5m×5m coordinate grid with automatic ancestor fallback -> 0.00px seam & 0 blank flashes!
  function drawBasemapPyramid(ctx, cam, viewW, viewH) {
    var bm = shared.basemap;
    if (!bm.ready) return { minAvailZ: -1, fullyLoaded: false };
    var s = cam.tilePx;
    var worldTiles = shared.worldTiles;
    var worldPx = worldTiles * s;
    var rawZ = Math.log2(Math.max(1, worldPx / bm.tileSize));
    var targetZ = Math.max(bm.minZ, Math.min(bm.maxZ, Math.ceil(rawZ)));
    var n = 1 << targetZ;
    var tileSpanW = worldTiles / n;

    var wMinX = cam.x - (viewW * 0.5) / s;
    var wMaxX = cam.x + (viewW * 0.5) / s;
    var wMinY = cam.y - (viewH * 0.5) / s;
    var wMaxY = cam.y + (viewH * 0.5) / s;

    var tx0 = Math.max(0, Math.floor(wMinX / tileSpanW));
    var tx1 = Math.min(n - 1, Math.floor(wMaxX / tileSpanW));
    var ty0 = Math.max(0, Math.floor(wMinY / tileSpanW));
    var ty1 = Math.min(n - 1, Math.floor(wMaxY / tileSpanW));

    ctx.save();
    ctx.imageSmoothingEnabled = true;
    var minAvailZ = 99;
    var fullyLoaded = true;

    for (var ty = ty0; ty <= ty1; ty++) {
      for (var tx = tx0; tx <= tx1; tx++) {
        // 1. Find deepest available tile in sparse manifest along the quadtree chain
        var availZ = 0, ax = 0, ay = 0;
        for (var cz = targetZ; cz >= 0; cz--) {
          var sh = targetZ - cz;
          var cx = tx >> sh, cy = ty >> sh;
          if (hasBasemapTile(cz, cx, cy)) {
            availZ = cz; ax = cx; ay = cy;
            break;
          }
        }
        if (availZ < minAvailZ) minAvailZ = availZ;

        // 2. Request the deepest available tile if not yet cached
        var targetEntry = requestBasemapTile(availZ, ax, ay);
        var drawZ = availZ, dxT = ax, dyT = ay, drawImg = (targetEntry && targetEntry.loaded) ? targetEntry.img : null;

        // 3. Google-style instant ancestor fallback while high-z tile streams in
        if (!drawImg) {
          fullyLoaded = false;
          for (var fz = availZ - 1; fz >= 0; fz--) {
            var fsh = targetZ - fz;
            var fx = tx >> fsh, fy = ty >> fsh;
            var fEnt = bm.cache.get(fz + '/' + fx + '/' + fy);
            if (fEnt && fEnt.loaded) {
              drawZ = fz; dxT = fx; dyT = fy; drawImg = fEnt.img;
              break;
            }
          }
        }
        if (!drawImg) continue;

        // 4. Compute exact sub-rectangle inside drawImg corresponding to (targetZ, tx, ty)
        var dShift = targetZ - drawZ;
        var subDiv = 1 << dShift;
        var subX = tx - (dxT << dShift);
        var subY = ty - (dyT << dShift);
        var srcSize = (drawImg.naturalWidth || bm.tileSize) / subDiv;
        var srcX = subX * srcSize;
        var srcY = subY * srcSize;

        var dstX = (tx * tileSpanW - cam.x) * s + viewW * 0.5;
        var dstY = (ty * tileSpanW - cam.y) * s + viewH * 0.5;
        var dstSz = tileSpanW * s;
        // +0.75px sub-pixel overlap eliminates canvas fractional-pixel hairline gaps
        ctx.drawImage(drawImg, srcX, srcY, srcSize, srcSize, dstX - 0.35, dstY - 0.35, dstSz + 0.75, dstSz + 0.75);
      }
    }
    ctx.restore();
    return { minAvailZ: minAvailZ === 99 ? 0 : minAvailZ, fullyLoaded: fullyLoaded };
  }

  // Landmark shop key lookup in White Gull Harbor (maps exact 5m tile -> bespoke hand-inked atlas building!)
  var WGH_LANDMARK_SPRITE_BY_OFFSET = {
    '1,-4': 'wgh_lm_herb_hall',
    '-1,-9': 'wgh_lm_bal_forge',
    '-4,-1': 'wgh_lm_civic_hall',
    '-1,8': 'wgh_lm_rusty_anchor',
    '1,12': 'wgh_lm_gale_carriage',
    '9,10': 'wgh_lm_tally_house',
    '7,-1': 'wgh_lm_market_hall',
    '-6,-1': 'wgh_lm_citadel_keep',
  };
  var WGH_LANDMARK_ORIENT = {
    wgh_lm_bal_forge: -Math.PI * 0.5,
    wgh_lm_rusty_anchor: -Math.PI * 0.5,
    wgh_lm_gale_carriage: Math.PI * 0.5,
    wgh_lm_tally_house: -Math.PI * 0.5,
  };
  var WGH_LANDMARK_SCALE = {
    wgh_lm_citadel_keep: 1.44,
    wgh_lm_market_hall: 1.36,
    wgh_lm_civic_hall: 1.34,
    wgh_lm_gale_carriage: 1.32,
  };
  var RES_SPRITES_SLATE = ['house_slate_a', 'house_slate_b', 'house_wood_b'];
  var RES_SPRITES_RED = ['house_terra_a', 'house_terra_b', 'house_wood_a'];

  function findTownLandmarkSprite(tx, ty) {
    var wgh = shared.townBySlug.get('white_gull_harbor');
    if (wgh && Math.abs(tx - wgh.tile[0]) <= 16 && Math.abs(ty - wgh.tile[1]) <= 18) {
      var wk = WGH_LANDMARK_SPRITE_BY_OFFSET[(tx - wgh.tile[0]) + ',' + (ty - wgh.tile[1])];
      if (wk) return wk;
    }
    var nearby = findNearbyTowns(tx, ty);
    var key = tx + ',' + ty;
    for (var ni = 0; ni < nearby.length; ni++) {
      var bp = shared.townBlueprints.get(nearby[ni].slug);
      if (bp && bp.landmarkSprites && bp.landmarkSprites.has(key)) {
        return bp.landmarkSprites.get(key);
      }
    }
    return null;
  }

  function findTownPermanentLabel(tx, ty) {
    var nearby = findNearbyTowns(tx, ty);
    var key = tx + ',' + ty;
    for (var ni = 0; ni < nearby.length; ni++) {
      var bp = shared.townBlueprints.get(nearby[ni].slug);
      if (bp && bp.labels && bp.labels.has(key)) {
        return bp.labels.get(key);
      }
    }
    return null;
  }

  function ensureAtlasPackLoaded(sheetName) {
    var ha = shared.handAtlas;
    if (!ha || !sheetName) return null;
    if (ha.packs[sheetName]) return ha.packs[sheetName];
    if (!ha.packLoading[sheetName]) {
      ha.packLoading[sheetName] = true;
      loadImage('/maps/wgh_island_atlas/atlas_buildings_' + sheetName + '.webp?v=' + VER)
        .then(function (img) { ha.packs[sheetName] = img; })
        .catch(function () { ha.packLoading[sheetName] = false; });
    }
    return null;
  }

  function resolveAtlasSheetImg(rec) {
    var ha = shared.handAtlas;
    if (!ha || !rec) return null;
    if (rec.sheet === 'buildings') return ha.buildingsImg || null;
    if (rec.sheet === 'regional_a') return ha.regionalAImg || null;
    if (rec.sheet === 'regional_b') return ha.regionalBImg || null;
    if (rec.sheet === 'regional_c') return ha.regionalCImg || null;
    if (rec.sheet === 'regional_d') return ha.regionalDImg || null;
    if (rec.sheet === 'props') return ha.propsImg || null;
    if (rec.sheet && rec.sheet.indexOf('pack_') === 0) return ensureAtlasPackLoaded(rec.sheet);
    return ha.buildingsImg || null;
  }

  function findTownHouseSprite(tx, ty) {
    var nearby = findNearbyTowns(tx, ty);
    var key = tx + ',' + ty;
    for (var ni = 0; ni < nearby.length; ni++) {
      var bp = shared.townBlueprints.get(nearby[ni].slug);
      if (bp && bp.houseSprites && bp.houseSprites.has(key)) {
        return bp.houseSprites.get(key);
      }
    }
    return null;
  }

  var RES_ROOF_TINTS = [0xffffff, 0xfaf0e2, 0xf2e9dc, 0xeaeff4, 0xf5e8dc, 0xeeeae0];
  var DIRECTIONAL_RES_SPRITES = {
    wgh_sailmaker: 1,
    wgh_villa_warm: 1,
    wgh_courtyard_house: 1,
    coast_net_house: 1,
    coast_stilt_hut: 1,
    wgh_arch_courtyard: 1,
    wgh_slate_l_wing: 1,
    wgh_cedar_gable: 1,
    wgh_balcony_house: 1,
    wgh_striped_awning_shop: 1,
    wgh_cream_plaster_flat: 1,
    town_garden_patio: 1,
    town_teal_l_house: 1,
    town_slate_courtyard: 1,
    town_blue_veranda: 1,
    town_terracotta_lean: 1,
    rural_moss_gable: 1,
    // Whitegull Harbor extra pack directional fronts
    wgh_red_awning_mercer: 1,
    wgh_chandler_canopy: 1,
    wgh_river_balcony_flat: 1,
    wgh_corner_shop_l: 1,
    wgh_slate_patio_u: 1,
    wgh_slate_oct_turret: 1,
    // Gull Tail Port packs A & B directional fronts
    gtp_net_awning_shack: 1,
    gtp_tar_canvas_lean: 1,
    gtp_courtyard_net_house: 1,
    gtp_harbor_t_shack: 1,
    gtp_oyster_slate_l: 1,
    gtp_b_twin_net_lean: 1,
    gtp_b_blue_awning_bakery: 1,
    gtp_b_rope_lashed_l: 1,
    gtp_b_moss_kelp_t: 1,
    // West Strait Ferry packs A & B directional fronts
    wsf_hoist_warehouse: 1,
    wsf_customs_u_court: 1,
    wsf_striped_silk_arcade: 1,
    wsf_slate_balcony_suite: 1,
    wsf_ochre_mansard_l: 1,
    wsf_b_ochre_arcade_shop: 1,
    wsf_b_plum_balcony_house: 1,
    wsf_b_copper_u_guild: 1,
    wsf_b_burgundy_l_exchange: 1,
    wsf_b_turret_t_manor: 1,
    // Greypine Post packs A & B directional fronts
    gp_herb_drying_lodge: 1,
    gp_ferns_veranda_house: 1,
    gp_u_courtyard_lodge: 1,
    gp_bark_shingle_l: 1,
    gp_split_shingle_t: 1,
    gp_b_elven_porch_hall: 1,
    gp_b_wagon_canopy_stable: 1,
    gp_b_curved_deck_house: 1,
    gp_b_vine_arbor_l: 1,
    gp_b_steep_moss_t: 1,
    // North Cape Beacon packs A & B directional fronts
    ncb_u_windbreak_yard: 1,
    ncb_storm_flagstone_l: 1,
    ncb_turf_l_croft: 1,
    ncb_turf_stone_split: 1,
    ncb_b_stone_porch_bunker: 1,
    ncb_b_turf_u_shelter: 1,
    ncb_b_stepped_sod_l: 1,
    ncb_b_lichen_t_croft: 1,
  };

  function computeBuildingGeom(tx, ty, bld, sx, sy, drawSz, doorSide) {
    var ha = shared.handAtlas;
    if (ha && ha.buildingsImg && ha.meta) {
      var spriteKey = findTownLandmarkSprite(tx, ty);
      var isLandmark = !!spriteKey;
      if (!spriteKey) spriteKey = findTownHouseSprite(tx, ty);
      if (!spriteKey) {
        var pool = (bld === BLD_ROOF_SLATE) ? RES_SPRITES_SLATE : RES_SPRITES_RED;
        spriteKey = pool[Math.floor(hash2(tx * 13 + 5, ty * 19 + 7, 811) * pool.length) % pool.length];
      }
      var rec = ha.meta[spriteKey];
      var sheetImg = resolveAtlasSheetImg(rec);
      if (rec && sheetImg) {
        var scaleMul = isLandmark ? (WGH_LANDMARK_SCALE[spriteKey] || 1.26) : 1.04;
        var aspect = rec.w / Math.max(1, rec.h);
        var dw = drawSz * scaleMul, dh = drawSz * scaleMul;
        if (aspect > 1.0) dh = dw / aspect; else dw = dh * aspect;
        var jx = isLandmark ? 0 : (hash2(tx, ty, 907) - 0.5) * drawSz * 0.02;
        var jy = isLandmark ? 0 : (hash2(tx, ty, 919) - 0.5) * drawSz * 0.02;
        var cxB = sx + drawSz * 0.5 + jx, cyB = sy + drawSz * 0.5 + jy;
        var rot = isLandmark ? (WGH_LANDMARK_ORIENT[spriteKey] || 0) : 0;
        var flipX = false;
        var tint = 0xffffff;
        if (!isLandmark) {
          flipX = hash2(tx * 7 + 3, ty * 11 + 5, 941) < 0.5;
          tint = RES_ROOF_TINTS[Math.floor(hash2(tx * 17 + 1, ty * 23 + 9, 953) * RES_ROOF_TINTS.length) % RES_ROOF_TINTS.length];
          if (doorSide !== undefined && doorSide !== DOOR_NONE) {
            if (DIRECTIONAL_RES_SPRITES[spriteKey]) {
              // Align storefront awnings, U-courtyards & L-wings naturally to face their street in all 4 directions!
              rot = doorRotationForSide(doorSide);
            } else if (doorSide === DOOR_E || doorSide === DOOR_W) {
              // Run rectangular gables cleanly parallel to north-south streets!
              rot = (doorSide === DOOR_E ? -Math.PI * 0.5 : Math.PI * 0.5);
            } else if (doorSide === DOOR_N && hash2(tx, ty, 967) < 0.5) {
              rot = Math.PI;
            }
          }
        }
        var rot90 = Math.abs(Math.abs(rot) - Math.PI * 0.5) < 0.1;
        var boundW = rot90 ? dh : dw;
        var boundH = rot90 ? dw : dh;
        return {
          hasAtlas: true, spriteKey: spriteKey, rec: rec, sheetImg: sheetImg, isLandmark: isLandmark,
          cx: cxB, cy: cyB, dw: dw, dh: dh, rot: rot, flipX: flipX, tint: tint,
          halfW: boundW * 0.5, halfH: boundH * 0.5,
        };
      }
    }
    return {
      hasAtlas: false, isLandmark: false,
      cx: sx + drawSz * 0.5, cy: sy + drawSz * 0.5,
      dw: drawSz * 0.94, dh: drawSz * 0.94, rot: 0, flipX: false, tint: 0xffffff,
      halfW: drawSz * 0.47, halfH: drawSz * 0.47,
    };
  }

  function doorThresholdPos(bGeom, doorSide, doorH) {
    var dv = DOOR_VEC[doorSide];
    var offX = dv[0] * (bGeom.halfW * 0.94 + doorH * 0.34);
    var offY = dv[1] * (bGeom.halfH * 0.94 + doorH * 0.34);
    return [bGeom.cx + offX, bGeom.cy + offY];
  }

  function drawHandInkedBuilding(ctx, tx, ty, bld, sx, sy, drawSz, preGeom) {
    var g = preGeom || computeBuildingGeom(tx, ty, bld, sx, sy, drawSz);
    if (g && g.hasAtlas) {
      ctx.save();
      ctx.fillStyle = 'rgba(26, 20, 14, 0.28)';
      ctx.beginPath();
      ctx.ellipse(g.cx + drawSz * 0.08, g.cy + drawSz * 0.12, g.halfW * 0.92, g.halfH * 0.88, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.translate(g.cx, g.cy);
      if (g.rot) ctx.rotate(g.rot);
      if (g.flipX) ctx.scale(-1, 1);
      ctx.drawImage(g.sheetImg, g.rec.x, g.rec.y, g.rec.w, g.rec.h, -g.dw * 0.5, -g.dh * 0.5, g.dw, g.dh);
      ctx.restore();
      return true;
    }
    return false;
  }

  function drawHandInkedBuildingWebGL(gl, tx, ty, bld, sx, sy, drawSz, preGeom) {
    var g = preGeom || computeBuildingGeom(tx, ty, bld, sx, sy, drawSz);
    if (g && g.hasAtlas) {
      gl.addShadow('dark', g.cx + drawSz * 0.08, g.cy + drawSz * 0.12, g.halfW * 1.92, g.halfH * 1.84, 0, 0.92);
      gl.addWorldAtlasSprite(g.spriteKey, g.sheetImg, g.rec, g.cx, g.cy, g.dw, g.dh, g.rot || 0, 1, !!g.flipX, g.tint);
      return true;
    }
    return false;
  }

  function drawBasemapPyramidWebGL(gl, cam, viewW, viewH) {
    var bm = shared.basemap;
    if (!bm.ready) return { minAvailZ: -1, fullyLoaded: false };
    var s = cam.tilePx;
    var idealZ = Math.round(Math.log2(Math.max(1e-6, (shared.worldTiles * s) / bm.tileSize)));
    var targetZ = Math.max(bm.minZ, Math.min(bm.maxZ, idealZ));
    var gridN = 1 << targetZ;
    var tileSpanW = shared.worldTiles / gridN;
    var halfW = (viewW * 0.5) / s, halfH = (viewH * 0.5) / s;
    var tx0 = Math.max(0, Math.floor((cam.x - halfW) / tileSpanW));
    var ty0 = Math.max(0, Math.floor((cam.y - halfH) / tileSpanW));
    var tx1 = Math.min(gridN - 1, Math.floor((cam.x + halfW) / tileSpanW));
    var ty1 = Math.min(gridN - 1, Math.floor((cam.y + halfH) / tileSpanW));
    var minAvailZ = 99;
    var fullyLoaded = true;
    for (var ty = ty0; ty <= ty1; ty++) {
      for (var tx = tx0; tx <= tx1; tx++) {
        var availZ = 0, ax = 0, ay = 0;
        for (var cz = targetZ; cz >= 0; cz--) {
          var sh = targetZ - cz;
          var cx = tx >> sh, cy = ty >> sh;
          if (hasBasemapTile(cz, cx, cy)) { availZ = cz; ax = cx; ay = cy; break; }
        }
        if (availZ < minAvailZ) minAvailZ = availZ;
        var targetEntry = requestBasemapTile(availZ, ax, ay);
        var drawZ = availZ, dxT = ax, dyT = ay, drawImg = (targetEntry && targetEntry.loaded) ? targetEntry.img : null;
        if (!drawImg) {
          fullyLoaded = false;
          for (var fz = availZ - 1; fz >= 0; fz--) {
            var fsh = targetZ - fz;
            var fx = tx >> fsh, fy = ty >> fsh;
            var fEnt = bm.cache.get(fz + '/' + fx + '/' + fy);
            if (fEnt && fEnt.loaded) { drawZ = fz; dxT = fx; dyT = fy; drawImg = fEnt.img; break; }
          }
        }
        if (!drawImg) continue;
        var dShift = targetZ - drawZ;
        var subDiv = 1 << dShift;
        var subX = tx - (dxT << dShift);
        var subY = ty - (dyT << dShift);
        var srcSize = (drawImg.naturalWidth || bm.tileSize) / subDiv;
        var srcX = subX * srcSize;
        var srcY = subY * srcSize;
        var dstX = (tx * tileSpanW - cam.x) * s + viewW * 0.5;
        var dstY = (ty * tileSpanW - cam.y) * s + viewH * 0.5;
        var dstSz = tileSpanW * s;
        gl.addBasemapTile(drawImg, drawZ + '/' + dxT + '/' + dyT, srcX, srcY, srcSize, dstX, dstY, dstSz);
      }
    }
    return { minAvailZ: minAvailZ === 99 ? 0 : minAvailZ, fullyLoaded: fullyLoaded };
  }

  // Bake ONE 16×16 terrain+road+river+bridge+pier+wall+fence chunk into an offscreen canvas (uploaded ONCE to GPU VRAM!)
  function bakeStaticTerrainChunk(bctx, baseTx, baseTy, chunkTiles, s) {
    var sz = chunkTiles * s;
    var oxW = -baseTx * s, oyW = -baseTy * s;
    bctx.save();
    bctx.imageSmoothingEnabled = true;

    // 1. Dual-octave aperiodic watercolor meadow base
    var grassImg = shared.tiles.grass;
    var gNat = (grassImg && grassImg.naturalWidth) || 160;
    var grassPat1 = getCachedPattern(bctx, grassImg);
    if (grassPat1 && grassPat1.setTransform && typeof DOMMatrix !== 'undefined') {
      var scG1 = (s * 1.95) / gNat;
      grassPat1.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scG1, scG1));
    }
    bctx.fillStyle = grassPat1 || '#b0ad57';
    bctx.fillRect(0, 0, sz, sz);
    if (grassPat1 && grassPat1.setTransform && typeof DOMMatrix !== 'undefined') {
      var scG2 = (s * 2.71) / gNat;
      grassPat1.setTransform(new DOMMatrix().translate(oxW, oyW).rotate(37).scale(scG2, scG2));
      bctx.save();
      bctx.globalAlpha = 0.48;
      bctx.fillStyle = grassPat1;
      bctx.fillRect(0, 0, sz, sz);
      bctx.restore();
    }

    // 2. Low-frequency bilinear watercolor meadow tonal wash (baked ONCE per chunk!)
    var mwW = chunkTiles + 2, mwH = chunkTiles + 2;
    if (!shared._chunkWashCanvas) shared._chunkWashCanvas = document.createElement('canvas');
    if (shared._chunkWashCanvas.width !== mwW || shared._chunkWashCanvas.height !== mwH) {
      shared._chunkWashCanvas.width = mwW;
      shared._chunkWashCanvas.height = mwH;
    }
    var mctx = shared._chunkWashCanvas.getContext('2d');
    var mImg = mctx.createImageData(mwW, mwH);
    var md = mImg.data;
    for (var myi = 0; myi < mwH; myi++) {
      var mty = baseTy - 1 + myi;
      for (var mxi = 0; mxi < mwW; mxi++) {
        var mtx = baseTx - 1 + mxi;
        var mTone = smoothNoise(mtx, mty, 9.5, 443) * 0.68 + smoothNoise(mtx, mty, 3.8, 557) * 0.32;
        var mi = (myi * mwW + mxi) * 4;
        if (mTone > 0.53) {
          md[mi] = 218; md[mi + 1] = 206; md[mi + 2] = 114;
          md[mi + 3] = Math.min(72, Math.round((mTone - 0.53) * 210));
        } else if (mTone < 0.45) {
          md[mi] = 62; md[mi + 1] = 98; md[mi + 2] = 42;
          md[mi + 3] = Math.min(66, Math.round((0.45 - mTone) * 195));
        } else {
          md[mi + 3] = 0;
        }
      }
    }
    mctx.putImageData(mImg, 0, 0);
    bctx.drawImage(shared._chunkWashCanvas, -s, -s, mwW * s, mwH * s);

    // 3. Single pass over chunk tiles: sand / light port flagstone (G_COBBLE) / farmland / sea + collect overlays, seawalls, walls, fences
    var sandPat = getCachedPattern(bctx, shared.tiles.sand);
    if (sandPat && sandPat.setTransform && typeof DOMMatrix !== 'undefined') {
      var scSd = (s * 1.65) / ((shared.tiles.sand && shared.tiles.sand.naturalWidth) || 160);
      sandPat.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scSd, scSd));
    }
    var cobblePat = getCachedPattern(bctx, shared.tiles.cobble);
    if (cobblePat && cobblePat.setTransform && typeof DOMMatrix !== 'undefined') {
      var scCbG = (s * 1.18) / ((shared.tiles.cobble && shared.tiles.cobble.naturalWidth) || 160);
      cobblePat.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scCbG, scCbG));
    }
    var waterTiles = [], deepTiles = [], cobbleTiles = [], ovTiles = [], walls = [], fences = [];
    for (var ly = 0; ly < chunkTiles; ly++) {
      var ty = baseTy + ly, sy = ly * s;
      for (var lx = 0; lx < chunkTiles; lx++) {
        var tx = baseTx + lx, sx = lx * s;
        var t = sampleTileFull(tx, ty);
        if (t.g === G_SEA || t.g === G_SHALLOW) {
          waterTiles.push(sx, sy);
          if (t.g === G_SEA) deepTiles.push(sx, sy);
        } else if (t.g === G_SAND) {
          bctx.fillStyle = sandPat || '#f2dfa8';
          bctx.fillRect(sx - 0.5, sy - 0.5, s + 1.0, s + 1.0);
        } else if (t.g === G_COBBLE) {
          // Light warm harbor flagstone/ashlar paving (distinctly brighter than dark stone avenues!)
          bctx.fillStyle = cobblePat || '#e2d8c2';
          bctx.fillRect(sx - 0.5, sy - 0.5, s + 1.0, s + 1.0);
          bctx.fillStyle = 'rgba(246, 240, 226, 0.46)';
          bctx.fillRect(sx - 0.5, sy - 0.5, s + 1.0, s + 1.0);
          if (!(t.ov & OV_RIVER)) cobbleTiles.push(tx, ty, sx, sy);
        } else if (t.g === G_FARMLAND) {
          bctx.drawImage(tileImageForGround(t.g), sx, sy, s + 0.6, s + 0.6);
        }
        if (t.ov) {
          if (t.ov & OV_WALL) walls.push(tx, ty, sx, sy);
          if (t.ov & OV_FENCE) fences.push(tx, ty, sx, sy);
          var drawOv = t.ov & ~(OV_WALL | OV_FENCE);
          if (drawOv) ovTiles.push(tx, ty, sx, sy, drawOv);
        }
      }
    }

    // 4. Dual-octave ocean water + watercolor swell
    if (waterTiles.length > 0) {
      bctx.save();
      bctx.beginPath();
      for (var wi = 0; wi < waterTiles.length; wi += 2) {
        bctx.rect(waterTiles[wi] - 0.5, waterTiles[wi + 1] - 0.5, s + 1.0, s + 1.0);
      }
      bctx.clip();
      var seaImg = shared.tiles.sea;
      var seaNat = (seaImg && seaImg.naturalWidth) || 160;
      var seaPat = getCachedPattern(bctx, seaImg);
      if (seaPat && seaPat.setTransform && typeof DOMMatrix !== 'undefined') {
        var scS1 = (s * 2.15) / seaNat;
        seaPat.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scS1, scS1));
        bctx.fillStyle = seaPat;
        bctx.fillRect(0, 0, sz, sz);
        var scS2 = (s * 3.07) / seaNat;
        seaPat.setTransform(new DOMMatrix().translate(oxW, oyW).rotate(31).scale(scS2, scS2));
        bctx.save();
        bctx.globalAlpha = 0.46;
        bctx.fillStyle = seaPat;
        bctx.fillRect(0, 0, sz, sz);
        bctx.restore();
      } else {
        bctx.fillStyle = '#5aa4b4';
        bctx.fillRect(0, 0, sz, sz);
      }
      var swImg = mctx.createImageData(mwW, mwH);
      var swd = swImg.data;
      for (var swy = 0; swy < mwH; swy++) {
        var swty = baseTy - 1 + swy;
        for (var swx = 0; swx < mwW; swx++) {
          var swtx = baseTx - 1 + swx;
          var swTone = smoothNoise(swtx, swty, 8.5, 617) * 0.65 + smoothNoise(swtx, swty, 3.6, 733) * 0.35;
          var swi = (swy * mwW + swx) * 4;
          if (swTone > 0.52) {
            swd[swi] = 152; swd[swi + 1] = 224; swd[swi + 2] = 228;
            swd[swi + 3] = Math.min(62, Math.round((swTone - 0.52) * 190));
          } else if (swTone < 0.46) {
            swd[swi] = 26; swd[swi + 1] = 74; swd[swi + 2] = 104;
            swd[swi + 3] = Math.min(72, Math.round((0.46 - swTone) * 205));
          } else {
            swd[swi + 3] = 0;
          }
        }
      }
      mctx.putImageData(swImg, 0, 0);
      bctx.drawImage(shared._chunkWashCanvas, -s, -s, mwW * s, mwH * s);
      if (deepTiles.length > 0) {
        bctx.fillStyle = 'rgba(24, 68, 98, 0.24)';
        bctx.beginPath();
        for (var di = 0; di < deepTiles.length; di += 2) {
          bctx.rect(deepTiles[di] - 0.5, deepTiles[di + 1] - 0.5, s + 1.0, s + 1.0);
        }
        bctx.fill();
      }
      bctx.restore();
    }

    // 4b. Continuous Harbor Stone Quay Seawall Coping wherever G_COBBLE meets open harbor sea (G_SEA / G_SHALLOW)
    if (cobbleTiles.length > 0) {
      var qThick = Math.max(3.0, s * 0.20);
      var qShad = Math.max(2.2, s * 0.14);
      var qOut = Math.max(1.2, s * 0.032);
      var qHi = Math.max(1.0, s * 0.048);
      bctx.save();
      for (var qi = 0; qi < cobbleTiles.length; qi += 4) {
        var qtx = cobbleTiles[qi], qty = cobbleTiles[qi + 1], qsx = cobbleTiles[qi + 2], qsy = cobbleTiles[qi + 3];
        var wE = sampleTileFull(qtx + 1, qty).g <= G_SHALLOW;
        var wW = sampleTileFull(qtx - 1, qty).g <= G_SHALLOW;
        var wN = sampleTileFull(qtx, qty - 1).g <= G_SHALLOW;
        var wS = sampleTileFull(qtx, qty + 1).g <= G_SHALLOW;
        if (!wE && !wW && !wN && !wS) continue;
        if (wE) {
          bctx.fillStyle = 'rgba(14, 34, 46, 0.36)';
          bctx.fillRect(qsx + s, qsy - 0.5, qShad, s + 1.0);
          bctx.fillStyle = '#7e786d';
          bctx.fillRect(qsx + s - qThick, qsy - 0.5, qThick + 0.5, s + 1.0);
          bctx.fillStyle = '#efe8d6';
          bctx.fillRect(qsx + s - qThick, qsy - 0.5, qHi, s + 1.0);
          bctx.fillStyle = '#2b2723';
          bctx.fillRect(qsx + s - qOut * 0.5, qsy - 0.5, qOut, s + 1.0);
        }
        if (wW) {
          bctx.fillStyle = 'rgba(14, 34, 46, 0.36)';
          bctx.fillRect(qsx - qShad, qsy - 0.5, qShad, s + 1.0);
          bctx.fillStyle = '#7e786d';
          bctx.fillRect(qsx - 0.5, qsy - 0.5, qThick + 0.5, s + 1.0);
          bctx.fillStyle = '#efe8d6';
          bctx.fillRect(qsx + qThick - qHi, qsy - 0.5, qHi, s + 1.0);
          bctx.fillStyle = '#2b2723';
          bctx.fillRect(qsx - qOut * 0.5, qsy - 0.5, qOut, s + 1.0);
        }
        if (wS) {
          bctx.fillStyle = 'rgba(14, 34, 46, 0.38)';
          bctx.fillRect(qsx - 0.5, qsy + s, s + 1.0, qShad);
          bctx.fillStyle = '#7e786d';
          bctx.fillRect(qsx - 0.5, qsy + s - qThick, s + 1.0, qThick + 0.5);
          bctx.fillStyle = '#efe8d6';
          bctx.fillRect(qsx - 0.5, qsy + s - qThick, s + 1.0, qHi);
          bctx.fillStyle = '#2b2723';
          bctx.fillRect(qsx - 0.5, qsy + s - qOut * 0.5, s + 1.0, qOut);
        }
        if (wN) {
          bctx.fillStyle = 'rgba(14, 34, 46, 0.34)';
          bctx.fillRect(qsx - 0.5, qsy - qShad, s + 1.0, qShad);
          bctx.fillStyle = '#7e786d';
          bctx.fillRect(qsx - 0.5, qsy - 0.5, s + 1.0, qThick + 0.5);
          bctx.fillStyle = '#efe8d6';
          bctx.fillRect(qsx - 0.5, qsy + qThick - qHi, s + 1.0, qHi);
          bctx.fillStyle = '#2b2723';
          bctx.fillRect(qsx - 0.5, qsy - qOut * 0.5, s + 1.0, qOut);
        }
      }
      bctx.restore();
    }

    // 5. Rivers, seamless 2-pass packed-earth / forest-soil trails, dark stone avenues, bridges & wooden piers
    var stoneRoadTiles = [];
    var dirtRoadTiles = [];
    for (var oi0 = 0; oi0 < ovTiles.length; oi0 += 5) {
      var oMask0 = ovTiles[oi0 + 4];
      if (oMask0 & OV_ROAD_STONE) {
        stoneRoadTiles.push(ovTiles[oi0], ovTiles[oi0 + 1], ovTiles[oi0 + 2], ovTiles[oi0 + 3]);
      }
      if ((oMask0 & OV_ROAD_DIRT) && !(oMask0 & OV_ROAD_STONE)) {
        dirtRoadTiles.push(ovTiles[oi0], ovTiles[oi0 + 1], ovTiles[oi0 + 2], ovTiles[oi0 + 3], isForestDirtAt(ovTiles[oi0], ovTiles[oi0 + 1]) ? 1 : 0);
      }
      var preOv = oMask0 & ~(OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER);
      if (preOv) drawTileOverlay(bctx, ovTiles[oi0], ovTiles[oi0 + 1], ovTiles[oi0 + 2], ovTiles[oi0 + 3], s, preOv);
    }
    if (dirtRoadTiles.length > 0) {
      var plainDirtPat = shared.dirtTileCanvas ? getCachedPattern(bctx, shared.dirtTileCanvas) : null;
      if (plainDirtPat && plainDirtPat.setTransform && typeof DOMMatrix !== 'undefined') {
        var scDp = (s * 1.65) / (shared.dirtTileCanvas.width || 160);
        plainDirtPat.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scDp, scDp));
      }
      var forestDirtPat = shared.forestDirtTileCanvas ? getCachedPattern(bctx, shared.forestDirtTileCanvas) : plainDirtPat;
      if (forestDirtPat && forestDirtPat !== plainDirtPat && forestDirtPat.setTransform && typeof DOMMatrix !== 'undefined') {
        var scDf = (s * 1.65) / (shared.forestDirtTileCanvas.width || 160);
        forestDirtPat.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scDf, scDf));
      }
      // Pass 5-dirt-a: soft trampled grass-earth shoulder (blends seamlessly into meadow/forest!)
      for (var dri1 = 0; dri1 < dirtRoadTiles.length; dri1 += 5) {
        var dtx1 = dirtRoadTiles[dri1], dty1 = dirtRoadTiles[dri1 + 1], dsx1 = dirtRoadTiles[dri1 + 2], dsy1 = dirtRoadTiles[dri1 + 3], disF1 = dirtRoadTiles[dri1 + 4];
        var dm1 = rawMask8(dtx1, dty1, OV_ROAD_DIRT | OV_ROAD_STONE | OV_BRIDGE | OV_PIER);
        strokeOrganicRoadTile(bctx, dsx1, dsy1, s, dm1, disF1 ? 0.78 : 0.84, disF1 ? 'rgba(54, 46, 26, 0.40)' : 'rgba(84, 68, 42, 0.34)');
      }
      // Pass 5-dirt-b: unified opaque packed-earth / damp forest-humus core (ZERO overlap dark triangles!)
      for (var dri2 = 0; dri2 < dirtRoadTiles.length; dri2 += 5) {
        var dtx2 = dirtRoadTiles[dri2], dty2 = dirtRoadTiles[dri2 + 1], dsx2 = dirtRoadTiles[dri2 + 2], dsy2 = dirtRoadTiles[dri2 + 3], disF2 = dirtRoadTiles[dri2 + 4];
        var dm2 = rawMask8(dtx2, dty2, OV_ROAD_DIRT | OV_ROAD_STONE | OV_BRIDGE | OV_PIER);
        strokeOrganicRoadTile(bctx, dsx2, dsy2, s, dm2, disF2 ? 0.66 : 0.74, (disF2 ? forestDirtPat : plainDirtPat) || (disF2 ? '#685138' : '#8e704a'));
      }
    }
    if (stoneRoadTiles.length > 0) {
      var darkRoadSrc = getDarkCobbleTile() || shared.tiles.cobble;
      var cobPatRoad = darkRoadSrc ? getCachedPattern(bctx, darkRoadSrc) : null;
      if (cobPatRoad && cobPatRoad.setTransform && typeof DOMMatrix !== 'undefined') {
        var scRd = (s * 1.15) / (darkRoadSrc.naturalWidth || darkRoadSrc.width || 160);
        cobPatRoad.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scRd, scRd));
      }
      // Pass 5a: unified opaque outer dark stone curb (ZERO alpha-stacking or tile-border scallops!)
      for (var sri1 = 0; sri1 < stoneRoadTiles.length; sri1 += 4) {
        var rtx1 = stoneRoadTiles[sri1], rty1 = stoneRoadTiles[sri1 + 1], rsx1 = stoneRoadTiles[sri1 + 2], rsy1 = stoneRoadTiles[sri1 + 3];
        var rsm1 = rawMask8(rtx1, rty1, OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER);
        strokeOrganicRoadTile(bctx, rsx1, rsy1, s, rsm1, 0.88, '#5a554c');
      }
      // Pass 5b: unified opaque pre-tinted granite avenue fill (100% uniform 3×3 plazas!)
      for (var sri2 = 0; sri2 < stoneRoadTiles.length; sri2 += 4) {
        var rtx2 = stoneRoadTiles[sri2], rty2 = stoneRoadTiles[sri2 + 1], rsx2 = stoneRoadTiles[sri2 + 2], rsy2 = stoneRoadTiles[sri2 + 3];
        var rsm2 = rawMask8(rtx2, rty2, OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER);
        strokeOrganicRoadTile(bctx, rsx2, rsy2, s, rsm2, 0.82, cobPatRoad || '#8c867a');
      }
    }
    for (var oi1 = 0; oi1 < ovTiles.length; oi1 += 5) {
      var postOv = ovTiles[oi1 + 4] & (OV_BRIDGE | OV_PIER);
      if (postOv) drawTileOverlay(bctx, ovTiles[oi1], ovTiles[oi1 + 1], ovTiles[oi1 + 2], ovTiles[oi1 + 3], s, postOv);
    }

    // 6. Unified seamless stone city walls (with 1-tile neighbor mask8 across chunk boundaries!)
    if (walls.length > 0) {
      var traceChunkWalls = function (oxOff, oyOff) {
        bctx.beginPath();
        for (var wi2 = 0; wi2 < walls.length; wi2 += 4) {
          var wtx = walls[wi2], wty = walls[wi2 + 1], wsx = walls[wi2 + 2], wsy = walls[wi2 + 3];
          var wm8 = rawMask8(wtx, wty, OV_WALL);
          var wcx = wsx + s * 0.5 + oxOff, wcy = wsy + s * 0.5 + oyOff;
          var anyW = false;
          if (wm8 & 1) { bctx.moveTo(wcx, wcy); bctx.lineTo(wcx, wsy + oyOff); anyW = true; }
          if (wm8 & 2) { bctx.moveTo(wcx, wcy); bctx.lineTo(wsx + s + oxOff, wcy); anyW = true; }
          if (wm8 & 4) { bctx.moveTo(wcx, wcy); bctx.lineTo(wcx, wsy + s + oyOff); anyW = true; }
          if (wm8 & 8) { bctx.moveTo(wcx, wcy); bctx.lineTo(wsx + oxOff, wcy); anyW = true; }
          if ((wm8 & 16) && !(wm8 & 1) && !(wm8 & 2)) { bctx.moveTo(wcx, wcy); bctx.lineTo(wsx + s + oxOff, wsy + oyOff); anyW = true; }
          if ((wm8 & 32) && !(wm8 & 4) && !(wm8 & 2)) { bctx.moveTo(wcx, wcy); bctx.lineTo(wsx + s + oxOff, wsy + s + oyOff); anyW = true; }
          if ((wm8 & 64) && !(wm8 & 4) && !(wm8 & 8)) { bctx.moveTo(wcx, wcy); bctx.lineTo(wsx + oxOff, wsy + s + oyOff); anyW = true; }
          if ((wm8 & 128) && !(wm8 & 1) && !(wm8 & 8)) { bctx.moveTo(wcx, wcy); bctx.lineTo(wsx + oxOff, wsy + oyOff); anyW = true; }
          if (!anyW) { bctx.moveTo(wcx, wcy); bctx.lineTo(wcx + 0.1, wcy); }
        }
      };
      var mwThick = s * 0.48;
      bctx.save();
      bctx.lineCap = 'round'; bctx.lineJoin = 'round';
      traceChunkWalls(s * 0.07, s * 0.08);
      bctx.strokeStyle = 'rgba(20, 18, 16, 0.34)'; bctx.lineWidth = mwThick + Math.max(2, s * 0.06); bctx.stroke();
      traceChunkWalls(0, 0);
      bctx.strokeStyle = '#2b2723'; bctx.lineWidth = mwThick + Math.max(2.6, s * 0.055); bctx.stroke();
      var wallPatC = getCachedPattern(bctx, shared.tiles.cobble);
      if (wallPatC && wallPatC.setTransform && typeof DOMMatrix !== 'undefined') {
        var scW2 = (s * 1.1) / ((shared.tiles.cobble && shared.tiles.cobble.naturalWidth) || 160);
        wallPatC.setTransform(new DOMMatrix().translate(oxW, oyW).scale(scW2, scW2));
      }
      bctx.strokeStyle = wallPatC || '#8e8679'; bctx.lineWidth = mwThick; bctx.stroke();
      bctx.strokeStyle = 'rgba(84, 88, 92, 0.42)'; bctx.lineWidth = mwThick; bctx.stroke();
      traceChunkWalls(-s * 0.04, -s * 0.05);
      bctx.strokeStyle = 'rgba(236, 226, 206, 0.36)'; bctx.lineWidth = Math.max(1.2, mwThick * 0.24); bctx.stroke();
      for (var wb = 0; wb < walls.length; wb += 4) {
        var btx = walls[wb], bty = walls[wb + 1], bsx = walls[wb + 2], bsy = walls[wb + 3];
        var bwm = rawMask8(btx, bty, OV_WALL);
        var hasDiagB = ((bwm & 16) && !(bwm & 1) && !(bwm & 2)) ||
          ((bwm & 32) && !(bwm & 4) && !(bwm & 2)) ||
          ((bwm & 64) && !(bwm & 4) && !(bwm & 8)) ||
          ((bwm & 128) && !(bwm & 1) && !(bwm & 8));
        if (hasDiagB || (bwm & 15) === 5 || (bwm & 15) === 10) continue;
        var bw = s * 0.56, bx0 = bsx + s * 0.5 - bw * 0.5, by0 = bsy + s * 0.5 - bw * 0.5;
        bctx.save();
        bctx.beginPath(); bctx.rect(bx0, by0, bw, bw); bctx.clip();
        bctx.drawImage(shared.tiles.cobble, bsx, bsy, s + 0.6, s + 0.6);
        bctx.fillStyle = 'rgba(78, 82, 88, 0.44)'; bctx.fillRect(bx0, by0, bw, bw);
        bctx.restore();
        bctx.strokeStyle = '#2b2723'; bctx.lineWidth = Math.max(1.2, s * 0.02); bctx.strokeRect(bx0, by0, bw, bw);
        var iPad = bw * 0.16;
        bctx.strokeStyle = 'rgba(232, 224, 210, 0.42)'; bctx.lineWidth = Math.max(0.8, s * 0.012);
        bctx.strokeRect(bx0 + iPad, by0 + iPad, bw - iPad * 2, bw - iPad * 2);
      }
      bctx.restore();
    }

    // 7. Unified wooden farm fences
    if (fences.length > 0) {
      var traceChunkFences = function (oxOff, oyOff) {
        bctx.beginPath();
        for (var fi = 0; fi < fences.length; fi += 4) {
          var ftx = fences[fi], fty = fences[fi + 1], fsx = fences[fi + 2], fsy = fences[fi + 3];
          var fm8 = rawMask8(ftx, fty, OV_FENCE);
          var fcx = fsx + s * 0.5 + oxOff, fcy = fsy + s * 0.5 + oyOff;
          var anyF = false;
          if (fm8 & 1) { bctx.moveTo(fcx, fcy); bctx.lineTo(fcx, fsy + oyOff); anyF = true; }
          if (fm8 & 2) { bctx.moveTo(fcx, fcy); bctx.lineTo(fsx + s + oxOff, fcy); anyF = true; }
          if (fm8 & 4) { bctx.moveTo(fcx, fcy); bctx.lineTo(fcx, fsy + s + oyOff); anyF = true; }
          if (fm8 & 8) { bctx.moveTo(fcx, fcy); bctx.lineTo(fsx + oxOff, fcy); anyF = true; }
          if ((fm8 & 16) && !(fm8 & 1) && !(fm8 & 2)) { bctx.moveTo(fcx, fcy); bctx.lineTo(fsx + s + oxOff, fsy + oyOff); anyF = true; }
          if ((fm8 & 32) && !(fm8 & 4) && !(fm8 & 2)) { bctx.moveTo(fcx, fcy); bctx.lineTo(fsx + s + oxOff, fsy + s + oyOff); anyF = true; }
          if ((fm8 & 64) && !(fm8 & 4) && !(fm8 & 8)) { bctx.moveTo(fcx, fcy); bctx.lineTo(fsx + oxOff, fsy + s + oyOff); anyF = true; }
          if ((fm8 & 128) && !(fm8 & 1) && !(fm8 & 8)) { bctx.moveTo(fcx, fcy); bctx.lineTo(fsx + oxOff, fsy + oyOff); anyF = true; }
          if (!anyF) { bctx.moveTo(fcx, fcy); bctx.lineTo(fcx + 0.1, fcy); }
        }
      };
      var mfThick = Math.max(2.4, s * 0.16);
      bctx.save();
      bctx.lineCap = 'round'; bctx.lineJoin = 'round';
      traceChunkFences(s * 0.03, s * 0.04);
      bctx.strokeStyle = 'rgba(20, 16, 10, 0.28)'; bctx.lineWidth = mfThick + Math.max(1.5, s * 0.03); bctx.stroke();
      traceChunkFences(0, 0);
      bctx.strokeStyle = '#3e2a16'; bctx.lineWidth = mfThick + Math.max(1.8, s * 0.035); bctx.stroke();
      bctx.strokeStyle = '#9a7144'; bctx.lineWidth = mfThick; bctx.stroke();
      bctx.strokeStyle = 'rgba(218, 184, 134, 0.42)'; bctx.lineWidth = Math.max(0.8, mfThick * 0.28); bctx.stroke();
      var prM = Math.max(2.2, s * 0.068);
      bctx.fillStyle = '#6c4a28'; bctx.strokeStyle = '#2d1c0c'; bctx.lineWidth = Math.max(0.9, s * 0.012);
      for (var fp = 0; fp < fences.length; fp += 4) {
        bctx.beginPath(); bctx.arc(fences[fp + 2] + s * 0.5, fences[fp + 3] + s * 0.5, prM, 0, Math.PI * 2); bctx.fill(); bctx.stroke();
      }
      bctx.restore();
    }
    bctx.restore();
  }

  // 2D Chunk-Baked Fallback Cache (16×16 tiles @ 64px/tile = 1024×1024, LRU 36 chunks)
  // Guarantees 60 FPS even on software-rendered / legacy devices without hardware WebGL2!
  var fallbackChunkCache = new Map();
  var FALLBACK_CHUNK_TILES = 16;
  var FALLBACK_CHUNK_PX = 64;
  function drawMicroTerrainChunks2D(ctx, cam, viewW, viewH, tx0, ty0, tx1, ty1, alpha) {
    var s = cam.tilePx;
    var cx0 = Math.floor(tx0 / FALLBACK_CHUNK_TILES), cy0 = Math.floor(ty0 / FALLBACK_CHUNK_TILES);
    var cx1 = Math.floor(tx1 / FALLBACK_CHUNK_TILES), cy1 = Math.floor(ty1 / FALLBACK_CHUNK_TILES);
    var baked = 0;
    ctx.save();
    if (alpha < 0.999) ctx.globalAlpha *= alpha;
    ctx.imageSmoothingEnabled = true;
    for (var cy = cy0; cy <= cy1; cy++) {
      for (var cx = cx0; cx <= cx1; cx++) {
        var key = cx + ',' + cy;
        var c = fallbackChunkCache.get(key);
        if (c) {
          fallbackChunkCache.delete(key);
          fallbackChunkCache.set(key, c);
        } else if (baked < 2) {
          baked++;
          c = document.createElement('canvas');
          c.width = FALLBACK_CHUNK_TILES * FALLBACK_CHUNK_PX;
          c.height = FALLBACK_CHUNK_TILES * FALLBACK_CHUNK_PX;
          bakeStaticTerrainChunk(c.getContext('2d'), cx * FALLBACK_CHUNK_TILES, cy * FALLBACK_CHUNK_TILES, FALLBACK_CHUNK_TILES, FALLBACK_CHUNK_PX);
          fallbackChunkCache.set(key, c);
          if (fallbackChunkCache.size > 36) {
            fallbackChunkCache.delete(fallbackChunkCache.keys().next().value);
          }
        }
        if (!c) continue;
        var sx = (cx * FALLBACK_CHUNK_TILES - cam.x) * s + viewW * 0.5;
        var sy = (cy * FALLBACK_CHUNK_TILES - cam.y) * s + viewH * 0.5;
        var sz = FALLBACK_CHUNK_TILES * s;
        ctx.drawImage(c, sx - 0.3, sy - 0.3, sz + 0.6, sz + 0.6);
      }
    }
    ctx.restore();
  }

  function drawHarborLandmarksAndShipsWebGL(gl, cam, viewW, viewH) {
    var ha = shared.handAtlas;
    if (!ha || !ha.buildingsImg || !ha.meta) return;
    var s = cam.tilePx;
    if (s < 4.0) return;
    var items = [];
    var wgh = shared.townBySlug.get('white_gull_harbor');
    if (wgh) {
      items.push(
        { key: 'ship_merchant', tx: wgh.tile[0] + 18.8, ty: wgh.tile[1] - 5.8, sizeTiles: 3.1, rot: 0.04 },
        { key: 'ship_barge', tx: wgh.tile[0] + 22.8, ty: wgh.tile[1] + 14.6, sizeTiles: 2.3, rot: -0.06 }
      );
    }
    var gtp = shared.townBySlug.get('gull_tail_port');
    if (gtp) {
      // Coastal fishing port ONLY: small fishing/salt barges (NO ocean-going ship_merchant)
      items.push(
        { key: 'ship_barge', tx: gtp.tile[0] + 5.3, ty: gtp.tile[1] + 15.8, sizeTiles: 2.15, rot: 0.14 },
        { key: 'ship_barge', tx: gtp.tile[0] - 4.1, ty: gtp.tile[1] + 16.0, sizeTiles: 2.05, rot: -0.10 }
      );
    }
    var wsf = shared.townBySlug.get('west_strait_ferry');
    if (wsf) {
      // West coast intra-island barge & fishing port ONLY (moored right beside the over-water wooden piers)
      items.push(
        { key: 'ship_barge', tx: wsf.tile[0] - 21.0, ty: wsf.tile[1] + 5.2, sizeTiles: 1.95, rot: 1.50 },
        { key: 'ship_barge', tx: wsf.tile[0] - 22.3, ty: wsf.tile[1] - 3.0, sizeTiles: 2.25, rot: 1.56 }
      );
    }
    var ncb = shared.townBySlug.get('north_cape_beacon');
    if (ncb) {
      items.push({ key: 'ship_barge', tx: ncb.tile[0] + 3.6, ty: ncb.tile[1] - 15.8, sizeTiles: 2.4, rot: -0.12 });
    }
    var spanW = (viewW * 0.5) / s + 34;
    var spanH = (viewH * 0.5) / s + 34;
    if (shared.world && Array.isArray(shared.world.towns)) {
      for (var dti = 0; dti < shared.world.towns.length; dti++) {
        var dt = shared.world.towns[dti];
        if (Math.abs(dt.tile[0] - cam.x) > spanW || Math.abs(dt.tile[1] - cam.y) > spanH) continue;
        var dbp = shared.townBlueprints.get(dt.slug);
        if (!dbp) { dbp = buildTownBlueprint(dt); shared.townBlueprints.set(dt.slug, dbp); }
        if (dbp && Array.isArray(dbp.decorProps)) {
          for (var dpi = 0; dpi < dbp.decorProps.length; dpi++) items.push(dbp.decorProps[dpi]);
        }
      }
      for (var rwi = 0; rwi < shared.world.towns.length; rwi++) {
        var rwt = shared.world.towns[rwi];
        if (rwt.major || !rwt.has_port || !rwt.coast_dir || rwt.coast_dir === 'none') continue;
        if (Math.abs(rwt.tile[0] - cam.x) > spanW || Math.abs(rwt.tile[1] - cam.y) > spanH) continue;
        var rpdx = rwt.coast_dir === 'east' ? 1 : (rwt.coast_dir === 'west' ? -1 : 0);
        var rpdy = rwt.coast_dir === 'south' ? 1 : (rwt.coast_dir === 'north' ? -1 : 0);
        var btx = rwt.tile[0] + rpdx * 10.5 + rpdy * 2.2;
        var bty = rwt.tile[1] + rpdy * 10.5 - rpdx * 2.2;
        var bCls = sampleTerrainAtTile(Math.round(btx), Math.round(bty)).cls;
        if (bCls !== LUT_SHALLOW_SEA && bCls !== LUT_DEEP_SEA) continue;
        items.push({ key: 'ship_barge', tx: btx, ty: bty, sizeTiles: 2.1, rot: rpdx !== 0 ? 0.08 : 1.50 });
      }
    }
    var specialSites = getSpecialSitesList();
    for (var ssi = 0; ssi < specialSites.length; ssi++) {
      var site = specialSites[ssi];
      if (Math.abs(site.tx - cam.x) > spanW || Math.abs(site.ty - cam.y) > spanH) continue;
      var clX = (site.tx - cam.x) * s + viewW * 0.5;
      var clY = (site.ty - cam.y) * s + viewH * 0.5;
      gl.addSiteClearing(site.kind === 'coal_pit', clX, clY, 9.2 * s);
      var siteItemsGL = getSpecialSiteDecorItems(site);
      for (var sigi = 0; sigi < siteItemsGL.length; sigi++) items.push(siteItemsGL[sigi]);
    }
    for (var i = 0; i < items.length; i++) {
      var it = items[i];
      var rec = ha.meta[it.key];
      var img = resolveAtlasSheetImg(rec);
      if (!rec || !img) continue;
      var sx = (it.tx - cam.x) * s + viewW * 0.5;
      var sy = (it.ty - cam.y) * s + viewH * 0.5;
      var dw = it.sizeTiles * s;
      var dh = dw * (rec.h / Math.max(1, rec.w));
      if (sx < -dw || sx > viewW + dw || sy < -dh || sy > viewH + dh) continue;
      if (!it.noOvalShadow) {
        gl.addShadow('dark', sx + dw * 0.04, sy + dh * 0.14, dw * 0.90, dh * 0.74, it.rot || 0, 0.85);
      }
      gl.addWorldAtlasSprite(it.key, img, rec, sx, sy, dw, dh, it.rot || 0, 1);
    }
  }

  function drawHarborLandmarksAndShips(ctx, cam, viewW, viewH) {
    var ha = shared.handAtlas;
    if (!ha || !ha.buildingsImg || !ha.meta) return;
    var s = cam.tilePx;
    if (s < 4.0) return;
    var items = [];
    var wgh = shared.townBySlug.get('white_gull_harbor');
    if (wgh) {
      items.push(
        { key: 'ship_merchant', tx: wgh.tile[0] + 18.8, ty: wgh.tile[1] - 5.8, sizeTiles: 3.1, rot: 0.04 },
        { key: 'ship_barge', tx: wgh.tile[0] + 22.8, ty: wgh.tile[1] + 14.6, sizeTiles: 2.3, rot: -0.06 }
      );
    }
    var gtp = shared.townBySlug.get('gull_tail_port');
    if (gtp) {
      // Coastal fishing port ONLY: small fishing/salt barges (NO ocean-going ship_merchant)
      items.push(
        { key: 'ship_barge', tx: gtp.tile[0] + 5.3, ty: gtp.tile[1] + 15.8, sizeTiles: 2.15, rot: 0.14 },
        { key: 'ship_barge', tx: gtp.tile[0] - 4.1, ty: gtp.tile[1] + 16.0, sizeTiles: 2.05, rot: -0.10 }
      );
    }
    var wsf = shared.townBySlug.get('west_strait_ferry');
    if (wsf) {
      // West coast intra-island barge & fishing port ONLY (moored right beside the over-water wooden piers)
      items.push(
        { key: 'ship_barge', tx: wsf.tile[0] - 21.0, ty: wsf.tile[1] + 5.2, sizeTiles: 1.95, rot: 1.50 },
        { key: 'ship_barge', tx: wsf.tile[0] - 22.3, ty: wsf.tile[1] - 3.0, sizeTiles: 2.25, rot: 1.56 }
      );
    }
    var ncb = shared.townBySlug.get('north_cape_beacon');
    if (ncb) {
      // Lighthouse & watchtower are placed on the rocky headlands via buildNorthCapeBeaconBlueprint decorProps
      items.push(
        { key: 'ship_barge', tx: ncb.tile[0] + 3.6, ty: ncb.tile[1] - 15.8, sizeTiles: 2.4, rot: -0.12 }
      );
    }
    // Regional settlement decor props (drydocks, fish racks, cranes, fountains, campfires, windmills, watchtowers)
    var spanW = (viewW * 0.5) / s + 34;
    var spanH = (viewH * 0.5) / s + 34;
    if (shared.world && Array.isArray(shared.world.towns)) {
      for (var dti = 0; dti < shared.world.towns.length; dti++) {
        var dt = shared.world.towns[dti];
        if (Math.abs(dt.tile[0] - cam.x) > spanW || Math.abs(dt.tile[1] - cam.y) > spanH) continue;
        var dbp = shared.townBlueprints.get(dt.slug);
        if (!dbp) {
          dbp = buildTownBlueprint(dt);
          shared.townBlueprints.set(dt.slug, dbp);
        }
        if (dbp && Array.isArray(dbp.decorProps)) {
          for (var dpi = 0; dpi < dbp.decorProps.length; dpi++) {
            items.push(dbp.decorProps[dpi]);
          }
        }
      }
    }
    // Moored fishing boats at rural coastal wharves ONLY when the berth tile is verified open sea water!
    if (shared.world && Array.isArray(shared.world.towns)) {
      for (var rwi = 0; rwi < shared.world.towns.length; rwi++) {
        var rwt = shared.world.towns[rwi];
        if (rwt.major || !rwt.has_port || !rwt.coast_dir || rwt.coast_dir === 'none') continue;
        var rpdx = rwt.coast_dir === 'east' ? 1 : (rwt.coast_dir === 'west' ? -1 : 0);
        var rpdy = rwt.coast_dir === 'south' ? 1 : (rwt.coast_dir === 'north' ? -1 : 0);
        var rTip = 10.5;
        var btx = rwt.tile[0] + rpdx * rTip + rpdy * 2.2;
        var bty = rwt.tile[1] + rpdy * rTip - rpdx * 2.2;
        var bCls = sampleTerrainAtTile(Math.round(btx), Math.round(bty)).cls;
        if (bCls !== LUT_SHALLOW_SEA && bCls !== LUT_DEEP_SEA) continue;
        items.push({
          key: 'ship_barge',
          tx: btx,
          ty: bty,
          sizeTiles: 2.1,
          rot: rpdx !== 0 ? 0.08 : 1.50,
        });
      }
    }
    // Special wilderness landmarks: 5 sealed plague ruins + #4529 collapsed coal-mine sinkhole + live bandit camps (NEVER empty blank grass!)
    var specialSites = getSpecialSitesList();
    for (var ssi = 0; ssi < specialSites.length; ssi++) {
      var site = specialSites[ssi];
      if (Math.abs(site.tx - cam.x) > spanW || Math.abs(site.ty - cam.y) > spanH) continue;
      // Soft packed-earth / coal-slag clearing under ruins, sinkhole & bandit camps
      var clX = (site.tx - cam.x) * s + viewW * 0.5;
      var clY = (site.ty - cam.y) * s + viewH * 0.5;
      var clR = 4.6 * s;
      ctx.save();
      var gClr = ctx.createRadialGradient(clX, clY, clR * 0.18, clX, clY, clR);
      if (site.kind === 'coal_pit') {
        gClr.addColorStop(0, 'rgba(62, 56, 52, 0.72)');
        gClr.addColorStop(0.6, 'rgba(132, 122, 104, 0.45)');
        gClr.addColorStop(1, 'rgba(132, 122, 104, 0)');
      } else {
        gClr.addColorStop(0, site.kind === 'camp' ? 'rgba(182, 152, 108, 0.68)' : 'rgba(168, 154, 124, 0.58)');
        gClr.addColorStop(1, 'rgba(168, 154, 124, 0)');
      }
      ctx.fillStyle = gClr;
      ctx.beginPath(); ctx.arc(clX, clY, clR, 0, Math.PI * 2); ctx.fill();
      if (site.kind === 'coal_pit') {
        // Sunken jagged rocky coal-mine collapse crater with stepped ledge & broken timber bracing
        var tracePit2D = function (rx, ry, sd) {
          ctx.beginPath();
          for (var pi = 0; pi <= 20; pi++) {
            var pa = (pi / 20) * Math.PI * 2;
            var pw = 1 + Math.sin(pa * 3 + sd) * 0.10 + Math.cos(pa * 5 - sd * 1.3) * 0.06;
            var ppx = clX + Math.cos(pa) * rx * pw;
            var ppy = clY + Math.sin(pa) * ry * pw;
            if (pi === 0) ctx.moveTo(ppx, ppy); else ctx.lineTo(ppx, ppy);
          }
          ctx.closePath();
        };
        tracePit2D(s * 1.32, s * 1.02, 0.4);
        ctx.fillStyle = 'rgba(72, 64, 54, 0.78)'; ctx.fill();
        ctx.strokeStyle = 'rgba(136, 124, 104, 0.58)'; ctx.lineWidth = Math.max(1.4, s * 0.07); ctx.stroke();
        tracePit2D(s * 0.98, s * 0.76, 1.1);
        ctx.fillStyle = 'rgba(34, 30, 26, 0.88)'; ctx.fill();
        tracePit2D(s * 0.62, s * 0.46, 2.0);
        ctx.fillStyle = 'rgba(14, 12, 11, 0.94)'; ctx.fill();
        ctx.strokeStyle = '#6c5238'; ctx.lineWidth = Math.max(1.5, s * 0.08); ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(clX - s * 0.96, clY - s * 0.62); ctx.lineTo(clX + s * 0.82, clY - s * 0.72);
        ctx.moveTo(clX - s * 0.86, clY + s * 0.56); ctx.lineTo(clX + s * 0.70, clY + s * 0.68);
        ctx.moveTo(clX - s * 0.74, clY - s * 0.78); ctx.lineTo(clX - s * 0.62, clY + s * 0.72);
        ctx.stroke();
      }
      ctx.restore();
      var siteItems2D = getSpecialSiteDecorItems(site);
      for (var si2d = 0; si2d < siteItems2D.length; si2d++) items.push(siteItems2D[si2d]);
    }
    ctx.save();
    ctx.imageSmoothingEnabled = true;
    for (var i = 0; i < items.length; i++) {
      var it = items[i];
      var rec = ha.meta[it.key];
      var img = resolveAtlasSheetImg(rec);
      if (!rec || !img) continue;
      var sx = (it.tx - cam.x) * s + viewW * 0.5;
      var sy = (it.ty - cam.y) * s + viewH * 0.5;
      var dw = it.sizeTiles * s;
      var dh = dw * (rec.h / Math.max(1, rec.w));
      if (sx < -dw || sx > viewW + dw || sy < -dh || sy > viewH + dh) continue;
      ctx.save();
      ctx.translate(sx, sy);
      if (it.rot) ctx.rotate(it.rot);
      if (!it.noOvalShadow) {
        ctx.fillStyle = 'rgba(18, 42, 52, 0.24)';
        ctx.beginPath();
        ctx.ellipse(dw * 0.04, dh * 0.14, dw * 0.44, dh * 0.36, 0, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.drawImage(img, rec.x, rec.y, rec.w, rec.h, -dw * 0.5, -dh * 0.5, dw, dh);
      ctx.restore();
    }
    ctx.restore();
  }

  function isInsideSettlementOrSea(tx, ty) {
    var cls = sampleTerrainAtTile(Math.round(tx), Math.round(ty)).cls;
    if (cls === LUT_DEEP_SEA || cls === LUT_SHALLOW_SEA) return true;
    var near = findNearbyTowns(tx, ty);
    for (var i = 0; i < near.length; i++) {
      var tw = near[i];
      var cx = tw.tile[0], cy = tw.tile[1];
      if (tw.slug === 'white_gull_harbor') {
        if (tx >= cx - 32.5 && tx <= cx + 25.5 && ty >= cy - 18.5 && ty <= cy + 19.5) return true;
      } else if (tw.slug === 'gull_tail_port') {
        if (tx >= cx - 16.5 && tx <= cx + 16.5 && ty >= cy - 13.5 && ty <= cy + 19.5) return true;
      } else if (tw.slug === 'west_strait_ferry') {
        if (tx >= cx - 23.5 && tx <= cx + 12.5 && ty >= cy - 14.5 && ty <= cy + 14.5) return true;
      } else if (tw.slug === 'greypine_post') {
        if (Math.hypot(tx - cx, ty - cy) <= 14.5) return true;
      } else if (tw.slug === 'north_cape_beacon') {
        if (tx >= cx - 13.5 && tx <= cx + 13.5 && ty >= cy - 20.5 && ty <= cy + 11.5) return true;
      } else if (tw.major) {
        if (Math.abs(tx - cx) <= 15.2 && Math.abs(ty - cy) <= 13.2) return true;
      } else {
        var tName = tw.name || '';
        var isKeep = !tw.has_port && !/[灣塢濱]/.test(tName) && (tw.walled || /[堡寨哨崖石]/.test(tName));
        if (isKeep) {
          var kr2 = Math.max(1, tw.roof_count || 1) <= 5 ? 5 : 6;
          var kdx2 = Math.abs(tx - cx), kdy2 = Math.abs(ty - cy);
          // Clip strictly inside the octagonal stone walls so wilderness trails connect right up to the south keep gate!
          if (kdx2 <= kr2 + 0.35 && kdy2 <= kr2 + 0.35 && (kdx2 + kdy2) <= (kr2 === 5 ? 7.35 : 9.35)) {
            if (!(kdx2 <= 1.2 && ty >= cy + kr2 - 0.4)) return true;
          }
        } else {
          // Tight organic clip matching actual rural village lanes so inter-town trails meet village lane ends cleanly
          if (Math.hypot((tx - cx) / 5.5, (ty - cy) / 4.8) <= 1.0) return true;
          var isFarmstead = !tw.has_port && !tw.walled && !/[灣塢濱堡寨哨崖石林松炭橡煤橋溪河泉谷集]/.test(tName);
          if (isFarmstead) {
            var fx2 = (tw.cell_id % 2 === 0) ? 1 : -1;
            var fy2 = (tw.cell_id % 3 === 0) ? 1 : -1;
            var fbx = cx + (fx2 > 0 ? 4 : -9);
            var fby = cy + (fy2 > 0 ? 1 : -5);
            // Keep cart ruts out of the fenced wheat field while letting roads reach the village entrance!
            if (tx >= fbx - 0.6 && tx <= fbx + 5.6 && ty >= fby - 0.6 && ty <= fby + 4.6) return true;
          }
        }
      }
    }
    return false;
  }

  function setTreadTraces(rawList) {
    if (!Array.isArray(rawList) || !shared.world) return;
    var sig = JSON.stringify(rawList);
    if (sig === shared._lastTreadSig) return;
    shared._lastTreadSig = sig;
    var traces = [];
    var buckets = new Map();
    var B = 128;
    for (var i = 0; i < rawList.length; i++) {
      var r = rawList[i];
      if (!Array.isArray(r) || r.length < 5) continue;
      var heat = Number(r[4]) || 0;
      if (heat < 14) continue;
      var p0 = azToTile([Number(r[0]), Number(r[1])]);
      var p1 = azToTile([Number(r[2]), Number(r[3])]);
      if (!p0 || !p1) continue;
      var ax = p0[0], ay = p0[1], bx = p1[0], by = p1[1];
      var dist = Math.hypot(bx - ax, by - ay);
      if (dist < 0.5 || dist > 6000) continue;
      // Subdivide long wild segments into gently curved organic footsteps/hoofprints path
      var steps = Math.max(2, Math.min(18, Math.ceil(dist / 28)));
      var nx = -(by - ay) / dist, ny = (bx - ax) / dist;
      var wobbleAmp = Math.min(4.5, dist * 0.035);
      var seed = Math.round(ax * 7 + ay * 13 + bx * 19 + by * 23);
      var rawPts = [];
      for (var k = 0; k <= steps; k++) {
        var t = k / steps;
        var env = Math.sin(t * Math.PI);
        var w = env * wobbleAmp * (Math.sin(t * Math.PI * 2 + (seed % 17)) * 0.55 + (hash2(seed, k, 919) - 0.5) * 0.9);
        rawPts.push([ax + (bx - ax) * t + nx * w, ay + (by - ay) * t + ny * w]);
      }

      // Clip wild tracks strictly OUTSIDE town/village walls, yards, houses & sea so cart ruts never slice under roofs!
      var runs = [];
      var curRun = [];
      for (var si = 0; si < rawPts.length - 1; si++) {
        var pa = rawPts[si], pb = rawPts[si + 1];
        var segLen = Math.hypot(pb[0] - pa[0], pb[1] - pa[1]);
        var subN = Math.max(1, Math.min(48, Math.ceil(segLen / 1.2)));
        for (var j = (si === 0 ? 0 : 1); j <= subN; j++) {
          var u = j / subN;
          var px = pa[0] + (pb[0] - pa[0]) * u;
          var py = pa[1] + (pb[1] - pa[1]) * u;
          if (isInsideSettlementOrSea(px, py)) {
            if (curRun.length >= 2) runs.push(curRun);
            curRun = [];
          } else {
            curRun.push([px, py]);
          }
        }
      }
      if (curRun.length >= 2) runs.push(curRun);

      for (var ri = 0; ri < runs.length; ri++) {
        var pts = runs[ri];
        var minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
        var runLen = 0;
        for (var pi = 0; pi < pts.length; pi++) {
          var pt = pts[pi];
          if (pt[0] < minX) minX = pt[0];
          if (pt[0] > maxX) maxX = pt[0];
          if (pt[1] < minY) minY = pt[1];
          if (pt[1] > maxY) maxY = pt[1];
          if (pi > 0) runLen += Math.hypot(pt[0] - pts[pi - 1][0], pt[1] - pts[pi - 1][1]);
        }
        if (runLen < 1.5) continue;
        var segObj = { pts: pts, heat: heat, minX: minX - 4, maxX: maxX + 4, minY: minY - 4, maxY: maxY + 4 };
        traces.push(segObj);
        var gx0 = Math.floor(segObj.minX / B), gx1 = Math.floor(segObj.maxX / B);
        var gy0 = Math.floor(segObj.minY / B), gy1 = Math.floor(segObj.maxY / B);
        for (var gy = gy0; gy <= gy1; gy++) {
          for (var gx = gx0; gx <= gx1; gx++) {
            var bk = gx + ',' + gy;
            var arr = buckets.get(bk);
            if (!arr) { arr = []; buckets.set(bk, arr); }
            arr.push(segObj);
          }
        }
      }
    }
    shared.treadTraces = traces;
    shared.treadBuckets = buckets;
  }

  function findNearestSeaTile(tx, ty, cacheKey) {
    if (cacheKey && shared.bargeSeaAnchorCache.has(cacheKey)) {
      return shared.bargeSeaAnchorCache.get(cacheKey);
    }
    var rx = Math.round(tx), ry = Math.round(ty);
    var c0 = sampleTerrainAtTile(rx, ry).cls;
    if (c0 === LUT_SHALLOW_SEA || c0 === LUT_DEEP_SEA) {
      var res0 = [tx, ty];
      if (cacheKey && shared.bargeSeaAnchorCache.size < 2048) shared.bargeSeaAnchorCache.set(cacheKey, res0);
      return res0;
    }
    // Spiral search outward in 16 radial directions up to 2400 tiles (~12km) to anchor coastal barges strictly on real ocean water!
    var step = 12;
    for (var rad = step; rad <= 2600; rad += (rad < 200 ? 12 : (rad < 800 ? 32 : 72))) {
      var dirs = rad < 120 ? 16 : 24;
      for (var d = 0; d < dirs; d++) {
        var ang = (d / dirs) * Math.PI * 2;
        var sx = Math.round(rx + Math.cos(ang) * rad);
        var sy = Math.round(ry + Math.sin(ang) * rad);
        if (sx < 8 || sy < 8 || sx >= shared.worldTiles - 8 || sy >= shared.worldTiles - 8) continue;
        var cls = sampleTerrainAtTile(sx, sy).cls;
        if (cls === LUT_SHALLOW_SEA || cls === LUT_DEEP_SEA) {
          // Push 14 tiles further into open water so the hull floats cleanly offshore instead of beaching on surf
          var outX = sx + Math.cos(ang) * 14;
          var outY = sy + Math.sin(ang) * 14;
          var outCls = sampleTerrainAtTile(Math.round(outX), Math.round(outY)).cls;
          var finalPt = (outCls === LUT_SHALLOW_SEA || outCls === LUT_DEEP_SEA) ? [outX, outY] : [sx, sy];
          if (cacheKey && shared.bargeSeaAnchorCache.size < 2048) shared.bargeSeaAnchorCache.set(cacheKey, finalPt);
          return finalPt;
        }
      }
    }
    var fallback = [tx, ty];
    if (cacheKey && shared.bargeSeaAnchorCache.size < 2048) shared.bargeSeaAnchorCache.set(cacheKey, fallback);
    return fallback;
  }

  function resolveVehicleAnchor(mode, nodeId, pos) {
    var pt = resolveNodeAnchor(nodeId, pos);
    if (!pt) return null;
    if (mode === 'barge') {
      return findNearestSeaTile(pt[0], pt[1], nodeId || (Math.round(pt[0]) + ',' + Math.round(pt[1])));
    }
    return pt;
  }

  function setLiveVehicles(rawList) {
    if (!Array.isArray(rawList) || !shared.world) return;
    var now = performance.now();
    var seenIds = new Set();
    for (var i = 0; i < rawList.length; i++) {
      var r = rawList[i];
      if (!r || !r.vehicle_id || !Array.isArray(r.pos)) continue;
      var vid = String(r.vehicle_id);
      seenIds.add(vid);
      var pt = resolveVehicleAnchor(r.mode, r.node_id, r.pos);
      var nextPt = (r.next_node_id || Array.isArray(r.next_pos))
        ? resolveVehicleAnchor(r.mode, r.next_node_id, r.next_pos || r.pos)
        : pt;
      if (!pt) continue;
      var tx = pt[0], ty = pt[1];
      var ntx = nextPt ? nextPt[0] : tx, nty = nextPt ? nextPt[1] : ty;
      var heading = (Math.hypot(ntx - tx, nty - ty) > 0.05) ? Math.atan2(nty - ty, ntx - tx) : 0;
      var existing = shared.liveVehicles.get(vid);
      if (existing) {
        var targetMoved = Math.hypot(tx - existing.toTx, ty - existing.toTy);
        if (targetMoved >= 0.05) {
          var curPos = sampleVehicleTilePos(existing, now);
          var moved = Math.hypot(tx - curPos[0], ty - curPos[1]);
          if (moved > 0.25 && moved < 18000) {
            existing.fromTx = curPos[0];
            existing.fromTy = curPos[1];
            existing.toTx = tx;
            existing.toTy = ty;
            existing.moveStart = now;
            existing.moveDur = 2400;
            existing.heading = Math.atan2(ty - curPos[1], tx - curPos[0]);
          } else {
            existing.fromTx = tx;
            existing.fromTy = ty;
            existing.toTx = tx;
            existing.toTy = ty;
            existing.moveStart = now;
            existing.moveDur = 0;
            if (Math.hypot(ntx - tx, nty - ty) > 0.05) existing.heading = heading;
          }
        } else if (existing.moveDur === 0 && Math.hypot(ntx - tx, nty - ty) > 0.05) {
          existing.heading = heading;
        }
        existing.raw = r;
      } else {
        shared.liveVehicles.set(vid, {
          id: vid,
          fromTx: tx,
          fromTy: ty,
          toTx: tx,
          toTy: ty,
          moveStart: now,
          moveDur: 0,
          heading: heading,
          raw: r,
        });
      }
    }
    shared.liveVehicles.forEach(function (_, k) {
      if (!seenIds.has(k)) shared.liveVehicles.delete(k);
    });
  }

  function sampleVehicleTilePos(ve, now) {
    if (!ve.moveDur || ve.moveDur <= 0) return [ve.toTx, ve.toTy];
    var t = (now - ve.moveStart) / ve.moveDur;
    if (t >= 1) return [ve.toTx, ve.toTy];
    if (t <= 0) return [ve.fromTx, ve.fromTy];
    var ease = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
    return [
      ve.fromTx + (ve.toTx - ve.fromTx) * ease,
      ve.fromTy + (ve.toTy - ve.fromTy) * ease,
    ];
  }

  function buildVehiclePropPayload(ve) {
    var r = ve.raw || {};
    var isBarge = r.mode === 'barge';
    var parts = [];
    parts.push('目前位置：' + (r.node_name || '途中'));
    if (r.next_node_name && r.next_node_name !== r.node_name) {
      parts.push('下一停靠：' + r.next_node_name + (r.dest_name ? '（往' + r.dest_name + '方向）' : ''));
    } else if (r.dest_name) {
      parts.push('航行方向：往' + r.dest_name);
    }
    parts.push('車船票價：' + (r.fare_copper || 2) + ' 枚銅幣');
    if (r.cargo_crates > 0) {
      parts.push('裝載貨箱：' + r.cargo_crates + ' 箱' + (r.cargo_summary ? '（' + r.cargo_summary + '）' : ''));
    } else {
      parts.push('裝載貨箱：空艙待載');
    }
    parts.push('乘客人數：' + (r.passenger_count || 0) + ' 位');
    if (r.route_blocked) {
      parts.push('路況警示：前方河谷木橋沖毀，車隊暫時受阻繞行');
    }
    return {
      id: 'veh:' + ve.id,
      label: r.name_zh || (isBarge ? '沿岸貨運帆駁' : '銀鷗島驛馬篷車'),
      kind: 'live_vehicle',
      kindLabel: isBarge ? '即時行駛・沿岸帆駁' : '即時行駛・陸路篷車',
      desc: parts.join(' ｜ '),
      vehicle: r,
    };
  }

  function drawLiveVehicles(ctx, cam, viewW, viewH, now, outDrawn) {
    if (!shared.liveVehicles || shared.liveVehicles.size === 0) return;
    var s = cam.tilePx;
    if (s < 0.015) return;
    var slotTotals = new Map();
    var slotCounts = new Map();
    var pendingTags = [];
    shared.liveVehicles.forEach(function (ve) {
      if (!ve.raw) return;
      var tp0 = sampleVehicleTilePos(ve, now);
      if (ve.raw.mode === 'barge') tp0 = findNearestSeaTile(tp0[0], tp0[1], 'q:' + Math.round(tp0[0] / 4) + ',' + Math.round(tp0[1] / 4));
      var bk0 = Math.round(tp0[0]) + ',' + Math.round(tp0[1]);
      slotTotals.set(bk0, (slotTotals.get(bk0) || 0) + 1);
    });
    ctx.save();
    shared.liveVehicles.forEach(function (ve) {
      var r = ve.raw;
      if (!r) return;
      var tp = sampleVehicleTilePos(ve, now);
      if (r.mode === 'barge') {
        tp = findNearestSeaTile(tp[0], tp[1], 'q:' + Math.round(tp[0] / 4) + ',' + Math.round(tp[1] / 4));
      }
      var sx = (tp[0] - cam.x) * s + viewW * 0.5;
      var sy = (tp[1] - cam.y) * s + viewH * 0.5;
      if (sx < -60 || sx > viewW + 60 || sy < -60 || sy > viewH + 60) return;
      var bucketKey = Math.round(tp[0]) + ',' + Math.round(tp[1]);
      var slotIdx = slotCounts.get(bucketKey) || 0;
      var slotTotal = slotTotals.get(bucketKey) || 1;
      slotCounts.set(bucketKey, slotIdx + 1);
      if (slotIdx > 0) {
        var spreadR = s < 4.5 ? 14 : Math.max(18, Math.min(34, s * 1.1));
        var spreadA = slotIdx * 2.15;
        sx += Math.cos(spreadA) * spreadR;
        sy += Math.sin(spreadA) * spreadR;
      }
      var isBarge = r.mode === 'barge';
      var isRidingThis = !!(liveState.transit && liveState.transit.vehicle_id && ve.id === liveState.transit.vehicle_id);
      // Mortal sight boundary in main game: only show vehicles you are riding OR within 110m (22 tiles) at local zoom (ZERO island-wide God-Eye!)
      var vehAlpha = 1.0;
      if (!isRidingThis) {
        if (s < 14) return;
        var vDist = Math.hypot(tp[0] - liveState.x, tp[1] - liveState.y);
        if (vDist > 22) return;
        if (vDist > 14) {
          var vt = (vDist - 14) / 8;
          vehAlpha = 1 - (vt * vt * (3 - 2 * vt));
        }
        var zVeh = Math.min(1, (s - 14) / 8);
        vehAlpha *= zVeh;
        if (vehAlpha <= 0.02) return;
      }
      var ang = ve.heading || 0;
      var hitR = Math.max(15, Math.min(34, s * 0.42));

      ctx.save();
      if (vehAlpha < 0.995) ctx.globalAlpha *= vehAlpha;
      ctx.translate(sx, sy);
      if (isRidingThis) {
        var pulseR = (s < 4.5 ? 16 : Math.max(22, Math.min(72, s * 0.65))) + Math.sin(now * 0.006) * 3;
        ctx.strokeStyle = 'rgba(255, 222, 118, 0.92)';
        ctx.lineWidth = 2.6;
        ctx.beginPath();
        ctx.arc(0, 0, pulseR, 0, Math.PI * 2);
        ctx.stroke();
        ctx.fillStyle = 'rgba(255, 214, 102, 0.16)';
        ctx.fill();
      }
      if (s < 4.5) {
        // Macro / regional crisp cartographic vehicle token (carriage wagon or sailboat badge)
        var rad = Math.max(6.5, Math.min(11.5, 5.8 + Math.log2(Math.max(1, s * 16)) * 1.15));
        ctx.fillStyle = 'rgba(18, 22, 26, 0.30)';
        ctx.beginPath();
        ctx.arc(1.2, 2.0, rad, 0, Math.PI * 2);
        ctx.fill();

        ctx.fillStyle = isBarge ? '#1d5b74' : '#7b4c24';
        ctx.strokeStyle = r.route_blocked ? '#e85d4a' : '#f7ead0';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.arc(0, 0, rad, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();

        // Directional pointer tick on rim
        ctx.save();
        ctx.rotate(ang);
        ctx.fillStyle = '#fdf4df';
        ctx.beginPath();
        ctx.moveTo(rad + 4.2, 0);
        ctx.lineTo(rad - 1.2, -3.2);
        ctx.lineTo(rad - 1.2, 3.2);
        ctx.closePath();
        ctx.fill();

        if (isBarge) {
          // Miniature sailboat silhouette
          ctx.fillStyle = '#fbf6ea';
          ctx.beginPath();
          ctx.moveTo(-rad * 0.35, -rad * 0.42);
          ctx.lineTo(rad * 0.48, 0);
          ctx.lineTo(-rad * 0.35, rad * 0.42);
          ctx.closePath();
          ctx.fill();
        } else {
          // Miniature covered wagon canopy
          ctx.fillStyle = '#f5e8cc';
          ctx.fillRect(-rad * 0.42, -rad * 0.32, rad * 0.84, rad * 0.64);
          ctx.strokeStyle = '#5c391b';
          ctx.lineWidth = 0.9;
          ctx.strokeRect(-rad * 0.42, -rad * 0.32, rad * 0.84, rad * 0.64);
        }
        ctx.restore();

        if (s >= 0.40) {
          var shortTag = isBarge ? '帆駁' : '篷車';
          if (r.dest_name) shortTag += '→' + String(r.dest_name).slice(0, 3);
          ctx.font = '600 10.5px "Noto Sans TC", sans-serif';
          ctx.textAlign = 'center';
          var tw = ctx.measureText(shortTag).width + 10;
          ctx.fillStyle = 'rgba(24, 20, 15, 0.80)';
          ctx.beginPath();
          ctx.roundRect(-tw * 0.5, rad + 4, tw, 16, 7);
          ctx.fill();
          ctx.fillStyle = '#f7ecd5';
          ctx.fillText(shortTag, 0, rad + 15.2);
        }
        hitR = Math.max(15, rad + 6);
        ctx.restore();
      } else {
        // Mid & micro zoom: hand-inked top-down physical carriage or sailboat with wake!
        ctx.rotate(ang);
        var u = Math.max(9, Math.min(78, s * 0.48));
        if (isBarge) {
          // Gentle V-shaped water wake trailing behind
          ctx.strokeStyle = 'rgba(235, 250, 255, 0.52)';
          ctx.lineWidth = Math.max(1.2, u * 0.08);
          ctx.beginPath();
          ctx.moveTo(-u * 0.72, -u * 0.20);
          ctx.lineTo(-u * 1.65, -u * 0.62);
          ctx.moveTo(-u * 0.72, u * 0.20);
          ctx.lineTo(-u * 1.65, u * 0.62);
          ctx.stroke();

          // Soft hull water shadow
          ctx.fillStyle = 'rgba(14, 42, 54, 0.30)';
          ctx.beginPath();
          ctx.ellipse(u * 0.06, u * 0.10, u * 0.96, u * 0.42, 0, 0, Math.PI * 2);
          ctx.fill();

          // Pointed timber barge hull
          ctx.fillStyle = '#8b5e36';
          ctx.strokeStyle = '#3b2412';
          ctx.lineWidth = Math.max(1.1, u * 0.07);
          ctx.beginPath();
          ctx.moveTo(u * 0.98, 0);
          ctx.quadraticCurveTo(u * 0.42, u * 0.42, -u * 0.80, u * 0.34);
          ctx.lineTo(-u * 0.92, 0);
          ctx.lineTo(-u * 0.80, -u * 0.34);
          ctx.quadraticCurveTo(u * 0.42, -u * 0.42, u * 0.98, 0);
          ctx.closePath();
          ctx.fill();
          ctx.stroke();

          // Deck planks & crates
          ctx.fillStyle = '#b48758';
          ctx.fillRect(-u * 0.62, -u * 0.22, u * 1.12, u * 0.44);
          if (r.cargo_crates > 0) {
            ctx.fillStyle = '#c89b52';
            ctx.strokeStyle = '#4f3518';
            ctx.lineWidth = 0.8;
            ctx.fillRect(-u * 0.50, -u * 0.14, u * 0.28, u * 0.28);
            ctx.strokeRect(-u * 0.50, -u * 0.14, u * 0.28, u * 0.28);
          }
          // Billowing cream canvas sail
          ctx.fillStyle = '#faf3e2';
          ctx.strokeStyle = '#5c4c36';
          ctx.lineWidth = Math.max(1.0, u * 0.06);
          ctx.beginPath();
          ctx.moveTo(u * 0.16, -u * 0.50);
          ctx.quadraticCurveTo(u * 0.48, 0, u * 0.16, u * 0.50);
          ctx.quadraticCurveTo(u * 0.24, 0, u * 0.16, -u * 0.50);
          ctx.closePath();
          ctx.fill();
          ctx.stroke();
        } else {
          // Ground shadow
          ctx.fillStyle = 'rgba(22, 18, 12, 0.28)';
          ctx.beginPath();
          ctx.ellipse(u * 0.04, u * 0.12, u * 0.96, u * 0.44, 0, 0, Math.PI * 2);
          ctx.fill();

          // Timber shafts & draft horse silhouette ahead
          ctx.strokeStyle = '#4e351c';
          ctx.lineWidth = Math.max(1.1, u * 0.07);
          ctx.beginPath();
          ctx.moveTo(u * 0.46, -u * 0.16); ctx.lineTo(u * 0.96, -u * 0.12);
          ctx.moveTo(u * 0.46, u * 0.16); ctx.lineTo(u * 0.96, u * 0.12);
          ctx.stroke();
          ctx.fillStyle = '#6c492b';
          ctx.strokeStyle = '#2d1c0e';
          ctx.beginPath();
          ctx.ellipse(u * 0.92, 0, u * 0.28, u * 0.14, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.stroke();

          // Four wooden wheels
          ctx.fillStyle = '#3b2614';
          ctx.fillRect(-u * 0.44, -u * 0.42, u * 0.26, u * 0.10);
          ctx.fillRect(-u * 0.44, u * 0.32, u * 0.26, u * 0.10);
          ctx.fillRect(u * 0.14, -u * 0.42, u * 0.26, u * 0.10);
          ctx.fillRect(u * 0.14, u * 0.32, u * 0.26, u * 0.10);

          // Ribbed cream canvas wagon canopy
          ctx.fillStyle = '#efe1c2';
          ctx.strokeStyle = '#4c351e';
          ctx.lineWidth = Math.max(1.1, u * 0.07);
          ctx.beginPath();
          ctx.roundRect(-u * 0.62, -u * 0.34, u * 1.12, u * 0.68, u * 0.16);
          ctx.fill();
          ctx.stroke();
          // Canopy ribs
          ctx.strokeStyle = 'rgba(92, 68, 42, 0.45)';
          ctx.lineWidth = Math.max(0.8, u * 0.045);
          ctx.beginPath();
          ctx.moveTo(-u * 0.24, -u * 0.32); ctx.lineTo(-u * 0.24, u * 0.32);
          ctx.moveTo(u * 0.12, -u * 0.32); ctx.lineTo(u * 0.12, u * 0.32);
          ctx.stroke();
        }
        ctx.restore();

        // Defer floating tag to Pass 2 so stacked convoy hulls NEVER cover the consolidated label pill!
        if (slotIdx === 0 || isRidingThis) {
          var vTag = (isRidingThis ? '★ 搭乘中・' : (isBarge ? '⛵ ' : '🐎 ')) + (r.dest_name ? '往' + r.dest_name : (r.name_zh || '班車'));
          if (!isRidingThis && slotTotal > 1) vTag += ' ×' + slotTotal;
          pendingTags.push({ sx: sx, sy: sy + u * 0.65 + 6, text: vTag, blocked: !!r.route_blocked });
        }
        hitR = Math.max(18, u * 0.85);
      }

      if (outDrawn) {
        outDrawn.push({ ve: ve, sx: sx, sy: sy, hitR: hitR });
      }
    });
    for (var pti = 0; pti < pendingTags.length; pti++) {
      var ptg = pendingTags[pti];
      ctx.save();
      ctx.translate(ptg.sx, ptg.sy);
      ctx.font = '600 10.5px "Noto Sans TC", sans-serif';
      ctx.textAlign = 'center';
      var vtw = ctx.measureText(ptg.text).width + 12;
      ctx.fillStyle = 'rgba(24, 20, 15, 0.86)';
      ctx.strokeStyle = ptg.blocked ? '#e85d4a' : 'rgba(232, 198, 128, 0.78)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(-vtw * 0.5, 0, vtw, 17, 8);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = '#f8eed9';
      ctx.fillText(ptg.text, 0, 11.8);
      ctx.restore();
    }
    ctx.restore();
  }

  function startLiveLayerPolling() {
    if (shared.livePollTimer) return;
    var pull = function () {
      if (typeof document !== 'undefined' && document.hidden) return;
      fetch('/api/island/tread_traces')
        .then(function (r) { return r.ok ? r.json() : null; })
        .then(function (d) {
          if (!d) return;
          if (Array.isArray(d.tread_traces)) setTreadTraces(d.tread_traces);
          if (Array.isArray(d.vehicles)) setLiveVehicles(d.vehicles);
        })
        .catch(function () {});
    };
    shared.livePollTimer = setInterval(pull, 3200);
  }

  function stopLiveLayerPollingIfIdle() {
    if (shared.nonAtlasCount <= 0 && shared.livePollTimer) {
      clearInterval(shared.livePollTimer);
      shared.livePollTimer = null;
    }
  }

  function drawDynamicTreadTraces(ctx, cam, viewW, viewH, minTx, minTy, maxTx, maxTy) {
    var s = cam.tilePx;
    if (s < 2.2 || !shared.treadBuckets || shared.treadBuckets.size === 0) return;
    var B = 128;
    var gx0 = Math.floor(minTx / B) - 1, gx1 = Math.floor(maxTx / B) + 1;
    var gy0 = Math.floor(minTy / B) - 1, gy1 = Math.floor(maxTy / B) + 1;
    var seen = new Set();
    var vis = [];
    for (var gy = gy0; gy <= gy1; gy++) {
      for (var gx = gx0; gx <= gx1; gx++) {
        var arr = shared.treadBuckets.get(gx + ',' + gy);
        if (!arr) continue;
        for (var i = 0; i < arr.length; i++) {
          var tr = arr[i];
          if (seen.has(tr)) continue;
          seen.add(tr);
          if (tr.maxX < minTx - 6 || tr.minX > maxTx + 6 || tr.maxY < minTy - 6 || tr.minY > maxTy + 6) continue;
          vis.push(tr);
        }
      }
    }
    if (!vis.length) return;
    ctx.save();
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    for (var vi = 0; vi < vis.length; vi++) {
      var item = vis[vi];
      var pts = item.pts;
      var heat = item.heat;
      if (pts.length < 2) continue;
      // 1. Soft translucent trampled-grass / beaten-earth bed (NO dark road casing — purely worn ground!)
      var baseAlpha = Math.min(0.42, 0.08 + (heat / 320) * 0.34);
      var baseW = Math.max(1.8, s * (0.42 + Math.min(0.32, heat / 400)));
      ctx.beginPath();
      for (var pi = 0; pi < pts.length; pi++) {
        var sx = (pts[pi][0] - cam.x) * s + viewW * 0.5;
        var sy = (pts[pi][1] - cam.y) * s + viewH * 0.5;
        if (pi === 0) ctx.moveTo(sx, sy); else ctx.lineTo(sx, sy);
      }
      ctx.strokeStyle = 'rgba(148, 130, 86, ' + baseAlpha.toFixed(3) + ')';
      ctx.lineWidth = baseW;
      ctx.stroke();

      // 2. Worn earth centerline for regularly trodden footpaths (heat >= 60)
      if (heat >= 60) {
        var midAlpha = Math.min(0.34, ((heat - 60) / 300) * 0.34);
        ctx.strokeStyle = 'rgba(182, 160, 114, ' + midAlpha.toFixed(3) + ')';
        ctx.lineWidth = Math.max(1.0, s * 0.30);
        ctx.stroke();
      }

      // 3. Subtle twin wagon-wheel ruts where land carriages repeatedly roll (heat >= 160 & close/mid zoom)
      if (heat >= 160 && s >= 7.5) {
        var rutAlpha = Math.min(0.36, ((heat - 160) / 360) * 0.36);
        var rutOff = s * 0.16;
        ctx.strokeStyle = 'rgba(116, 94, 60, ' + rutAlpha.toFixed(3) + ')';
        ctx.lineWidth = Math.max(0.8, s * 0.085);
        for (var side = -1; side <= 1; side += 2) {
          ctx.beginPath();
          for (var ri = 0; ri < pts.length; ri++) {
            var pA = pts[Math.max(0, ri - 1)], pB = pts[Math.min(pts.length - 1, ri + 1)];
            var dx = pB[0] - pA[0], dy = pB[1] - pA[1];
            var dl = Math.hypot(dx, dy) || 1;
            var rnx = (-dy / dl) * rutOff * side, rny = (dx / dl) * rutOff * side;
            var rsx = (pts[ri][0] - cam.x) * s + viewW * 0.5 + rnx;
            var rsy = (pts[ri][1] - cam.y) * s + viewH * 0.5 + rny;
            if (ri === 0) ctx.moveTo(rsx, rsy); else ctx.lineTo(rsx, rsy);
          }
          ctx.stroke();
        }
      }
    }
    ctx.restore();
  }

  function getFeatheredInsetCanvas(ins) {
    if (ins.featheredCanvas) return ins.featheredCanvas;
    var img = ins.img;
    if (!img || !img.naturalWidth || !img.naturalHeight) return img;
    var cw = img.naturalWidth, ch = img.naturalHeight;
    var c = document.createElement('canvas');
    c.width = cw;
    c.height = ch;
    var g = c.getContext('2d');
    g.drawImage(img, 0, 0, cw, ch);
    // Soft 9% edge feather on all 4 sides (full-canvas destination-in H then V) so the 96x96 town inset blends seamlessly
    var f = 0.09;
    g.globalCompositeOperation = 'destination-in';
    var gH = g.createLinearGradient(0, 0, cw, 0);
    gH.addColorStop(0, 'rgba(0,0,0,0)');
    gH.addColorStop(f, 'rgba(0,0,0,1)');
    gH.addColorStop(1 - f, 'rgba(0,0,0,1)');
    gH.addColorStop(1, 'rgba(0,0,0,0)');
    g.fillStyle = gH;
    g.fillRect(0, 0, cw, ch);
    var gV = g.createLinearGradient(0, 0, 0, ch);
    gV.addColorStop(0, 'rgba(0,0,0,0)');
    gV.addColorStop(f, 'rgba(0,0,0,1)');
    gV.addColorStop(1 - f, 'rgba(0,0,0,1)');
    gV.addColorStop(1, 'rgba(0,0,0,0)');
    g.fillStyle = gV;
    g.fillRect(0, 0, cw, ch);
    ins.featheredCanvas = c;
    return c;
  }

  function drawTownGroundInsets(ctx, cam, viewW, viewH) {
    var list = shared.townGroundInsets;
    if (!list || !list.length) return;
    var s = cam.tilePx;
    if (s < 2.0) return;
    var insetAlpha = Math.min(1, (s - 2.0) / 1.5);
    ctx.save();
    ctx.imageSmoothingEnabled = true;
    if (insetAlpha < 0.999) ctx.globalAlpha *= insetAlpha;
    for (var i = 0; i < list.length; i++) {
      var ins = list[i];
      if (!ins.img) continue;
      var ix0 = (ins.x0 - cam.x) * s + viewW * 0.5;
      var iy0 = (ins.y0 - cam.y) * s + viewH * 0.5;
      var iw = ins.w * s;
      var ih = ins.h * s;
      if (ix0 + iw < 0 || ix0 > viewW || iy0 + ih < 0 || iy0 > viewH) continue;
      ctx.drawImage(getFeatheredInsetCanvas(ins), ix0, iy0, iw, ih);
    }
    ctx.restore();
  }

  function ensureLoaded() {
    if (shared.ready) return Promise.resolve();
    if (shared.loading) return shared.loading;
    var tileNames = [
      'grass', 'sea', 'sand', 'cobble', 'forest', 'cliff', 'mountain', 'farmland', 'roof_red', 'roof_slate',
      'tree_oak', 'tree_pine', 'tree_olive', 'tree_grove', 'mountain_strata', 'stone_pillar',
      'mtn_peak_0', 'mtn_peak_1', 'mtn_peak_2', 'mtn_peak_3',
      'boulder_0', 'boulder_1', 'boulder_2', 'boulder_3'
    ];
    var insetDefs = [
      { slug: 'white_gull_harbor', url: '/maps/layers/wgh_bare_ground_1024.webp?v=' + VER, x0: 28506, y0: 18152, w: 96, h: 96 },
      { slug: 'gull_tail_port', url: '/maps/layers/gull_tail_port_bare_ground_1024.webp?v=' + VER, x0: 20178, y0: 19577, w: 96, h: 96 },
      { slug: 'west_strait_ferry', url: '/maps/layers/west_strait_ferry_bare_ground_1024.webp?v=' + VER, x0: 6819, y0: 10496, w: 96, h: 96 },
      { slug: 'greypine_post', url: '/maps/layers/greypine_post_bare_ground_1024.webp?v=' + VER, x0: 16076, y0: 14604, w: 96, h: 96 },
      { slug: 'north_cape_beacon', url: '/maps/layers/north_cape_beacon_bare_ground_1024.webp?v=' + VER, x0: 17701, y0: 4117, w: 96, h: 96 },
    ];
    shared.loading = Promise.all([
      fetch('/data/island-5m-world.json?v=' + VER).then(function (r) { return r.json(); }),
      loadImage('/maps/tiles5m/terrain_lut.png?v=' + VER),
      loadImage('/maps/basemap/0/0/0.webp?v=' + VER),
      fetch('/maps/basemap/manifest.json?v=' + VER).then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings.webp?v=' + VER).catch(function () { return null; }),
      fetch('/maps/wgh_island_atlas/atlas_meta.json?v=' + VER).then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings_regional_a.webp?v=' + VER).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings_regional_b.webp?v=' + VER).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings_regional_c.webp?v=' + VER).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings_regional_d.webp?v=' + VER).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings_pack_wgh_extra.webp?v=' + VER).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_buildings_pack_wgh_landmarks.webp?v=' + VER).catch(function () { return null; }),
      loadImage('/maps/wgh_island_atlas/atlas_props.webp?v=' + VER).catch(function () { return null; }),
    ].concat(insetDefs.map(function (d) { return loadImage(d.url).catch(function () { return null; }); }))
     .concat(tileNames.map(function (n) { return loadImage('/maps/tiles5m/' + n + '.webp?v=' + VER); })))
      .then(function (res) {
        shared.world = res[0];
        shared.worldTiles = shared.world.world_tiles;
        shared.lutSize = shared.world.lut_size;
        shared.macroImg = res[2];
        // Initial non-blocking hydration of live tread traces + vehicles (continuous 3.2s polling starts only on non-atlas mounts!)
        fetch('/api/island/tread_traces').then(function (r) { return r.ok ? r.json() : null; }).then(function (d) {
          if (!d) return;
          if (Array.isArray(d.tread_traces)) setTreadTraces(d.tread_traces);
          if (Array.isArray(d.vehicles)) setLiveVehicles(d.vehicles);
        }).catch(function () {});
        var manifest = res[3];
        shared.handAtlas.buildingsImg = res[4] || null;
        shared.handAtlas.meta = res[5] || null;
        shared.handAtlas.regionalAImg = res[6] || null;
        shared.handAtlas.regionalBImg = res[7] || null;
        shared.handAtlas.regionalCImg = res[8] || null;
        shared.handAtlas.regionalDImg = res[9] || null;
        if (res[10]) {
          shared.handAtlas.packs.pack_wgh_extra = res[10];
          shared.handAtlas.packLoading.pack_wgh_extra = true;
        }
        if (res[11]) {
          shared.handAtlas.packs.pack_wgh_landmarks = res[11];
          shared.handAtlas.packLoading.pack_wgh_landmarks = true;
        }
        shared.handAtlas.propsImg = res[12] || null;
        // Non-blocking background warm-up of the 4 outer major towns' exclusive roof packs (8 sheets + outer bespoke venues)
        [
          'pack_gull_tail_a', 'pack_gull_tail_b',
          'pack_west_strait_a', 'pack_west_strait_b',
          'pack_greypine_a', 'pack_greypine_b',
          'pack_north_cape_a', 'pack_north_cape_b',
          'pack_outer_venues',
        ].forEach(ensureAtlasPackLoaded);
        shared.townGroundInsets = insetDefs.map(function (d, idx) {
          return { slug: d.slug, img: res[13 + idx] || null, x0: d.x0, y0: d.y0, w: d.w, h: d.h };
        });
        shared.wghGroundInset = shared.townGroundInsets[0] ? shared.townGroundInsets[0].img : null;
        if (manifest && manifest.tiles) {
          shared.basemap.version = manifest.version || VER;
          shared.basemap.tileSize = manifest.tile_size || 512;
          shared.basemap.minZ = manifest.min_z || 0;
          shared.basemap.maxZ = manifest.max_z || 8;
          Object.keys(manifest.tiles).forEach(function (zk) {
            shared.basemap.avail[Number(zk)] = new Set(manifest.tiles[zk]);
          });
          shared.basemap.cache.set('0/0/0', { img: res[2], loaded: true, failed: false });
          shared.basemap.ready = true;
          requestBasemapTile(1, 0, 0); requestBasemapTile(1, 1, 0);
          requestBasemapTile(1, 0, 1); requestBasemapTile(1, 1, 1);
        }
        var baseIdx = 13 + insetDefs.length;
        for (var i = 0; i < tileNames.length; i++) shared.tiles[tileNames[i]] = res[baseIdx + i];
        shared.treeSprites = [
          shared.tiles.tree_oak,
          shared.tiles.tree_pine,
          shared.tiles.tree_olive,
          shared.tiles.tree_grove,
        ];
        shared.peakSprites = [
          shared.tiles.mtn_peak_0,
          shared.tiles.mtn_peak_1,
          shared.tiles.mtn_peak_2,
          shared.tiles.mtn_peak_3,
        ];
        shared.boulderSprites = [
          shared.tiles.boulder_0,
          shared.tiles.boulder_1,
          shared.tiles.boulder_2,
          shared.tiles.boulder_3,
        ];

        // Pre-build authentic seamless packed-earth & damp forest-soil road canvases (never reuse white beach sand!)
        shared.dirtTileCanvas = buildProceduralDirtTile(false);
        shared.forestDirtTileCanvas = buildProceduralDirtTile(true);

        var off = document.createElement('canvas');
        off.width = shared.lutSize;
        off.height = shared.lutSize;
        var octx = off.getContext('2d', { willReadFrequently: true });
        octx.drawImage(res[1], 0, 0);
        shared.lutData = octx.getImageData(0, 0, shared.lutSize, shared.lutSize).data;

        shared.world.towns.forEach(function (town) {
          shared.townBySlug.set(town.slug, town);
          if (typeof town.cell_id === 'number') {
            shared.townByCellId.set(town.cell_id, town);
          }
          var k = Math.floor(town.tile[0] / 1024) + ',' + Math.floor(town.tile[1] / 1024);
          var arr = shared.townSpatial.get(k);
          if (!arr) { arr = []; shared.townSpatial.set(k, arr); }
          arr.push(town);
        });
        // Wild footpaths & cart ruts emerge exclusively from real dynamic `treadTraces`; index `world.highways` into `passBuckets` strictly for walkable mountain passes & timber river bridges (NEVER stamps static dirt roads!).
        (shared.world.highways || []).forEach(function (hw) {
          if (hw && Array.isArray(hw.points) && hw.points.length >= 2) {
            indexPolylineBuckets(shared.passBuckets, hw.points, hw, 128, 5);
          }
        });
        shared.world.rivers.forEach(function (rv) { indexPolylineBuckets(shared.riverBuckets, rv.points, rv, 128, (rv.width_tiles || 3) + 2); });
        // Index persistent world props (stone pillars, town steles, milestones, etc.) into 64-tile spatial hash
        (shared.world.props || []).forEach(function (rawProp) {
          if (!rawProp || typeof rawProp.tx !== 'number' || typeof rawProp.ty !== 'number') return;
          var prop = {
            id: String(rawProp.id || ('prop_' + shared.propsById.size)),
            kind: String(rawProp.kind || 'stone_pillar'),
            kindLabel: PROP_KIND_LABELS[rawProp.kind] || '路邊物件',
            tx: rawProp.tx,
            ty: rawProp.ty,
            size_m: Number(rawProp.size_m) || 2.3,
            collide_m: Number(rawProp.collide_m) || 0,
            label: String(rawProp.label || '石柱'),
            desc: String(rawProp.desc || ''),
            node_id: rawProp.node_id ? String(rawProp.node_id) : null,
            bind_object_hint: rawProp.bind_object_hint ? String(rawProp.bind_object_hint) : null,
            liveObjectId: null,
            liveObjectCue: null,
          };
          shared.propsById.set(prop.id, prop);
          var bk = Math.floor(prop.tx / PROP_BUCKET_SIZE) + ',' + Math.floor(prop.ty / PROP_BUCKET_SIZE);
          var arrP = shared.propBuckets.get(bk);
          if (!arrP) { arrP = []; shared.propBuckets.set(bk, arrP); }
          arrP.push(prop);
          if (prop.node_id) {
            var arrN = shared.propsByNode.get(prop.node_id);
            if (!arrN) { arrN = []; shared.propsByNode.set(prop.node_id, arrN); }
            arrN.push(prop);
          }
        });
        // Pre-build White Gull Harbor blueprint so permanent shops are always ready
        var wgh = shared.townBySlug.get('white_gull_harbor');
        if (wgh) shared.townBlueprints.set('white_gull_harbor', buildTownBlueprint(wgh));
        shared.ready = true;
      });
    return shared.loading;
  }

  function cleanDirVec(dir) {
    var d = String(dir || '').replace(/（[^）]*）/g, '').trim();
    if (d.indexOf('東北') >= 0) return [0.707, -0.707];
    if (d.indexOf('西北') >= 0) return [-0.707, -0.707];
    if (d.indexOf('東南') >= 0) return [0.707, 0.707];
    if (d.indexOf('西南') >= 0) return [-0.707, 0.707];
    if (d.indexOf('北') >= 0) return [0, -1];
    if (d.indexOf('南') >= 0) return [0, 1];
    if (d.indexOf('東') >= 0) return [1, 0];
    if (d.indexOf('西') >= 0) return [-1, 0];
    return null;
  }

  function shortName(raw) {
    var s = String(raw || '').trim();
    var parts = s.split('・');
    return (parts.length > 1 ? parts[parts.length - 1] : s).replace(/（[^）]*）/g, '').trim() || s;
  }

  function resolveNodeAnchor(nodeId, pos, noWghFallback) {
    var wgh = shared.townBySlug.get('white_gull_harbor');
    if (wgh && nodeId && WGH_NODE_OFFSETS[nodeId]) {
      var off = WGH_NODE_OFFSETS[nodeId];
      return [wgh.tile[0] + off[0] + 0.5, wgh.tile[1] + off[1] + 0.5];
    }
    var mTown = nodeId && /^oi:(gull_tail_port|west_strait_ferry|greypine_post|north_cape_beacon):(.+)$/.exec(nodeId);
    if (mTown) {
      var tObj = shared.townBySlug.get(mTown[1]);
      if (tObj) {
        if (OUTER_TOWN_EXPANSION_OFFSETS[nodeId]) {
          var eOff = OUTER_TOWN_EXPANSION_OFFSETS[nodeId];
          return findNearestWalkable(tObj.tile[0] + eOff[0] + 0.5, tObj.tile[1] + eOff[1] + 0.5);
        }
        var bp = shared.townBlueprints.get(mTown[1]);
        if (!bp) {
          bp = buildTownBlueprint(tObj);
          shared.townBlueprints.set(mTown[1], bp);
        }
        if (bp && bp.shopCoords && bp.shopCoords.has(mTown[2])) {
          var tPt = bp.shopCoords.get(mTown[2]);
          if (bp.shopDoorsByKey && bp.shopDoorsByKey.has(mTown[2])) return tPt;
          return findNearestWalkable(tPt[0], tPt[1]);
        }
      }
    }
    var mBurg = nodeId && /^oi:burg_(\d+):(.+)$/.exec(nodeId);
    if (mBurg) {
      var bTown = shared.townByCellId.get(Number(mBurg[1]));
      if (bTown && Array.isArray(bTown.tile)) {
        return findNearestWalkable(bTown.tile[0] + 0.5, bTown.tile[1] + 0.5);
      }
    }
    var mRuralCell = nodeId && /^oi:cell(\d+):(0|skirt_a|skirt_b)$/.exec(nodeId);
    if (mRuralCell) {
      var rTown = shared.townByCellId.get(Number(mRuralCell[1]));
      if (rTown && Array.isArray(rTown.tile) && !rTown.major) {
        var rcx = rTown.tile[0] + 0.5, rcy = rTown.tile[1] + 0.5;
        var flipX = (rTown.cell_id % 2 === 0) ? 1 : -1;
        var flipY = (rTown.cell_id % 3 === 0) ? 1 : -1;
        var kindPart = mRuralCell[2];
        if (kindPart === '0') {
          // Village gate sits cleanly on the entrance road (~28–32m from center yard)
          var isKeep = !!(rTown.walled || /[堡寨哨崖石]/.test(rTown.name || ''));
          var gdx = isKeep ? 0 : (rTown.coast_dir === 'east' ? -5.5 : (rTown.coast_dir === 'west' ? 5.5 : -5.5 * flipX));
          var gdy = isKeep ? 6.5 : (rTown.coast_dir === 'south' ? -5.5 : (rTown.coast_dir === 'north' ? 5.5 : 1.5 * flipY));
          return findNearestWalkable(rcx + gdx, rcy + gdy);
        }
        // Outskirts skirt_a / skirt_b (~55–60m outside village perimeter on dry land)
        var sSign = kindPart === 'skirt_a' ? 1 : -1;
        var sdx = (rTown.coast_dir === 'east' ? -9.5 : (rTown.coast_dir === 'west' ? 9.5 : 10.5 * sSign * flipX));
        var sdy = (rTown.coast_dir === 'south' ? -9.5 : (rTown.coast_dir === 'north' ? 9.5 : 6.5 * sSign * flipY));
        if (rTown.coast_dir === 'east' || rTown.coast_dir === 'west') sdy = 7.5 * sSign;
        if (rTown.coast_dir === 'north' || rTown.coast_dir === 'south') sdx = 7.5 * sSign;
        return findNearestWalkable(rcx + sdx, rcy + sdy);
      }
    }
    if (pos && pos.length >= 2) return azToTile(pos);
    if (noWghFallback) return null;
    if (wgh) return [wgh.tile[0] + 0.5, wgh.tile[1] + 0.5];
    return [28256.5, 18199.5];
  }

  // Sync live backend scene (`v`) WITHOUT teleporting player if they just walked into the new node,
  // and WITHOUT shuffling NPCs or jumping house doors every 2s heartbeat!
  function syncFromServerView(v) {
    if (!shared.ready || !v || !v.scene) return;
    liveState.lastView = v;
    var prevTransit = liveState.transit;
    liveState.transit = v.transit || null;
    liveState.waitingTransit = v.waiting_transit || null;
    if (Array.isArray(v.live_vehicles)) {
      setLiveVehicles(v.live_vehicles);
    }
    if (liveState.transit) {
      liveState.targetX = null;
      liveState.targetY = null;
      liveState.pendingMoveNode = null;
      liveState.pendingEnterDoor = null;
      liveState.pendingInspectProp = null;
      liveState.clickRun = false;
      liveState.activeDoor = null;
    }
    var sc = v.scene;
    var me = v.player || v.me || {};
    var pName = String(me.display_name || me.name || '我').trim();
    liveState.playerChar = pName ? pName.charAt(0) : '我';

    var anchor = findNearestWalkable.apply(null, resolveNodeAnchor(sc.node_id, sc.pos));
    var nodeChanged = !!(sc.node_id && sc.node_id !== liveState.nodeId);
    liveState.anchorX = anchor[0];
    liveState.anchorY = anchor[1];
    liveState.nodeShortName = shortName(sc.name || '');

    // Bind live backend scene.objects (e.g. 廣場鎮志石碑) onto matching persistent world props at this node
    var nodeProps = sc.node_id ? (shared.propsByNode.get(sc.node_id) || []) : [];
    var sceneObjects = Array.isArray(sc.objects) ? sc.objects : [];
    for (var npi = 0; npi < nodeProps.length; npi++) {
      var np = nodeProps[npi];
      np.liveObjectId = null;
      np.liveObjectCue = null;
      if (np.bind_object_hint && sceneObjects.length > 0) {
        for (var soi = 0; soi < sceneObjects.length; soi++) {
          var sobj = sceneObjects[soi];
          if (sobj && sobj.name && String(sobj.name).indexOf(np.bind_object_hint) >= 0) {
            np.liveObjectId = sobj.object_id || null;
            np.liveObjectCue = sobj.cue || sobj.desc || null;
            break;
          }
        }
      }
    }

    if (nodeChanged) {
      var prevId = liveState.nodeId;
      var wasIndoorPrev = !!liveState.wasIndoor;
      var keepPendingDoor = (!sc.indoor && !sc.dungeon && !wasIndoorPrev && liveState.pendingEnterDoor)
        ? liveState.pendingEnterDoor
        : null;
      liveState.prevNodeId = prevId;
      liveState.nodeId = sc.node_id;
      liveState.wasIndoor = !!(sc.indoor || sc.dungeon);
      liveState.pendingMoveNode = null;
      liveState.pendingEnterDoor = keepPendingDoor;

      // If exiting from any permanent shop or town house back to the street, place cleanly at its doorstep!
      var wgh = shared.townBySlug.get('white_gull_harbor');
      var exitedShop = prevId ? WGH_PERMANENT_SHOPS.find(function (s) { return s.nodeId === prevId; }) : null;
      var exitedRegionalDoor = null;
      if (!exitedShop && prevId) {
        var mPrev = /^oi:(gull_tail_port|west_strait_ferry|greypine_post|north_cape_beacon|burg_\d+):(.+)$/.exec(prevId);
        if (mPrev) {
          var ptObj = shared.townBySlug.get(mPrev[1]);
          if (ptObj) {
            var pbp = shared.townBlueprints.get(mPrev[1]) || buildTownBlueprint(ptObj);
            shared.townBlueprints.set(mPrev[1], pbp);
            if (pbp && pbp.shopDoorsByKey && pbp.shopDoorsByKey.has(mPrev[2])) {
              exitedRegionalDoor = pbp.shopDoorsByKey.get(mPrev[2]);
            }
          }
        }
      }
      if (!exitedShop && !exitedRegionalDoor && prevId && wasIndoorPrev) {
        for (var edi = 0; edi < liveState.sceneDoors.length; edi++) {
          if (liveState.sceneDoors[edi].nodeId === prevId) {
            exitedRegionalDoor = liveState.sceneDoors[edi];
            break;
          }
        }
      }
      if (!liveState.transit && wgh && exitedShop && !sc.indoor) {
        var exitSide = exitedShop.door;
        if (exitedShop.door2 && window.__OI_LAST_EXIT_DIR === 'E') exitSide = exitedShop.door2;
        window.__OI_LAST_EXIT_DIR = null;
        var dv = DOOR_VEC[exitSide];
        var exitOff = exitedShop.door2 ? 0.85 : 0.72;
        liveState.x = wgh.tile[0] + exitedShop.dx + 0.5 + dv[0] * exitOff;
        liveState.y = wgh.tile[1] + exitedShop.dy + 0.5 + dv[1] * exitOff;
        liveState.targetX = null;
        liveState.targetY = null;
        liveState.walkPath = [];
        liveState.clickRun = false;
      } else if (!liveState.transit && exitedRegionalDoor && !sc.indoor) {
        var dvR = DOOR_VEC[exitedRegionalDoor.side];
        liveState.x = exitedRegionalDoor.tx + 0.5 + dvR[0] * 0.72;
        liveState.y = exitedRegionalDoor.ty + 0.5 + dvR[1] * 0.72;
        liveState.targetX = null;
        liveState.targetY = null;
        liveState.walkPath = [];
        liveState.clickRun = false;
      } else if (!liveState.transit && !sc.indoor && !sc.dungeon && (!prevId || wasIndoorPrev) && Array.isArray(me.world_5m_xy) && me.world_5m_xy.length >= 2) {
        // Restore persisted continuous 5m footsteps across page reloads OR exiting ANY indoor building (houses, shrines, dungeons)!
        var savedPos = findNearestWalkable(me.world_5m_xy[0], me.world_5m_xy[1]);
        if (!wasIndoorPrev || Math.hypot(savedPos[0] - anchor[0], savedPos[1] - anchor[1]) <= 36) {
          liveState.x = savedPos[0];
          liveState.y = savedPos[1];
          liveState.lastSyncedX = savedPos[0];
          liveState.lastSyncedY = savedPos[1];
          liveState.targetX = null;
          liveState.targetY = null;
          liveState.walkPath = [];
          liveState.clickRun = false;
        } else {
          liveState.x = anchor[0];
          liveState.y = anchor[1];
          liveState.targetX = null;
          liveState.targetY = null;
          liveState.walkPath = [];
          liveState.clickRun = false;
        }
      } else if (!liveState.transit) {
        var distToNew = Math.hypot(liveState.x - anchor[0], liveState.y - anchor[1]);
        // Only snap player on initial boot, exiting a vehicle, or truly disjoint indoor/node shift (> 20 tiles).
        if (!prevId || prevTransit || distToNew > 20.0) {
          liveState.x = anchor[0];
          liveState.y = anchor[1];
          liveState.targetX = null;
          liveState.targetY = null;
          liveState.walkPath = [];
          liveState.clickRun = false;
        }
      }
      liveState.autoMoveCooldownUntil = performance.now() + 900;
    } else if (prevTransit && !liveState.transit) {
      // Just alighted from carriage/barge at current node -> step safely onto nearby walkable ground!
      var alightPos = findNearestWalkable(liveState.x, liveState.y);
      if (Math.hypot(alightPos[0] - anchor[0], alightPos[1] - anchor[1]) > 40) {
        alightPos = anchor;
      }
      liveState.x = alightPos[0];
      liveState.y = alightPos[1];
      liveState.targetX = null;
      liveState.targetY = null;
      liveState.walkPath = [];
      liveState.clickRun = false;
    }

    var exits = Array.isArray(sc.exits) ? sc.exits : [];
    var indoorExits = exits.filter(function (ex) { return ex && ex.to && ex.to_indoor && ex.to_kind !== 'inn_room'; });
    var outdoorExits = exits.filter(function (ex) { return ex && ex.to && !ex.to_indoor; });
    var townDoors = Array.isArray(sc.town_doors) ? sc.town_doors : [];
    var nextTownDoorsSig = townDoors.length > 0
      ? (townDoors.length + '|' + townDoors[0].node_id + '|' + townDoors[townDoors.length - 1].node_id)
      : ('exits|' + (sc.node_id || '') + '|' + indoorExits.length);

    // Rebuild doors ONLY outdoors when settlement door catalog changes — NEVER wipe town doors while inside a room so exiting ANY house snaps cleanly to its exact doorstep!
    if (!sc.indoor && !sc.dungeon && (nextTownDoorsSig !== liveState.townDoorsSig || (nodeChanged && townDoors.length === 0))) {
      liveState.townDoorsSig = nextTownDoorsSig;
      var wgh2 = shared.townBySlug.get('white_gull_harbor');
      liveState.sceneDoors = [];
      liveState.sceneDoorsByKey = new Map();
      var boundNodeIds = new Set();

      function pushSceneDoor(dObj) {
        liveState.sceneDoors.push(dObj);
        liveState.sceneDoorsByKey.set(dObj.tx + ',' + dObj.ty, dObj);
        boundNodeIds.add(dObj.nodeId);
      }

      if (townDoors.length > 0) {
        var mTownSlug = /^oi:([^:]+):/.exec(townDoors[0].node_id);
        var activeTownSlug = mTownSlug ? mTownSlug[1] : null;
        var activeTownObj = activeTownSlug ? shared.townBySlug.get(activeTownSlug) : null;
        var activeTownBp = null;
        if (activeTownObj) {
          activeTownBp = shared.townBlueprints.get(activeTownSlug) || buildTownBlueprint(activeTownObj);
          shared.townBlueprints.set(activeTownSlug, activeTownBp);
        }

        // 1. Bind permanent landmark shops first (exact fixed 5m coordinates across WGH, 4 regional towns, & 3 rural workshops!)
        var resTownDoors = [];
        for (var tdi = 0; tdi < townDoors.length; tdi++) {
          var td = townDoors[tdi];
          if (!td || !td.node_id) continue;
          var permW = WGH_PERMANENT_SHOPS.find(function (s) { return s.nodeId === td.node_id; });
          if (permW && wgh2) {
            pushSceneDoor({
              tx: wgh2.tile[0] + permW.dx,
              ty: wgh2.tile[1] + permW.dy,
              side: permW.door,
              side2: permW.door2 || null,
              bld: permW.bld,
              label: shortName(td.name || permW.label),
              nodeId: td.node_id,
              streetId: td.street_id || '',
            });
            continue;
          }
          if (activeTownBp && activeTownBp.shopDoorsByKey && activeTownSlug) {
            var subPrefix = 'oi:' + activeTownSlug + ':';
            var subKey = td.node_id.indexOf(subPrefix) === 0 ? td.node_id.slice(subPrefix.length) : '';
            if (subKey && activeTownBp.shopDoorsByKey.has(subKey)) {
              var rd = activeTownBp.shopDoorsByKey.get(subKey);
              pushSceneDoor({
                tx: rd.tx, ty: rd.ty, side: rd.side, bld: rd.bld,
                label: shortName(td.name || rd.label),
                nodeId: td.node_id,
                streetId: td.street_id || '',
              });
              continue;
            }
          }
          resTownDoors.push(td);
        }

        // 2. Bind ALL residential houses deterministically 1-to-1 onto bp.houses nearest their street_id anchor
        //    using round-robin across lanes so no alphabetically earlier lane can starve an adjacent lane!
        if (resTownDoors.length > 0 && activeTownBp && Array.isArray(activeTownBp.houses) && activeTownBp.houses.length > 0) {
          var bpHouses = activeTownBp.houses;
          var usedH = new Uint8Array(bpHouses.length);
          for (var ui = 0; ui < bpHouses.length; ui++) {
            if (liveState.sceneDoorsByKey.has(bpHouses[ui].tx + ',' + bpHouses[ui].ty)) usedH[ui] = 1;
          }
          var fallbackCenter = activeTownObj ? [activeTownObj.tile[0] + 0.5, activeTownObj.tile[1] + 0.5] : anchor;
          var laneGroups = new Map();
          var laneOrder = [];
          for (var gi = 0; gi < resTownDoors.length; gi++) {
            var gk = resTownDoors[gi].street_id || '_default';
            if (!laneGroups.has(gk)) { laneGroups.set(gk, []); laneOrder.push(gk); }
            laneGroups.get(gk).push(resTownDoors[gi]);
          }
          var rrDoors = [];
          var moreLeft = true;
          for (var roundIdx = 0; moreLeft; roundIdx++) {
            moreLeft = false;
            for (var li2 = 0; li2 < laneOrder.length; li2++) {
              var arrG = laneGroups.get(laneOrder[li2]);
              if (roundIdx < arrG.length) {
                rrDoors.push(arrG[roundIdx]);
                if (roundIdx + 1 < arrG.length) moreLeft = true;
              }
            }
          }
          for (var rdi = 0; rdi < rrDoors.length; rdi++) {
            var rtd = rrDoors[rdi];
            var stAnchor = rtd.street_id ? resolveNodeAnchor(rtd.street_id, null) : fallbackCenter;
            if (!stAnchor) stAnchor = fallbackCenter;
            var wantOuter = !!(rtd.street_id && (
              OUTER_TOWN_EXPANSION_OFFSETS[rtd.street_id] ||
              rtd.street_id === 'oi:white_gull_harbor:south_suburb_st' ||
              rtd.street_id === 'oi:white_gull_harbor:wagon_wright_ln' ||
              rtd.street_id === 'oi:white_gull_harbor:outer_shipyard_ln' ||
              rtd.street_id === 'oi:white_gull_harbor:salt_kiln_ln'
            ));
            var hasZoneMatch = false;
            for (var zi = 0; zi < bpHouses.length; zi++) {
              if (!usedH[zi] && !!bpHouses[zi].isOuter === wantOuter) { hasZoneMatch = true; break; }
            }
            var bestIdx = -1, bestDist = Infinity;
            for (var hi = 0; hi < bpHouses.length; hi++) {
              if (usedH[hi]) continue;
              var bh = bpHouses[hi];
              if (hasZoneMatch && !!bh.isOuter !== wantOuter) continue;
              var hd = Math.hypot((bh.tx + 0.5) - stAnchor[0], (bh.ty + 0.5) - stAnchor[1]);
              if (hd < bestDist - 1e-6 || (Math.abs(hd - bestDist) <= 1e-6 && bestIdx >= 0 && (bh.tx < bpHouses[bestIdx].tx || (bh.tx === bpHouses[bestIdx].tx && bh.ty < bpHouses[bestIdx].ty)))) {
                bestDist = hd;
                bestIdx = hi;
              }
            }
            if (bestIdx >= 0) {
              usedH[bestIdx] = 1;
              var chosenH = bpHouses[bestIdx];
              pushSceneDoor({
                tx: chosenH.tx, ty: chosenH.ty, side: chosenH.door, bld: chosenH.bld,
                label: shortName(rtd.name || '屋舍'),
                nodeId: rtd.node_id,
                streetId: rtd.street_id || '',
              });
            }
          }
        }
      }

      // 3. Fallback: bind any remaining non-town indoor exits (e.g. shrines/secret entrances outside the 34 towns)
      var unboundIndoor = indoorExits.filter(function (iex) { return !boundNodeIds.has(iex.to); });
      if (unboundIndoor.length > 0) {
        var atx = Math.floor(anchor[0]), aty = Math.floor(anchor[1]);
        var nearHouses = [];
        for (var hy = aty - 7; hy <= aty + 7; hy++) {
          for (var hx = atx - 7; hx <= atx + 7; hx++) {
            if (liveState.sceneDoorsByKey.has(hx + ',' + hy)) continue;
            var ht = sampleTileFull(hx, hy);
            if (ht.bld !== BLD_NONE && ht.door !== DOOR_NONE) {
              nearHouses.push({ tx: hx, ty: hy, side: ht.door, bld: ht.bld, dist: Math.hypot(hx + 0.5 - anchor[0], hy + 0.5 - anchor[1]) });
            }
          }
        }
        nearHouses.sort(function (a, b) { return a.dist - b.dist || a.tx - b.tx || a.ty - b.ty; });
        for (var ri = 0; ri < unboundIndoor.length && ri < nearHouses.length; ri++) {
          var nh = nearHouses[ri];
          var rex = unboundIndoor[ri];
          pushSceneDoor({
            tx: nh.tx, ty: nh.ty, side: nh.side, bld: nh.bld,
            label: shortName(rex.to_name || '屋舍'),
            nodeId: rex.to,
            streetId: sc.node_id || '',
          });
        }
      }

      // Refresh pendingEnterDoor reference if preserved across an outdoor-to-outdoor street crossing
      if (liveState.pendingEnterDoor) {
        var matchedPending = null;
        for (var pdi = 0; pdi < liveState.sceneDoors.length; pdi++) {
          if (liveState.sceneDoors[pdi].nodeId === liveState.pendingEnterDoor.nodeId) {
            matchedPending = liveState.sceneDoors[pdi];
            break;
          }
        }
        liveState.pendingEnterDoor = matchedPending;
      }
    }

    // Rebuild outdoor exits ONLY on node change (NEVER re-shuffle on 2s heartbeat!)
    if (nodeChanged || (liveState.sceneExits.length === 0 && outdoorExits.length > 0)) {
      // 4. Place ALL outdoor exits at their TRUE 1:1 5m coordinates (ZERO 18m fake-trailhead teleports!).
      //    Walking on foot strictly traverses real ground at 1.4~3.8 m/s; long inter-town routes use carriages/barges!
      liveState.sceneExits = [];
      liveState.wildTiles.clear();
      outdoorExits.forEach(function (oex, idx) {
        var trueDst = resolveNodeAnchor(oex.to, oex.to_pos);
        if (!trueDst) {
          var fbVec = cleanDirVec(oex.dir) || [Math.cos(idx * 1.5), Math.sin(idx * 1.5)];
          trueDst = [anchor[0] + fbVec[0] * 10, anchor[1] + fbVec[1] * 10];
        }
        var rawDistTiles = Math.hypot(trueDst[0] - anchor[0], trueDst[1] - anchor[1]);
        var rawDistM = Math.round(rawDistTiles * TILE_M);
        var isFar = rawDistTiles > 28;
        var safeEx = isFar ? trueDst : findNearestWalkable(trueDst[0], trueDst[1]);
        var distSuffix = '';
        if (rawDistM >= 800) {
          distSuffix = ' · ' + (rawDistM / 1000).toFixed(1) + 'km';
        } else if (rawDistM >= 80) {
          distSuffix = ' · ' + rawDistM + 'm';
        }
        liveState.sceneExits.push({
          tx: safeEx[0],
          ty: safeEx[1],
          to: oex.to,
          dir: String(oex.dir || '').replace(/（[^）]*）/g, '').trim(),
          label: shortName(oex.to_name || oex.dir || '前往') + distSuffix,
          radius: isFar ? 4.0 : 1.45,
          isFar: isFar,
          distM: rawDistM,
        });
      });
    }

    // Persistent NPC state keyed by immutable actor_id (ZERO teleport on 2s polls; real road-BFS street walking, ZERO jitter & ZERO snap-back!)
    var people = Array.isArray(sc.npcs) ? sc.npcs : (Array.isArray(sc.people) ? sc.people : []);
    var nowNpc = performance.now();
    var bigTeleport = !liveState.prevNodeId || Math.hypot(liveState.x - anchor[0], liveState.y - anchor[1]) > 45;
    if (bigTeleport) {
      liveState.npcMap.clear();
      liveState.townCrowdMap.clear();
      liveState.townCrowd = [];
    }
    var incomingIds = new Set();
    var firstPopulate = (liveState.npcMap.size === 0);

    people.slice(0, 14).forEach(function (p, idx) {
      var pid = String(p.actor_id || p.id || p.resident_id || ('npc_' + idx));
      incomingIds.add(pid);
      var pname = String(p.name || p.label || '旅').trim();
      var glyphSrc = pname.indexOf('陌生的') === 0 ? pname.slice(3) : pname;
      var glyph = glyphSrc.charAt(0) || '人';
      var idSeed = 0;
      for (var ci = 0; ci < pid.length; ci++) idSeed = ((idSeed * 31) + pid.charCodeAt(ci)) | 0;
      idSeed = Math.abs(idSeed);

      var existing = liveState.npcMap.get(pid);
      if (existing) {
        existing.name = pname;
        existing.glyph = glyph;
        existing.isPlayerPeer = !!p.is_player;
        existing.homeNode = p.home_node || existing.homeNode || '';
        existing.workNode = p.work_node || existing.workNode || '';
        existing.nextNode = p.next_node || '';
        existing.nodeId = sc.node_id || existing.nodeId || '';
        existing.leaving = false;
        existing.missingSince = 0;
        existing.anchorX = anchor[0];
        existing.anchorY = anchor[1];
        return;
      }

      // Seamless handoff from townCrowdMap if already walking nearby on the street (ZERO teleport!)
      var fromCrowd = liveState.townCrowdMap.get(pid);
      var spawnPos = null;
      var initPath = [];
      if (fromCrowd && Math.hypot(fromCrowd.x - anchor[0], fromCrowd.y - anchor[1]) <= 36) {
        spawnPos = [fromCrowd.x, fromCrowd.y];
        initPath = Array.isArray(fromCrowd.path) ? fromCrowd.path.slice() : [];
        liveState.townCrowdMap.delete(pid);
      } else {
        spawnPos = pickSpacedStreetPoint(sc.node_id || '', anchor, p.home_node || '', p.work_node || '', idSeed, !firstPopulate);
      }
      var goalPt = pickNextStreetTarget(spawnPos[0], spawnPos[1], sc.node_id || '', anchor, p.home_node || '', p.work_node || '', p.next_node || '', idSeed, nowNpc);
      if (initPath.length === 0 && goalPt) {
        initPath = findStreetPath(spawnPos[0], spawnPos[1], goalPt[0], goalPt[1], idSeed, 220);
      }
      var initAng = initPath.length > 0 ? Math.atan2(initPath[0][1] - spawnPos[1], initPath[0][0] - spawnPos[0]) : 0;
      liveState.npcMap.set(pid, {
        id: pid,
        nodeId: sc.node_id || '',
        homeNode: p.home_node || '',
        workNode: p.work_node || '',
        nextNode: p.next_node || '',
        name: pname,
        glyph: glyph,
        x: spawnPos[0],
        y: spawnPos[1],
        path: initPath,
        anchorX: anchor[0],
        anchorY: anchor[1],
        angle: initAng,
        walkPhase: 0,
        isMoving: false,
        speed: 0.96 + (idSeed % 5) * 0.10,
        pauseUntil: firstPopulate ? (nowNpc + 1600 + (idSeed % 6) * 900) : (nowNpc + 200),
        presenceAlpha: fromCrowd ? 1.0 : 0.0,
        alpha: fromCrowd ? 1.0 : 0.0,
        leaving: false,
        missingSince: 0,
        seed: idSeed,
        isPlayerPeer: !!p.is_player,
      });
    });

    // Departed NPCs: grace period before walking smoothly away along real road (NEVER instant pop or snap-back!)
    liveState.npcMap.forEach(function (npc) {
      if (!incomingIds.has(npc.id)) {
        if (!npc.missingSince) npc.missingSince = nowNpc;
        if (!npc.leaving && (nowNpc - npc.missingSince) > 4500) {
          npc.leaving = true;
          npc.pauseUntil = 0;
          var exitPt = null;
          if (liveState.sceneExits.length > 0) {
            var bestEx = liveState.sceneExits[npc.seed % liveState.sceneExits.length];
            exitPt = [bestEx.tx, bestEx.ty];
          }
          if (exitPt) {
            npc.path = findStreetPath(npc.x, npc.y, exitPt[0], exitPt[1], npc.seed, 180);
          }
        }
      }
    });
    liveState.scenePeople = Array.from(liveState.npcMap.values());
    if (Array.isArray(sc.town_outdoor_npcs)) {
      setTownOutdoorNpcs(sc.town_outdoor_npcs);
    }
  }

  function pickResidentTunicColor(role, race, seed) {
    var r = String(role || '');
    if (/[船漁網水手鹽帆]/.test(r)) return '#2c5b82';
    if (/[苦力鍛鐵匠煤木]/.test(r)) return '#8a4c28';
    if (/[商記籌攤販掌櫃]/.test(r)) return '#9c6c22';
    if (/[藥草林獵]/.test(r) || String(race || '') === '精靈') return '#3b6d49';
    var pal = ['#2a4a6b', '#6d4b3c', '#3c5d63', '#7a5230', '#485a73'];
    return pal[seed % pal.length];
  }

  function drawWorkshopAtmosphere(ctx, w2s, viewW, viewH, s, now) {
    if (!shared.townBlueprints || shared.townBlueprints.size === 0) return;
    var tSec = now * 0.001;
    ctx.save();
    shared.townBlueprints.forEach(function (bp) {
      if (!bp) return;
      var entries = [];
      if (bp.permanentDoors && bp.permanentDoors.size > 0) {
        bp.permanentDoors.forEach(function (d) { entries.push(d); });
      }
      if (bp.shopDoorsByKey && bp.shopDoorsByKey.size > 0) {
        bp.shopDoorsByKey.forEach(function (d) { entries.push(d); });
      }
      for (var i = 0; i < entries.length; i++) {
        var d = entries[i];
        if (!d || !d.nodeId) continue;
        var isForge = d.nodeId.indexOf('bal_forge') >= 0;
        var isHearth = isForge || d.nodeId.indexOf('tavern') >= 0 || d.nodeId.indexOf('shack') >= 0
          || d.nodeId.indexOf('teahouse') >= 0 || d.nodeId.indexOf('inn') >= 0 || d.nodeId.indexOf('canteen') >= 0;
        if (!isHearth) continue;
        var sp = w2s(d.tx + 0.62, d.ty + 0.30);
        if (sp[0] < -32 || sp[0] > viewW + 32 || sp[1] < -32 || sp[1] > viewH + 32) continue;
        for (var p = 0; p < 3; p++) {
          var phase = (tSec * (isForge ? 0.52 : 0.36) + p * 0.333 + (d.tx * 0.17)) % 1;
          var px = sp[0] + Math.sin(tSec * 1.4 + p * 2.1 + d.ty) * (s * 0.14) + phase * (s * 0.22);
          var py = sp[1] - phase * (s * 0.85);
          var pr = Math.max(1.8, (0.09 + phase * 0.18) * s);
          var alpha = Math.sin(phase * Math.PI) * (isForge ? 0.34 : 0.24);
          ctx.fillStyle = isForge
            ? ('rgba(130, 126, 122, ' + alpha.toFixed(3) + ')')
            : ('rgba(232, 224, 210, ' + alpha.toFixed(3) + ')');
          ctx.beginPath(); ctx.arc(px, py, pr, 0, Math.PI * 2); ctx.fill();
        }
        if (isForge) {
          var sparkPhase = (tSec * 2.1 + d.tx * 0.31) % 1;
          var sx = sp[0] + Math.cos(tSec * 5.2 + d.ty) * (s * 0.12);
          var sy = sp[1] - sparkPhase * (s * 0.55);
          ctx.fillStyle = 'rgba(255, 168, 56, ' + (Math.sin(sparkPhase * Math.PI) * 0.85).toFixed(3) + ')';
          ctx.beginPath(); ctx.arc(sx, sy, Math.max(1.2, s * 0.05), 0, Math.PI * 2); ctx.fill();
        }
      }
    });
    ctx.restore();
  }

  // === REAL ROAD-NETWORK BFS & DOOR-TO-DOOR PEDESTRIAN ENGINE ===
  // Replaces single-point street-blob wandering + straight-line wall banging + poll snap-back!
  var _streetRoadCache = new Map();

  function isUnderTreeCanopy(wx, wy) {
    var nearTrees = queryTreesInRect(wx - 1.6, wy - 1.6, wx + 1.6, wy + 1.6);
    for (var ti = 0; ti < nearTrees.length; ti++) {
      var tr = nearTrees[ti];
      var cRad = Math.max(0.65, ((tr.size_m || 4.5) / TILE_M) * 0.42);
      if (Math.hypot(wx - tr.tx, wy - tr.ty) < cRad) return true;
    }
    return false;
  }

  function isStreetRoadTile(tx, ty) {
    var t = sampleTileFull(tx, ty);
    if (!t || t.bld !== BLD_NONE) return false;
    var isRoadOrPier = !!(t.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER));
    if (!isRoadOrPier) return false;
    if (!canStandAt(tx + 0.5, ty + 0.5)) return false;
    if (isUnderTreeCanopy(tx + 0.5, ty + 0.5)) return false;
    return true;
  }

  function findNearestRoadTile(wx, wy, maxR) {
    var bx = Math.floor(wx), by = Math.floor(wy);
    if (isStreetRoadTile(bx, by)) return [bx, by];
    var lim = maxR || 7;
    var best = null, bestD = Infinity;
    for (var r = 1; r <= lim; r++) {
      for (var dy = -r; dy <= r; dy++) {
        for (var dx = -r; dx <= r; dx++) {
          if (Math.abs(dx) !== r && Math.abs(dy) !== r) continue;
          if (isStreetRoadTile(bx + dx, by + dy)) {
            var d = Math.hypot((bx + dx + 0.5) - wx, (by + dy + 0.5) - wy);
            if (d < bestD) { bestD = d; best = [bx + dx, by + dy]; }
          }
        }
      }
      if (best) return best;
    }
    var fw = findNearestWalkable(wx, wy);
    return [Math.floor(fw[0]), Math.floor(fw[1])];
  }

  function resolveRealDoorPoint(nodeId) {
    if (!nodeId || typeof nodeId !== 'string') return null;
    if (Array.isArray(liveState.sceneDoors) && liveState.sceneDoors.length > 0) {
      for (var i = 0; i < liveState.sceneDoors.length; i++) {
        var d = liveState.sceneDoors[i];
        if (d.nodeId === nodeId) {
          var dv = DOOR_VEC[d.side] || [0, 1];
          var px = d.tx + 0.5 + dv[0];
          var py = d.ty + 0.5 + dv[1];
          if (canStandAt(px, py)) return [px, py];
        }
      }
    }
    var m = /^oi:([^:]+):(.+)$/.exec(nodeId);
    if (m && shared.townBySlug && shared.townBySlug.has(m[1])) {
      var tw = shared.townBySlug.get(m[1]);
      var bp = shared.townBlueprints.get(m[1]);
      if (!bp && tw) { bp = buildTownBlueprint(tw); shared.townBlueprints.set(m[1], bp); }
      if (bp) {
        var hit = null;
        if (bp.permanentDoors && bp.permanentDoors.size > 0) {
          bp.permanentDoors.forEach(function (pd) { if (!hit && pd.nodeId === nodeId) hit = pd; });
        }
        if (!hit && bp.shopDoorsByKey && bp.shopDoorsByKey.has(m[2])) {
          hit = bp.shopDoorsByKey.get(m[2]);
        }
        if (hit) {
          var dv2 = DOOR_VEC[hit.side] || [0, 1];
          var px2 = hit.tx + 0.5 + dv2[0];
          var py2 = hit.ty + 0.5 + dv2[1];
          if (canStandAt(px2, py2)) return [px2, py2];
        }
      }
    }
    return null;
  }

  function getStreetRoadTilesForNode(nodeId, fallbackAnchor) {
    var key = (nodeId || '') + '|' + Math.round(fallbackAnchor[0]) + ',' + Math.round(fallbackAnchor[1]);
    var cached = _streetRoadCache.get(key);
    if (cached && cached.length > 0) return cached;
    var out = [];
    var seen = new Set();
    var addTile = function (tx, ty) {
      var k = tx + ',' + ty;
      if (seen.has(k)) return;
      seen.add(k);
      out.push([tx, ty]);
    };
    // 1. Real house & shop doorfronts belonging to this street
    if (nodeId && Array.isArray(liveState.sceneDoors)) {
      for (var i = 0; i < liveState.sceneDoors.length; i++) {
        var d = liveState.sceneDoors[i];
        if (d.streetId === nodeId) {
          var dv = DOOR_VEC[d.side] || [0, 1];
          var fx = d.tx + dv[0], fy = d.ty + dv[1];
          if (isStreetRoadTile(fx, fy)) addTile(fx, fy);
        }
      }
    }
    // 2. BFS along connected street/bridge/pier road tiles up to radius 9 tiles so crowd spreads along the ENTIRE street!
    var seedTile = findNearestRoadTile(fallbackAnchor[0], fallbackAnchor[1], 7);
    var q = [[seedTile[0], seedTile[1], 0]];
    var vis = new Set([seedTile[0] + ',' + seedTile[1]]);
    if (isStreetRoadTile(seedTile[0], seedTile[1])) addTile(seedTile[0], seedTile[1]);
    var qi = 0;
    while (qi < q.length && out.length < 56) {
      var cur = q[qi++];
      if (cur[2] >= 9) continue;
      for (var dir = 0; dir < 4; dir++) {
        var nx = cur[0] + DOOR_VEC[dir][0];
        var ny = cur[1] + DOOR_VEC[dir][1];
        var nk = nx + ',' + ny;
        if (vis.has(nk)) continue;
        vis.add(nk);
        if (!isStreetRoadTile(nx, ny)) continue;
        addTile(nx, ny);
        q.push([nx, ny, cur[2] + 1]);
      }
    }
    if (out.length === 0) out.push(seedTile);
    if (_streetRoadCache.size > 256) _streetRoadCache.clear();
    _streetRoadCache.set(key, out);
    return out;
  }

  function lanePointForTile(tx, ty, seed) {
    var t = sampleTileFull(tx, ty);
    var offX = ((seed % 5) - 2) * 0.11;
    var offY = (((seed >> 3) % 5) - 2) * 0.11;
    if (t && (t.ov & OV_PIER)) {
      offX *= 0.45;
      offY *= 0.45;
    }
    var wx = tx + 0.5 + offX;
    var wy = ty + 0.5 + offY;
    return canStandAt(wx, wy) ? [wx, wy] : [tx + 0.5, ty + 0.5];
  }

  function isSpotCrowdedByOthers(wx, wy, ignoreId, minSpacing) {
    var thr = minSpacing || 0.46;
    var hit = false;
    if (liveState.townCrowdMap && liveState.townCrowdMap.size > 0) {
      liveState.townCrowdMap.forEach(function (tc, k) {
        if (hit || k === ignoreId) return;
        if (Math.hypot(tc.x - wx, tc.y - wy) < thr) hit = true;
      });
      if (hit) return true;
    }
    if (liveState.npcMap && liveState.npcMap.size > 0) {
      liveState.npcMap.forEach(function (sp, k) {
        if (hit || k === ignoreId) return;
        if (Math.hypot(sp.x - wx, sp.y - wy) < thr) hit = true;
      });
      if (hit) return true;
    }
    return false;
  }

  function pickSpacedStreetPoint(nodeId, fallbackAnchor, homeNode, workNode, seed, preferOuterEdge) {
    // Prefer real work/home doorfront if right along this street
    var doorCand = resolveRealDoorPoint(workNode) || resolveRealDoorPoint(homeNode);
    if (doorCand && Math.hypot(doorCand[0] - fallbackAnchor[0], doorCand[1] - fallbackAnchor[1]) <= 12) {
      if (!isSpotCrowdedByOthers(doorCand[0], doorCand[1], '', 0.45)) return doorCand;
    }
    var roadTiles = getStreetRoadTilesForNode(nodeId, fallbackAnchor);
    var n = roadTiles.length;
    var best = null;
    for (var tries = 0; tries < Math.min(18, n); tries++) {
      var idx = (seed + tries * 7) % n;
      var rt = roadTiles[idx];
      if (preferOuterEdge && tries < 6 && Math.hypot(rt[0] + 0.5 - fallbackAnchor[0], rt[1] + 0.5 - fallbackAnchor[1]) < 3.0) {
        continue;
      }
      var pt = lanePointForTile(rt[0], rt[1], seed + tries);
      if (!best) best = pt;
      if (!isSpotCrowdedByOthers(pt[0], pt[1], '', 0.48)) return pt;
    }
    return best || lanePointForTile(roadTiles[0][0], roadTiles[0][1], seed);
  }

  function findStreetPath(sx, sy, gx, gy, seed, maxExpansions) {
    var st = findNearestRoadTile(sx, sy, 6);
    var gt = findNearestRoadTile(gx, gy, 6);
    var endPt = lanePointForTile(gt[0], gt[1], seed);
    if (st[0] === gt[0] && st[1] === gt[1]) {
      return Math.hypot(endPt[0] - sx, endPt[1] - sy) > 0.15 ? [endPt] : [];
    }
    var manhattan = Math.abs(gt[0] - st[0]) + Math.abs(gt[1] - st[1]);
    if (manhattan > 44) return [];
    var cap = maxExpansions || 260;
    var startKey = st[0] + ',' + st[1];
    var goalKey = gt[0] + ',' + gt[1];
    var qx = [st[0]], qy = [st[1]];
    var parent = new Map();
    parent.set(startKey, null);
    var found = false;
    var qi = 0;
    while (qi < qx.length && qi < cap) {
      var cx0 = qx[qi], cy0 = qy[qi];
      qi++;
      var ck = cx0 + ',' + cy0;
      if (ck === goalKey) { found = true; break; }
      for (var d = 0; d < 4; d++) {
        var nx = cx0 + DOOR_VEC[d][0];
        var ny = cy0 + DOOR_VEC[d][1];
        var nk = nx + ',' + ny;
        if (parent.has(nk)) continue;
        if (nk !== goalKey && !isStreetRoadTile(nx, ny)) continue;
        parent.set(nk, ck);
        qx.push(nx);
        qy.push(ny);
      }
    }
    if (!found) return [];
    var rev = [];
    var curK = goalKey;
    while (curK && curK !== startKey) {
      var sp = curK.split(',');
      rev.push([Number(sp[0]), Number(sp[1])]);
      curK = parent.get(curK);
    }
    rev.reverse();
    // Collapse collinear straight tiles into clean corner waypoints + final tile
    var pts = [];
    var prevX = st[0], prevY = st[1];
    for (var i = 0; i < rev.length; i++) {
      var tx = rev[i][0], ty = rev[i][1];
      var isLast = (i === rev.length - 1);
      if (!isLast) {
        var nx2 = rev[i + 1][0], ny2 = rev[i + 1][1];
        if ((tx - prevX) === (nx2 - tx) && (ty - prevY) === (ny2 - ty)) {
          prevX = tx; prevY = ty;
          continue;
        }
      }
      pts.push(lanePointForTile(tx, ty, seed));
      prevX = tx; prevY = ty;
    }
    return pts;
  }

  function pickNextStreetTarget(curX, curY, nodeId, anchor, homeNode, workNode, nextNode, seed, nowMs) {
    // 1. Real backend next_node route step (if within walking distance in same town)
    if (nextNode) {
      var nDoor = resolveRealDoorPoint(nextNode) || resolveNodeAnchor(nextNode, null, true);
      if (nDoor) {
        var nd = Math.hypot(nDoor[0] - curX, nDoor[1] - curY);
        if (nd > 0.8 && nd <= 32) return nDoor;
      }
    }
    // 2. Alternate purposefully between real work doorfront, real home doorfront (if nearby in same town), and tiles along the full street
    var phase = Math.floor(hash2(seed + 19, Math.floor(nowMs * 0.00015), 733) * 10);
    if (phase < 3 && workNode) {
      var wd = resolveRealDoorPoint(workNode);
      if (wd && Math.hypot(wd[0] - curX, wd[1] - curY) > 1.2 && Math.hypot(wd[0] - curX, wd[1] - curY) <= 24) return wd;
    } else if (phase < 5 && homeNode) {
      var hd = resolveRealDoorPoint(homeNode);
      if (hd && Math.hypot(hd[0] - curX, hd[1] - curY) > 1.2 && Math.hypot(hd[0] - curX, hd[1] - curY) <= 24) return hd;
    }
    // 3. Stroll smoothly to another road tile along the SAME street (spread along the entire street length, never a tight blob!)
    var roadTiles = getStreetRoadTilesForNode(nodeId, anchor);
    var len = roadTiles.length;
    for (var tries = 0; tries < 8; tries++) {
      var pickIdx = Math.floor(hash2(seed + tries * 17, Math.floor(nowMs * 0.0003) + tries * 31, 743) * len) % len;
      var rt = roadTiles[pickIdx];
      var pt = lanePointForTile(rt[0], rt[1], seed);
      var dist = Math.hypot(pt[0] - curX, pt[1] - curY);
      if (dist >= 1.8 && dist <= 14 && !isSpotCrowdedByOthers(pt[0], pt[1], '', 0.50)) return pt;
    }
    return null;
  }

  function advanceActorAlongPath(actor, dt, now, isLeaving) {
    if (!actor.path || actor.path.length === 0) {
      actor.isMoving = false;
      actor.walkPhase = 0;
      return false;
    }
    var wp = actor.path[0];
    var dx = wp[0] - actor.x, dy = wp[1] - actor.y;
    var dist = Math.hypot(dx, dy);
    if (dist <= 0.14) {
      actor.path.shift();
      if (actor.path.length === 0) {
        actor.isMoving = false;
        actor.walkPhase = 0;
        return true; // arrived cleanly!
      }
      return false;
    }
    var spd = ((isLeaving ? actor.speed * 1.15 : actor.speed) / TILE_M);
    var step = Math.min(dist, spd * dt);
    var ux = dx / dist, uy = dy / dist;
    var nx = actor.x + ux * step, ny = actor.y + uy * step;
    if (canStandAt(nx, ny)) {
      actor.x = nx;
      actor.y = ny;
      actor.angle = Math.atan2(uy, ux);
      actor.isMoving = true;
      actor.walkPhase = (actor.walkPhase || 0) + dt * 5.2;
      return false;
    }
    // Single-axis clean slide ONLY if it strictly reduces distance to waypoint (ZERO wall-corner oscillation!)
    var moved = false;
    if (Math.abs(dx) > 0.02 && canStandAt(nx, actor.y)) {
      actor.x = nx; moved = true;
    } else if (Math.abs(dy) > 0.02 && canStandAt(actor.x, ny)) {
      actor.y = ny; moved = true;
    }
    if (moved) {
      actor.angle = Math.atan2(uy, ux);
      actor.isMoving = true;
      actor.walkPhase = (actor.walkPhase || 0) + dt * 5.2;
      return false;
    }
    // Blocked unexpectedly: stop cleanly instead of jittering in place!
    actor.path = [];
    actor.isMoving = false;
    actor.walkPhase = 0;
    actor.pauseUntil = now + 2600 + ((actor.seed * 41) % 2400);
    return false;
  }

  function setTownOutdoorNpcs(rawList) {
    if (!shared.ready || !Array.isArray(rawList)) return;
    var nowT = performance.now();
    var seen = new Set();
    for (var i = 0; i < rawList.length; i++) {
      var p = rawList[i];
      if (!p || !p.node_id) continue;
      var pid = String(p.actor_id || p.id || '');
      if (!pid) continue;
      if (liveState.npcMap.has(pid)) continue;
      var anc = (Number.isFinite(p.tx) && Number.isFinite(p.ty))
        ? [p.tx, p.ty]
        : resolveNodeAnchor(p.node_id, p.pos || null, true);
      if (!anc) continue;
      seen.add(pid);
      var pname = String(p.name || p.role || '旅').trim();
      var gSrc = pname.indexOf('陌生的') === 0 ? pname.slice(3) : pname;
      var glyph = gSrc.charAt(0) || '人';
      var idSeed = 0;
      for (var ci = 0; ci < pid.length; ci++) idSeed = ((idSeed * 31) + pid.charCodeAt(ci)) | 0;
      idSeed = Math.abs(idSeed);
      var col = pickResidentTunicColor(p.role, p.race, idSeed);

      var ex = liveState.townCrowdMap.get(pid);
      if (ex) {
        ex.name = pname;
        ex.glyph = glyph;
        ex.color = col;
        ex.homeNode = p.home_node || ex.homeNode || '';
        ex.workNode = p.work_node || ex.workNode || '';
        ex.nextNode = p.next_node || '';
        ex.missingSince = 0;
        if (ex.nodeId !== p.node_id) {
          ex.nodeId = p.node_id;
          ex.anchorX = anc[0];
          ex.anchorY = anc[1];
          // Same-town movement: ALWAYS walk cleanly via road BFS from current (ex.x, ex.y) — ZERO mid-walk snap-back!
          var distToNew = Math.hypot(ex.x - anc[0], ex.y - anc[1]);
          if (distToNew > 65) {
            var spFar = pickSpacedStreetPoint(p.node_id, anc, ex.homeNode, ex.workNode, idSeed, false);
            ex.x = spFar[0]; ex.y = spFar[1];
            ex.path = [];
            ex.isMoving = false;
            ex.walkPhase = 0;
          } else {
            var newGoal = pickSpacedStreetPoint(p.node_id, anc, ex.homeNode, ex.workNode, idSeed, false);
            ex.path = findStreetPath(ex.x, ex.y, newGoal[0], newGoal[1], idSeed, 260);
            ex.pauseUntil = nowT;
          }
        }
        continue;
      }

      var sp = pickSpacedStreetPoint(p.node_id, anc, p.home_node || '', p.work_node || '', idSeed, false);
      var initTarget = pickNextStreetTarget(sp[0], sp[1], p.node_id, anc, p.home_node || '', p.work_node || '', p.next_node || '', idSeed, nowT);
      var initPath = initTarget ? findStreetPath(sp[0], sp[1], initTarget[0], initTarget[1], idSeed, 200) : [];
      liveState.townCrowdMap.set(pid, {
        id: pid,
        nodeId: p.node_id,
        homeNode: p.home_node || '',
        workNode: p.work_node || '',
        nextNode: p.next_node || '',
        name: pname,
        glyph: glyph,
        color: col,
        x: sp[0],
        y: sp[1],
        path: initPath,
        anchorX: anc[0],
        anchorY: anc[1],
        angle: initPath.length > 0 ? Math.atan2(initPath[0][1] - sp[1], initPath[0][0] - sp[0]) : 0,
        walkPhase: 0,
        isMoving: false,
        alpha: 1.0,
        sightAlpha: computePlayerSightAlpha(sp[0], sp[1]),
        missingSince: 0,
        speed: 0.88 + (idSeed % 5) * 0.10,
        pauseUntil: nowT + 1400 + ((idSeed * 53) % 3600),
        seed: idSeed,
      });
    }
    // Grace period (18s) before removing an NPC absent from a poll snapshot — eliminates poll-jitter pop/snap-back!
    var stale = [];
    liveState.townCrowdMap.forEach(function (v, k) {
      if (!seen.has(k)) {
        if (!v.missingSince) v.missingSince = nowT;
        if (nowT - v.missingSince > 18000) stale.push(k);
      }
    });
    for (var si = 0; si < stale.length; si++) liveState.townCrowdMap.delete(stale[si]);
    liveState.townCrowd = Array.from(liveState.townCrowdMap.values());
    return liveState.townCrowd.length;
  }

  // Smooth per-frame NPC street walking + mortal proximity sight-radius & building/wall line-of-sight occlusion!
  var NPC_SIGHT_INNER_TILES = 6.5;  // <= 32.5m: full crisp presence
  var NPC_SIGHT_OUTER_TILES = 11.2; // 32.5m..56m: smooth fade-out into fog/distance; > 56m strictly invisible in main game!

  function hasPlayerSightLine(wx, wy) {
    var dx = wx - liveState.x;
    var dy = wy - liveState.y;
    var dist = Math.hypot(dx, dy);
    if (dist <= 1.25) return true;
    var steps = Math.min(22, Math.ceil(dist / 0.55));
    var pTx = Math.floor(liveState.x), pTy = Math.floor(liveState.y);
    var wTx = Math.floor(wx), wTy = Math.floor(wy);
    var prevTx = pTx, prevTy = pTy;
    for (var i = 1; i < steps; i++) {
      var f = i / steps;
      var tx = Math.floor(liveState.x + dx * f);
      var ty = Math.floor(liveState.y + dy * f);
      if (tx === prevTx && ty === prevTy) continue;
      if ((tx === pTx && ty === pTy) || (tx === wTx && ty === wTy)) continue;
      prevTx = tx; prevTy = ty;
      var t = sampleTileFull(tx, ty);
      if (t && (t.bld !== BLD_NONE || (t.ov & OV_WALL))) return false;
    }
    return true;
  }

  function computePlayerSightAlpha(wx, wy) {
    if (!shared.ready) return 0;
    var pDist = Math.hypot(wx - liveState.x, wy - liveState.y);
    if (pDist > NPC_SIGHT_OUTER_TILES) return 0;
    if (!hasPlayerSightLine(wx, wy)) return 0;
    if (pDist <= NPC_SIGHT_INNER_TILES) return 1.0;
    var t = (pDist - NPC_SIGHT_INNER_TILES) / (NPC_SIGHT_OUTER_TILES - NPC_SIGHT_INNER_TILES);
    return 1 - (t * t * (3 - 2 * t));
  }

  function stepScenePeople(dt, now) {
    if (liveState.townCrowd && liveState.townCrowd.length > 0) {
      for (var ci = 0; ci < liveState.townCrowd.length; ci++) {
        var tc = liveState.townCrowd[ci];
        if (tc.missingSince) {
          var fadeT = Math.max(0, 1 - (now - tc.missingSince) / 3500);
          tc.alpha = fadeT;
        } else if (tc.alpha < 1.0) {
          tc.alpha = Math.min(1.0, (tc.alpha || 0) + dt * 1.4);
        }
        var tcSightTarget = computePlayerSightAlpha(tc.x, tc.y);
        if (typeof tc.sightAlpha !== 'number') tc.sightAlpha = tcSightTarget;
        tc.sightAlpha += (tcSightTarget - tc.sightAlpha) * Math.min(1, dt * 8.5);
        if (now < (tc.pauseUntil || 0)) {
          tc.isMoving = false;
          tc.walkPhase = 0;
          continue;
        }
        if (!tc.path || tc.path.length === 0) {
          var nextPt = pickNextStreetTarget(tc.x, tc.y, tc.nodeId, [tc.anchorX, tc.anchorY], tc.homeNode, tc.workNode, tc.nextNode, tc.seed, now);
          if (nextPt) {
            tc.path = findStreetPath(tc.x, tc.y, nextPt[0], nextPt[1], tc.seed, 220);
          }
          if (!tc.path || tc.path.length === 0) {
            tc.pauseUntil = now + 3200 + ((tc.seed * 67) % 3400);
            tc.isMoving = false;
            tc.walkPhase = 0;
            continue;
          }
        }
        var arrived = advanceActorAlongPath(tc, dt, now, false);
        if (arrived) {
          tc.pauseUntil = now + 2600 + ((tc.seed * 71 + Math.floor(now * 0.01)) % 4200);
        }
      }
    }
    if (!liveState.npcMap || liveState.npcMap.size === 0) return;
    var toDelete = null;
    liveState.npcMap.forEach(function (npc, pid) {
      // 1. Smooth presence fade-in on arrival & fade-out on departure
      if (npc.leaving) {
        npc.presenceAlpha = Math.max(0, npc.presenceAlpha - dt * 0.72);
        if (npc.presenceAlpha <= 0.01) {
          if (!toDelete) toDelete = [];
          toDelete.push(pid);
          return;
        }
      } else {
        npc.presenceAlpha = Math.min(1, npc.presenceAlpha + dt * 1.25);
      }

      // 2. Smooth road-BFS street walking (ZERO wall-corner jitter, ZERO teleporting!)
      if (npc.leaving || now >= (npc.pauseUntil || 0)) {
        if (!npc.leaving && (!npc.path || npc.path.length === 0)) {
          var nTarget = pickNextStreetTarget(npc.x, npc.y, npc.nodeId, [npc.anchorX, npc.anchorY], npc.homeNode, npc.workNode, npc.nextNode, npc.seed, now);
          if (nTarget) {
            npc.path = findStreetPath(npc.x, npc.y, nTarget[0], nTarget[1], npc.seed, 220);
          }
          if (!npc.path || npc.path.length === 0) {
            npc.pauseUntil = now + 2800 + ((npc.seed * 73) % 3600);
            npc.isMoving = false;
            npc.walkPhase = 0;
          }
        }
        var arr2 = advanceActorAlongPath(npc, dt, now, npc.leaving);
        if (arr2 && !npc.leaving) {
          npc.pauseUntil = now + 2800 + ((npc.seed * 73 + Math.floor(now * 0.01)) % 4200);
        }
      } else {
        npc.isMoving = false;
        npc.walkPhase = 0;
      }

      // 3. Proximity sight-radius (<= 56m) + building/wall line-of-sight fade around the player!
      var targetAlpha = npc.presenceAlpha * computePlayerSightAlpha(npc.x, npc.y);
      npc.alpha += (targetAlpha - npc.alpha) * Math.min(1, dt * 8.5);
    });
    if (toDelete) {
      for (var di = 0; di < toDelete.length; di++) liveState.npcMap.delete(toDelete[di]);
      liveState.scenePeople = Array.from(liveState.npcMap.values());
    }
  }

  function pickDoorSideForPlayer(d, fallbackSide) {
    var s1 = (d && d.side) || fallbackSide;
    if (!d || !d.side2) return s1;
    var v1 = DOOR_VEC[s1], v2 = DOOR_VEC[d.side2];
    var d1 = Math.hypot(liveState.x - (d.tx + 0.5 + v1[0] * 0.85), liveState.y - (d.ty + 0.5 + v1[1] * 0.85));
    var d2 = Math.hypot(liveState.x - (d.tx + 0.5 + v2[0] * 0.85), liveState.y - (d.ty + 0.5 + v2[1] * 0.85));
    return d2 < d1 ? d.side2 : s1;
  }

  function rememberEnterDoorSide(d) {
    if (d && d.side2) {
      window.__OI_LAST_ENTER_SIDE = (liveState.x > d.tx + 0.5) ? 'E' : 'W';
    } else {
      window.__OI_LAST_ENTER_SIDE = null;
    }
  }

  function detectActiveDoor() {
    var best = null, bestD = Infinity;
    for (var i = 0; i < liveState.sceneDoors.length; i++) {
      var d = liveState.sceneDoors[i];
      var sides = d.side2 ? [d.side, d.side2] : [d.side];
      for (var si = 0; si < sides.length; si++) {
        var dv = DOOR_VEC[sides[si]];
        var doorX = d.tx + 0.5 + dv[0] * 0.5;
        var doorY = d.ty + 0.5 + dv[1] * 0.5;
        var outward = (liveState.x - doorX) * dv[0] + (liveState.y - doorY) * dv[1];
        var lateral = Math.abs((liveState.x - doorX) * (-dv[1]) + (liveState.y - doorY) * dv[0]);
        if (outward >= 0.04 && outward <= 0.55 && lateral <= 0.40) {
          var dist = Math.hypot(outward, lateral);
          if (dist < bestD) { bestD = dist; best = d; }
        }
      }
    }
    return best;
  }

  // Lightweight bounded 5m tile A* so clicking any visible house/street around corners walks cleanly along roads without getting stuck on walls!
  function planLocalWalkPath(fromX, fromY, toX, toY) {
    var totalDist = Math.hypot(toX - fromX, toY - fromY);
    if (totalDist <= 1.25) return [[toX, toY]];
    // Fast clear-line check first (zero detour when straight line is open!)
    var raySteps = Math.max(2, Math.ceil(totalDist / 0.32));
    var rayClear = true;
    for (var rs = 1; rs < raySteps; rs++) {
      var t = rs / raySteps;
      if (!canStandAt(fromX + (toX - fromX) * t, fromY + (toY - fromY) * t)) {
        rayClear = false;
        break;
      }
    }
    if (rayClear) return [[toX, toY]];
    if (totalDist > 42) return [[toX, toY]];

    var sx = Math.floor(fromX), sy = Math.floor(fromY);
    var gx = Math.floor(toX), gy = Math.floor(toY);
    if (!canStandAt(gx + 0.5, gy + 0.5)) {
      var nearGoal = findNearestWalkable(toX, toY);
      gx = Math.floor(nearGoal[0]);
      gy = Math.floor(nearGoal[1]);
    }
    if (sx === gx && sy === gy) return [[toX, toY]];

    var minX = Math.min(sx, gx) - 10, maxX = Math.max(sx, gx) + 10;
    var minY = Math.min(sy, gy) - 10, maxY = Math.max(sy, gy) + 10;
    var spanX = maxX - minX + 1;
    var spanY = maxY - minY + 1;
    var totalCells = spanX * spanY;
    var gScore = new Float32Array(totalCells);
    gScore.fill(1e9);
    var parentIdx = new Int32Array(totalCells);
    parentIdx.fill(-1);
    var closed = new Uint8Array(totalCells);
    var walkCache = new Int8Array(totalCells); // 0 unknown, 1 walk, -1 blocked

    function cellWalkable(cx, cy) {
      if (cx < minX || cx > maxX || cy < minY || cy > maxY) return false;
      var ci = (cy - minY) * spanX + (cx - minX);
      var wv = walkCache[ci];
      if (wv === 0) {
        wv = canStandAt(cx + 0.5, cy + 0.5) ? 1 : -1;
        walkCache[ci] = wv;
      }
      return wv === 1;
    }

    var startIdx = (sy - minY) * spanX + (sx - minX);
    var goalIdx = (gy - minY) * spanX + (gx - minX);
    gScore[startIdx] = 0;
    var open = [{ idx: startIdx, x: sx, y: sy, f: Math.hypot(gx - sx, gy - sy) }];
    var dirs = [
      [1, 0, 1], [-1, 0, 1], [0, 1, 1], [0, -1, 1],
      [1, 1, 1.414], [1, -1, 1.414], [-1, 1, 1.414], [-1, -1, 1.414],
    ];
    var expanded = 0;
    var found = false;
    while (open.length > 0 && expanded < 1400) {
      var bestO = 0;
      for (var oi = 1; oi < open.length; oi++) {
        if (open[oi].f < open[bestO].f) bestO = oi;
      }
      var cur = open[bestO];
      open[bestO] = open[open.length - 1];
      open.pop();
      if (closed[cur.idx]) continue;
      closed[cur.idx] = 1;
      expanded++;
      if (cur.idx === goalIdx) { found = true; break; }
      var curG = gScore[cur.idx];
      for (var di = 0; di < dirs.length; di++) {
        var dx = dirs[di][0], dy = dirs[di][1], cost = dirs[di][2];
        var nx = cur.x + dx, ny = cur.y + dy;
        if (!cellWalkable(nx, ny)) continue;
        if (dx !== 0 && dy !== 0 && (!cellWalkable(cur.x + dx, cur.y) || !cellWalkable(cur.x, cur.y + dy))) continue;
        var nIdx = (ny - minY) * spanX + (nx - minX);
        if (closed[nIdx]) continue;
        var ng = curG + cost;
        if (ng < gScore[nIdx]) {
          gScore[nIdx] = ng;
          parentIdx[nIdx] = cur.idx;
          open.push({ idx: nIdx, x: nx, y: ny, f: ng + Math.hypot(gx - nx, gy - ny) });
        }
      }
    }
    if (!found) return [[toX, toY]];
    var rev = [];
    var trace = goalIdx;
    while (trace !== -1 && trace !== startIdx) {
      var rx = minX + (trace % spanX);
      var ry = minY + Math.floor(trace / spanX);
      rev.push([rx + 0.5, ry + 0.5]);
      trace = parentIdx[trace];
    }
    rev.reverse();
    if (rev.length > 0) rev[rev.length - 1] = [toX, toY];
    else rev.push([toX, toY]);
    return rev;
  }

  function setWalkGoal(toX, toY) {
    var path = planLocalWalkPath(liveState.x, liveState.y, toX, toY);
    if (path.length > 0) {
      liveState.targetX = path[0][0];
      liveState.targetY = path[0][1];
      liveState.walkPath = path.slice(1);
    } else {
      liveState.targetX = toX;
      liveState.targetY = toY;
      liveState.walkPath = [];
    }
  }

  function mount(container, opts) {
    opts = opts || {};
    var isModal = !!opts.isModal;
    var isAtlas = !!opts.atlasMode;
    var hideBuiltInControls = !!opts.hideBuiltInControls;
    if (isModal) shared.modalCount++;
    if (!isAtlas) {
      shared.nonAtlasCount++;
      startLiveLayerPolling();
    }
    var onMoveNode = opts.onMoveNode || function () {};
    var onSyncPos5m = typeof opts.onSyncPos5m === 'function' ? opts.onSyncPos5m : null;
    var onTalkPerson = opts.onTalkPerson || function () {};
    var onInspectProp = opts.onInspectProp || function () {};
    var onZoomModeChange = opts.onZoomModeChange || null;
    var onRenderOverlay = typeof opts.onRenderOverlay === 'function' ? opts.onRenderOverlay : null;
    var onMapClick = typeof opts.onMapClick === 'function' ? opts.onMapClick : null;
    function isInputOwner() { return !isAtlas && (isModal || shared.modalCount === 0); }
    var drawnExitPills = [];
    var drawnProps = [];
    var hoverPropId = null;
    var hoverHouseKey = null;

    container.innerHTML =
      '<div class="m5-root">' +
        '<canvas class="m5-webgl-canvas"></canvas>' +
        '<canvas class="m5-canvas"></canvas>' +
        '<div class="m5-top-controls">' +
          '<button type="button" class="m5-pill m5-btn-zoom" title="切換全島鳥瞰" aria-label="切換全島鳥瞰">🗺️</button>' +
          '<button type="button" class="m5-pill m5-btn-center active" title="回到目前位置" aria-label="回到目前位置">📍</button>' +
        '</div>' +
        '<button type="button" class="m5-door-prompt" hidden><span class="m5-door-text">推門進入</span><span class="m5-door-key">E</span></button>' +
        '<div class="m5-scale"><span class="m5-scale-bar"></span><span class="m5-scale-txt">5 m</span></div>' +
      '</div>';

    var root = container.querySelector('.m5-root');
    var glCanvas = container.querySelector('.m5-webgl-canvas');
    var canvas = container.querySelector('.m5-canvas');
    // Structural stacking invariant: keep WebGL2 canvas pinned behind the interactive 2D/input canvas
    // even if a host page omits or caches an older stylesheet lacking `.m5-webgl-canvas`.
    if (root) {
      root.style.position = 'relative';
      root.style.width = '100%';
      root.style.height = '100%';
      root.style.overflow = 'hidden';
    }
    if (glCanvas) {
      glCanvas.style.position = 'absolute';
      glCanvas.style.inset = '0';
      glCanvas.style.width = '100%';
      glCanvas.style.height = '100%';
      glCanvas.style.pointerEvents = 'none';
      glCanvas.style.zIndex = '0';
    }
    if (canvas) {
      canvas.style.position = 'relative';
      canvas.style.zIndex = '1';
      canvas.style.background = 'transparent';
    }
    var ctx = canvas.getContext('2d', { alpha: true });
    var initRect = root.getBoundingClientRect();
    var gl = (window.Island5mWebGL && glCanvas)
      ? window.Island5mWebGL.create(glCanvas, {
          width: Math.max(320, Math.round(initRect.width || container.clientWidth || window.innerWidth || 640)),
          height: Math.max(240, Math.round(initRect.height || container.clientHeight || window.innerHeight || 480)),
        })
      : null;
    if (!gl && glCanvas) glCanvas.style.display = 'none';
    shared.activeWebGL = gl;
    var btnZoom = container.querySelector('.m5-btn-zoom');
    var btnCenter = container.querySelector('.m5-btn-center');
    var topControlsEl = container.querySelector('.m5-top-controls');
    if (hideBuiltInControls && topControlsEl) topControlsEl.style.display = 'none';
    var doorPrompt = container.querySelector('.m5-door-prompt');
    var doorText = container.querySelector('.m5-door-text');
    var scaleBar = container.querySelector('.m5-scale-bar');
    var scaleTxt = container.querySelector('.m5-scale-txt');

    var isCompactScreen = window.innerWidth < 520;
    var initNearPx = isCompactScreen ? 108 : DEFAULT_NEAR_PX;
    var cam = {
      x: liveState.x,
      y: liveState.y,
      tilePx: opts.initialTilePx || initNearPx,
      follow: !opts.startOverview,
    };
    var viewW = 400, viewH = 300, dpr = 1;
    var destroyed = false, rafId = 0, frozen = false;
    var viewportInset = { right: 0, bottom: 0 };
    var keys = new Set();
    var dragging = false, dragMoved = false, dragStartX = 0, dragStartY = 0, dragCamX = 0, dragCamY = 0;
    var pointers = new Map(), pinchDist0 = 0, pinchZoom0 = initNearPx;
    var lastTapTime = 0, lastTapX = 0, lastTapY = 0;
    var drawnVehicles = [];
    var wasRidingCam = false;
    var userZoomedDuringRide = false;

    function resize() {
      var rect = root.getBoundingClientRect();
      if (rect.width < 10 || rect.height < 10) return;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      viewW = rect.width;
      viewH = rect.height;
      canvas.width = Math.round(viewW * dpr);
      canvas.height = Math.round(viewH * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      if (gl) gl.resize(viewW, viewH, dpr);
    }

    function fullIslandTilePx() {
      var availW = Math.max(120, viewW - viewportInset.right);
      var availH = Math.max(120, viewH - viewportInset.bottom);
      return Math.min(availW, availH) * 0.90 / shared.worldTiles;
    }

    function centerX() { return Math.max(60, (viewW - viewportInset.right) * 0.5); }
    function centerY() { return Math.max(60, (viewH - viewportInset.bottom) * 0.5); }

    function w2s(wx, wy) {
      return [(wx - cam.x) * cam.tilePx + centerX(), (wy - cam.y) * cam.tilePx + centerY()];
    }

    function s2w(sx, sy) {
      return [(sx - centerX()) / cam.tilePx + cam.x, (sy - centerY()) / cam.tilePx + cam.y];
    }

    function updateBtns() {
      var isNear = cam.tilePx >= MICRO_THRESHOLD_PX;
      var zLabel = isNear ? '切換全島鳥瞰' : '切回近景';
      btnZoom.textContent = '🗺️';
      btnZoom.title = zLabel;
      btnZoom.setAttribute('aria-label', zLabel);
      btnZoom.classList.toggle('active', !isNear);
      btnCenter.classList.toggle('active', cam.follow);
      if (onZoomModeChange) onZoomModeChange(!isNear);
    }

    function zoomAt(sx, sy, factor) {
      var minZ = Math.max(0.012, fullIslandTilePx() * 0.85);
      var pt = s2w(sx, sy);
      cam.tilePx = Math.max(minZ, Math.min(MAX_TILE_PX, cam.tilePx * factor));
      cam.x = pt[0] - (sx - centerX()) / cam.tilePx;
      cam.y = pt[1] - (sy - centerY()) / cam.tilePx;
      updateBtns();
    }

    function setOverview(on) {
      if (on) {
        cam.follow = false;
        cam.x = shared.worldTiles * 0.5;
        cam.y = shared.worldTiles * 0.5;
        cam.tilePx = fullIslandTilePx();
      } else {
        cam.follow = true;
        cam.x = liveState.x;
        cam.y = liveState.y;
        cam.tilePx = initNearPx;
      }
      updateBtns();
    }

    btnZoom.addEventListener('click', function (e) {
      e.stopPropagation();
      setOverview(cam.tilePx >= MICRO_THRESHOLD_PX);
    });
    btnCenter.addEventListener('click', function (e) {
      e.stopPropagation();
      cam.follow = true;
      cam.x = liveState.x;
      cam.y = liveState.y;
      if (cam.tilePx < MICRO_THRESHOLD_PX * 2) cam.tilePx = initNearPx;
      updateBtns();
    });
    doorPrompt.addEventListener('click', function (e) {
      e.stopPropagation();
      if (!liveState.transit && liveState.activeDoor && liveState.activeDoor.nodeId) {
        rememberEnterDoorSide(liveState.activeDoor);
        onMoveNode(liveState.activeDoor.nodeId, liveState.x, liveState.y);
      }
    });

    canvas.addEventListener('pointerdown', function (e) {
      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      try { canvas.setPointerCapture(e.pointerId); } catch (_) {}
      pointers.set(e.pointerId, { x: sx, y: sy });
      if (pointers.size === 1) {
        dragging = true; dragMoved = false;
        dragStartX = sx; dragStartY = sy;
        dragCamX = cam.x; dragCamY = cam.y;
      } else if (pointers.size === 2) {
        dragging = false;
        var pts = Array.from(pointers.values());
        pinchDist0 = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
        pinchZoom0 = cam.tilePx;
      }
    });

    canvas.addEventListener('pointermove', function (e) {
      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      if (pointers.has(e.pointerId)) pointers.set(e.pointerId, { x: sx, y: sy });
      if (pointers.size === 2 && pinchDist0 > 10) {
        var pts = Array.from(pointers.values());
        var dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
        cam.follow = false;
        zoomAt((pts[0].x + pts[1].x) * 0.5, (pts[0].y + pts[1].y) * 0.5, (pinchZoom0 * (dist / pinchDist0)) / cam.tilePx);
        return;
      }
      if (dragging) {
        var dx = sx - dragStartX, dy = sy - dragStartY;
        if (Math.hypot(dx, dy) > 6) {
          dragMoved = true;
          cam.follow = false;
          updateBtns();
          cam.x = dragCamX - dx / cam.tilePx;
          cam.y = dragCamY - dy / cam.tilePx;
        }
      } else if (cam.tilePx >= MICRO_THRESHOLD_PX) {
        var hitId = null;
        for (var hi = drawnProps.length - 1; hi >= 0; hi--) {
          var hp = drawnProps[hi];
          if (Math.hypot(sx - hp.sx, sy - hp.sy) <= hp.hitR) { hitId = hp.prop.id; break; }
        }
        hoverPropId = hitId;
        var hWorld = s2w(sx, sy);
        var hKey = Math.floor(hWorld[0]) + ',' + Math.floor(hWorld[1]);
        hoverHouseKey = liveState.sceneDoorsByKey.has(hKey) ? hKey : null;
        canvas.style.cursor = (hitId || hoverHouseKey) ? 'pointer' : '';
      } else if (hoverPropId || hoverHouseKey) {
        hoverPropId = null;
        hoverHouseKey = null;
        canvas.style.cursor = '';
      }
    });

    function onPtrEnd(e) {
      var rect = canvas.getBoundingClientRect();
      var sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      var wasTap = pointers.size === 1 && dragging && !dragMoved;
      pointers.delete(e.pointerId);
      if (pointers.size === 0) dragging = false;
      if (!wasTap || !shared.ready) return;

      var now = performance.now();
      var isDouble = (now - lastTapTime <= 340) && Math.hypot(sx - lastTapX, sy - lastTapY) <= 36;
      lastTapTime = now; lastTapX = sx; lastTapY = sy;

      if (isAtlas) {
        if (isDouble) {
          cam.follow = false;
          zoomAt(sx, sy, 2.4);
          return;
        }
        var awp = s2w(sx, sy);
        if (onMapClick) onMapClick(awp[0], awp[1], sx, sy, cam.tilePx);
        return;
      }

      // 0. Tap any live moving carriage or barge (works at ALL zoom levels: overview, 500m, 100m, 50m, 5m!)
      if (!isDouble && drawnVehicles.length > 0) {
        for (var dvi = drawnVehicles.length - 1; dvi >= 0; dvi--) {
          var dvObj = drawnVehicles[dvi];
          if (Math.hypot(sx - dvObj.sx, sy - dvObj.sy) <= dvObj.hitR) {
            onInspectProp(buildVehiclePropPayload(dvObj.ve));
            return;
          }
        }
      }

      if (cam.tilePx < MICRO_THRESHOLD_PX) {
        if (isDouble) {
          cam.follow = false;
          zoomAt(sx, sy, 3.0);
        }
        return;
      }

      if (frozen) return;

      // Riding inside a live carriage or barge: foot movement is strictly locked until alighting!
      if (liveState.transit) {
        return;
      }

      // Bird's-eye overview guard: NEVER set accidental cross-island walking targets when zoomed out!
      // Instead, tapping focuses on the clicked settlement/spot; double-tap zooms in smoothly to inspect.
      if (cam.tilePx < MICRO_THRESHOLD_PX) {
        var owp = s2w(sx, sy);
        var focusX = owp[0], focusY = owp[1];
        if (shared.world && Array.isArray(shared.world.towns)) {
          var bestT = null, bestD = 34;
          for (var ti = 0; ti < shared.world.towns.length; ti++) {
            var tw = shared.world.towns[ti];
            if (!tw || !tw.tile) continue;
            var tsp = w2s(tw.tile[0], tw.tile[1]);
            var td = Math.hypot(sx - tsp[0], sy - tsp[1]);
            if (td < bestD) { bestD = td; bestT = tw; }
          }
          if (bestT) {
            focusX = bestT.tile[0];
            focusY = bestT.tile[1];
          }
        }
        cam.follow = false;
        cam.x = focusX;
        cam.y = focusY;
        if (isDouble) {
          cam.tilePx = Math.min(48, Math.max(cam.tilePx * 2.8, 12));
        }
        updateBtns();
        return;
      }

      var wp = s2w(sx, sy);
      var wx = wp[0], wy = wp[1];

      // 1. Tap NPC 1m circle -> talk!
      for (var pi = 0; pi < liveState.scenePeople.length; pi++) {
        var npc = liveState.scenePeople[pi];
        if (npc.leaving || (typeof npc.alpha === 'number' && npc.alpha < 0.15)) continue;
        var nsp = w2s(npc.x, npc.y);
        if (Math.hypot(sx - nsp[0], sy - nsp[1]) <= Math.max(18, cam.tilePx * 0.14)) {
          onTalkPerson(npc.id);
          return;
        }
      }

      // 1b. Tap persistent world prop (stone pillar, plaza stele, milestone...) -> inspect immediately if close, else walk right up beside it!
      for (var ppi = drawnProps.length - 1; ppi >= 0; ppi--) {
        var dpObj = drawnProps[ppi];
        if (Math.hypot(sx - dpObj.sx, sy - dpObj.sy) <= dpObj.hitR) {
          var prop = dpObj.prop;
          var distProp = Math.hypot(liveState.x - prop.tx, liveState.y - prop.ty);
          var reachTiles = ((prop.collide_m || 0.6) + 2.8) / TILE_M;
          if (distProp <= reachTiles) {
            liveState.targetX = null; liveState.targetY = null;
            liveState.pendingInspectProp = null; liveState.pendingMoveNode = null; liveState.pendingEnterDoor = null;
            onInspectProp(prop);
          } else {
            var vx = (liveState.x - prop.tx) / Math.max(0.001, distProp);
            var vy = (liveState.y - prop.ty) / Math.max(0.001, distProp);
            var stopR = ((prop.collide_m || 0.6) + PERSON_DIAM_M * 0.5 + 0.55) / TILE_M;
            liveState.clickRun = isDouble;
            liveState.targetX = prop.tx + vx * stopR;
            liveState.targetY = prop.ty + vy * stopR;
            liveState.pendingMoveNode = null;
            liveState.pendingEnterDoor = null;
            liveState.pendingInspectProp = prop;
            cam.follow = true;
            updateBtns();
          }
          return;
        }
      }

      // 2. Tap outdoor exit signpost -> walk/run on foot toward TRUE destination coordinate (ZERO teleport!)
      for (var pi2 = 0; pi2 < drawnExitPills.length; pi2++) {
        var dp = drawnExitPills[pi2];
        if (sx >= dp.x0 - 6 && sx <= dp.x1 + 6 && sy >= dp.y0 - 6 && sy <= dp.y1 + 6) {
          liveState.clickRun = isDouble;
          setWalkGoal(dp.ex.tx, dp.ex.ty);
          liveState.pendingMoveNode = dp.ex.isFar ? null : dp.ex.to;
          liveState.pendingEnterDoor = null;
          liveState.pendingInspectProp = null;
          cam.follow = true;
          updateBtns();
          return;
        }
      }

      // 3. Tap house or tower doorway/sprite -> walk/run strictly to its street/pier-facing doorway!
      liveState.clickRun = isDouble;
      liveState.pendingMoveNode = null;
      liveState.pendingEnterDoor = null;
      liveState.pendingInspectProp = null;
      var htx = Math.floor(wx), hty = Math.floor(wy);
      var ht = sampleTileFull(htx, hty);
      if (ht.bld === BLD_NONE || ht.door === DOOR_NONE) {
        var twDoor = findTowerDoorAtWorldPoint(wx, wy);
        if (twDoor) {
          htx = twDoor.tx; hty = twDoor.ty;
          ht = sampleTileFull(htx, hty);
        }
      }
      if (ht.bld !== BLD_NONE && ht.door !== DOOR_NONE) {
        var clickedDoor = liveState.sceneDoorsByKey.get(htx + ',' + hty) || null;
        var chosenSide = pickDoorSideForPlayer(clickedDoor, ht.door);
        var dv = DOOR_VEC[chosenSide];
        var stepOff = (clickedDoor && clickedDoor.side2) ? 0.85 : 0.72;
        var dGoalX = htx + 0.5 + dv[0] * stepOff;
        var dGoalY = hty + 0.5 + dv[1] * stepOff;
        setWalkGoal(dGoalX, dGoalY);
        if (clickedDoor) {
          liveState.pendingEnterDoor = clickedDoor;
        }
      } else {
        setWalkGoal(wx, wy);
      }
      cam.follow = true;
      updateBtns();
    }
    canvas.addEventListener('pointerup', onPtrEnd);
    canvas.addEventListener('pointercancel', onPtrEnd);

    canvas.addEventListener('wheel', function (e) {
      e.preventDefault();
      var rect = canvas.getBoundingClientRect();
      var factor = e.deltaY < 0 ? 1.18 : (1 / 1.18);
      cam.follow = false;
      if (liveState.transit) userZoomedDuringRide = true;
      zoomAt(e.clientX - rect.left, e.clientY - rect.top, factor);
    }, { passive: false });

    function onKeyDown(e) {
      if (destroyed || frozen || !isInputOwner()) return;
      if (liveState.transit) return;
      var tag = e.target && e.target.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      var k = e.key.toLowerCase();
      if ((k === 'e' || k === 'enter') && liveState.activeDoor && liveState.activeDoor.nodeId) {
        e.preventDefault();
        rememberEnterDoorSide(liveState.activeDoor);
        onMoveNode(liveState.activeDoor.nodeId, liveState.x, liveState.y);
        return;
      }
      if (['w', 'a', 's', 'd', 'arrowup', 'arrowdown', 'arrowleft', 'arrowright', 'shift'].indexOf(k) >= 0) {
        keys.add(k);
      }
    }
    function onKeyUp(e) { keys.delete(e.key.toLowerCase()); }
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);

    var ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(resize) : null;
    if (ro) ro.observe(root);

    function drawHumanoidCircle(sx, sy, s, glyph, isPlayer, angle, walkPhase, alpha, fillHex) {
      var effAlpha = (alpha === undefined || alpha === null) ? 1 : Math.max(0, Math.min(1, alpha));
      if (effAlpha <= 0.015) return;
      var rPx = (PERSON_DIAM_M * 0.5 / TILE_M) * s;
      ctx.save();
      if (effAlpha < 0.995) ctx.globalAlpha *= effAlpha;
      if (s >= MICRO_THRESHOLD_PX) {
        var r = Math.max(5.5, rPx);
        var bob = (walkPhase && walkPhase > 0.001) ? Math.sin(walkPhase) * Math.min(1.4, r * 0.08) : 0;
        ctx.fillStyle = 'rgba(18, 14, 10, 0.38)';
        ctx.beginPath();
        ctx.ellipse(sx + r * 0.16, sy + r * 0.24, r * 1.06, r * 0.88, 0, 0, Math.PI * 2);
        ctx.fill();

        ctx.fillStyle = isPlayer ? '#b53f24' : (fillHex || '#2a4a6b');
        ctx.strokeStyle = '#fbf4e6';
        ctx.lineWidth = Math.max(1.5, r * 0.16);
        ctx.beginPath();
        ctx.arc(sx, sy + bob, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();

        if (r >= 6.8) {
          ctx.fillStyle = '#fff9ee';
          ctx.font = '700 ' + Math.round(r * 1.12) + 'px "Noto Sans TC", serif';
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(glyph || (isPlayer ? '我' : '人'), sx, sy + bob + 0.5);
        }
        if (isPlayer && r >= 8) {
          var fx = sx + Math.cos(angle || 0) * (r + 3.2);
          var fy = sy + bob + Math.sin(angle || 0) * (r + 3.2);
          ctx.fillStyle = '#ffe5b4';
          ctx.beginPath();
          ctx.arc(fx, fy, Math.max(2, r * 0.16), 0, Math.PI * 2);
          ctx.fill();
        }
      } else if (isPlayer) {
        ctx.fillStyle = '#f7f0e3';
        ctx.strokeStyle = '#8b2020';
        ctx.lineWidth = 2.4;
        ctx.beginPath(); ctx.arc(sx, sy, 10.5, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
        ctx.fillStyle = '#8b2020';
        ctx.beginPath(); ctx.arc(sx, sy, 4.4, 0, Math.PI * 2); ctx.fill();
      } else if (s >= 14) {
        // Town-overview real living pedestrian marker (warm tunic + crisp light rim + soft ground shadow)
        var mr = Math.max(3.4, Math.min(5.8, s * 0.17));
        var mbob = Math.sin(walkPhase || 0) * 0.7;
        ctx.fillStyle = 'rgba(18, 14, 10, 0.30)';
        ctx.beginPath();
        ctx.ellipse(sx + 1.0, sy + 1.4, mr * 1.05, mr * 0.85, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = fillHex || '#2a4a6b';
        ctx.strokeStyle = '#fbf4e6';
        ctx.lineWidth = 1.25;
        ctx.beginPath();
        ctx.arc(sx, sy + mbob, mr, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
      }
      ctx.restore();
    }

    // Fast reusable offscreen buffer for silky 5m-precision mid-zoom & regional rendering (ZERO 20m Minecraft blocks!)
    function ensureMidBuffer(w, h) {
      if (!shared.midCanvas) {
        shared.midCanvas = document.createElement('canvas');
        shared.midCtx = shared.midCanvas.getContext('2d');
      }
      if (shared.midCanvas.width !== w || shared.midCanvas.height !== h) {
        shared.midCanvas.width = w;
        shared.midCanvas.height = h;
        shared.midImg = shared.midCtx.createImageData(w, h);
      }
      return shared.midImg;
    }

    function writeLutPixel(data, off, tx, ty) {
      var bw = sampleLutBiomeWeights(tx, ty);
      var cw = (smoothNoise(tx, ty, 42, 173) - 0.5) * 0.22 + (smoothNoise(tx, ty, 15, 211) - 0.5) * 0.08;
      var wScore = bw.waterW + cw;
      if (wScore > 0.50) {
        var deepS = bw.deepSeaW + cw * 0.55;
        if (deepS > 0.48) {
          data[off] = 97; data[off + 1] = 158; data[off + 2] = 172; data[off + 3] = 255;
        } else if (wScore < 0.56) {
          // Soft luminous seafoam shoreline rim
          data[off] = 194; data[off + 1] = 228; data[off + 2] = 224; data[off + 3] = 255;
        } else {
          data[off] = 139; data[off + 1] = 207; data[off + 2] = 210; data[off + 3] = 255;
        }
        return;
      }
      if (bw.mtnW >= 0.36) {
        // Real West-sunlit / East-shaded 3D mountain slope color from LUT elevation gradient (matches macro_blocks.png!)
        var stepE = 38;
        var eC = sampleLutElev(tx, ty);
        var gx = (sampleLutElev(tx + stepE, ty) - sampleLutElev(tx - stepE, ty)) * 12.5;
        var gy = (sampleLutElev(tx, ty + stepE) - sampleLutElev(tx, ty - stepE)) * 12.5;
        var sun = Math.max(-1, Math.min(1, gx + gy * 0.62));
        var br = eC > 0.56 ? 148 : 164;
        var bg = eC > 0.56 ? 140 : 154;
        var bb = eC > 0.56 ? 122 : 130;
        var cr = eC > 0.76 ? 18 : 0;
        data[off] = Math.max(58, Math.min(240, Math.round(br + (sun > 0 ? sun * 60 : sun * 56) + cr)));
        data[off + 1] = Math.max(58, Math.min(234, Math.round(bg + (sun > 0 ? sun * 54 : sun * 50) + cr)));
        data[off + 2] = Math.max(66, Math.min(220, Math.round(bb + (sun > 0 ? sun * 40 : sun * 34) + cr)));
        data[off + 3] = 255;
        return;
      }
      var landFracR = Math.max(0.25, 1.0 - bw.waterW);
      if ((bw.sandW / landFracR) + cw * 0.55 > 0.48) {
        var sd = (smoothNoise(tx, ty, 18, 317) - 0.5) * 14;
        data[off] = Math.round(240 + sd); data[off + 1] = Math.round(221 + sd * 0.9); data[off + 2] = Math.round(166 + sd * 0.7); data[off + 3] = 255;
        return;
      }
      if (bw.forestW >= 0.44) {
        var fw = smoothNoise(tx, ty, 16, 619);
        if (fw > 0.58) { data[off] = 92; data[off + 1] = 118; data[off + 2] = 52; }
        else if (fw < 0.38) { data[off] = 70; data[off + 1] = 94; data[off + 2] = 39; }
        else { data[off] = 82; data[off + 1] = 107; data[off + 2] = 46; }
        data[off + 3] = 255;
        return;
      }
      var md = (smoothNoise(tx, ty, 24, 443) - 0.5) * 18;
      data[off] = Math.round(176 + md); data[off + 1] = Math.round(173 + md * 0.9); data[off + 2] = Math.round(87 + md * 0.5); data[off + 3] = 255;
    }

    function writeTilePixel(data, off, tx, ty, t) {
      var r = 176, g = 173, b = 87;
      if (t.bld === BLD_ROOF_RED) { r = 182; g = 94; b = 60; }
      else if (t.bld === BLD_ROOF_SLATE) { r = 111; g = 130; b = 142; }
      else if (t.ov & OV_WALL) { r = 84; g = 80; b = 74; }
      else if (t.ov & OV_BRIDGE) { r = 186; g = 169; b = 138; }
      else if (t.ov & OV_PIER) { r = 156; g = 120; b = 78; }
      else if (t.ov & OV_FENCE) { r = 134; g = 96; b = 54; }
      else if (t.ov & OV_RIVER) { r = 118; g = 192; b = 208; }
      else if (t.ov & OV_ROAD_STONE) { r = 194; g = 176; b = 144; }
      else if (t.ov & OV_ROAD_DIRT) {
        var isFov = sampleLutBiomeWeights(tx, ty).forestW >= 0.26;
        r = isFov ? 108 : 142; g = isFov ? 84 : 112; b = isFov ? 58 : 74;
      }
      else if (t.g === G_SEA) { r = 97; g = 158; b = 172; }
      else if (t.g === G_SHALLOW) {
        var bwS = sampleLutBiomeWeights(tx, ty);
        if (bwS.waterW < 0.56) { r = 178; g = 222; b = 220; }
        else { r = 139; g = 207; b = 210; }
      } else if (t.g === G_SAND) {
        var sd2 = (smoothNoise(tx, ty, 9, 317) - 0.5) * 14;
        r = Math.round(240 + sd2); g = Math.round(221 + sd2 * 0.9); b = Math.round(166 + sd2 * 0.7);
      } else if (t.g === G_COBBLE) { r = 192; g = 173; b = 140; }
      else if (t.g === G_FARMLAND) {
        var fm = ((tx + ty) & 1) ? 10 : -6;
        r = 186 + fm; g = 138 + fm; b = 62;
      } else if (t.g === G_FOREST) {
        var fn = smoothNoise(tx, ty, 3.6, 619);
        if (fn > 0.60) { r = 96; g = 122; b = 54; }
        else if (fn < 0.36) { r = 68; g = 92; b = 38; }
        else { r = 82; g = 107; b = 46; }
      } else if (t.g === G_MOUNTAIN || t.g === G_CLIFF) {
        var stepM = 28;
        var eM = sampleLutElev(tx, ty);
        var gxM = (sampleLutElev(tx + stepM, ty) - sampleLutElev(tx - stepM, ty)) * 12.5;
        var gyM = (sampleLutElev(tx, ty + stepM) - sampleLutElev(tx, ty - stepM)) * 12.5;
        var sunM = Math.max(-1, Math.min(1, gxM + gyM * 0.62));
        var bmR = t.g === G_MOUNTAIN ? 150 : 164;
        var bmG = t.g === G_MOUNTAIN ? 142 : 154;
        var bmB = t.g === G_MOUNTAIN ? 124 : 132;
        var crM = eM > 0.75 ? 18 : 0;
        r = Math.max(58, Math.min(242, Math.round(bmR + (sunM > 0 ? sunM * 62 : sunM * 56) + crM)));
        g = Math.max(58, Math.min(236, Math.round(bmG + (sunM > 0 ? sunM * 56 : sunM * 50) + crM)));
        b = Math.max(66, Math.min(222, Math.round(bmB + (sunM > 0 ? sunM * 42 : sunM * 34) + crM)));
      } else {
        var gn = (smoothNoise(tx, ty, 9.5, 443) - 0.5) * 18;
        r = Math.round(176 + gn); g = Math.round(173 + gn * 0.9); b = Math.round(87 + gn * 0.5);
      }
      data[off] = r; data[off + 1] = g; data[off + 2] = b; data[off + 3] = 255;
    }

    function renderFrame() {
      if (!shared.ready || viewW < 10 || viewH < 10) return;
      var s = cam.tilePx;
      var isMicro = s >= MICRO_THRESHOLD_PX;
      var microAlpha = isMicro ? Math.min(1, (s - MICRO_THRESHOLD_PX) / MICRO_FADE_SPAN_PX) : 0;
      var isMid = s >= 3.5 && microAlpha < 0.999;
      var cX = centerX(), cY = centerY();
      var effCam = (cX === viewW * 0.5 && cY === viewH * 0.5)
        ? cam
        : { x: cam.x + (viewW * 0.5 - cX) / s, y: cam.y + (viewH * 0.5 - cY) / s, tilePx: s };

      // === HARDWARE-ACCELERATED WEBGL2 FAST PATH (PixiJS v8 + 16×16 GPU Chunk Baking + Batched Sprites) ===
      if (gl && gl.isReady()) {
        ctx.clearRect(0, 0, viewW, viewH);
        gl.beginFrame();
        // Layer 1: Basemap pyramid on GPU
        var bmStateGL = { minAvailZ: -1, fullyLoaded: false };
        if (shared.basemap.ready) {
          bmStateGL = drawBasemapPyramidWebGL(gl, effCam, viewW, viewH);
        } else if (shared.macroImg) {
          var b0g = w2s(0, 0);
          var mapPxG = shared.worldTiles * s;
          gl.addTownInset(shared.macroImg, b0g[0], b0g[1], mapPxG, mapPxG, 1);
        }
        // Layer 1b: 5 feathered watercolor town bare-ground insets on GPU
        var insListG = shared.townGroundInsets || [];
        if (s >= 2.0 && insListG.length > 0) {
          var insetAlphaG = Math.min(1, (s - 2.0) / 1.5);
          for (var igi = 0; igi < insListG.length; igi++) {
            var insG = insListG[igi];
            if (!insG || !insG.img) continue;
            var ix0g = (insG.x0 - effCam.x) * s + viewW * 0.5;
            var iy0g = (insG.y0 - effCam.y) * s + viewH * 0.5;
            var iwg = insG.w * s, ihg = insG.h * s;
            if (ix0g + iwg < 0 || ix0g > viewW || iy0g + ihg < 0 || iy0g > viewH) continue;
            gl.addTownInset(getFeatheredInsetCanvas(insG), ix0g, iy0g, iwg, ihg, insetAlphaG);
          }
        }

        // At overview zoom, softly feather outer 6% ocean border on overlay
        if (s < 0.25) {
          var f0g = w2s(0, 0);
          var fSpanG = shared.worldTiles * s;
          var fBandG = Math.max(18, fSpanG * 0.065);
          ctx.save();
          var gLg = ctx.createLinearGradient(f0g[0], 0, f0g[0] + fBandG, 0);
          gLg.addColorStop(0, '#2f6c7b'); gLg.addColorStop(1, 'rgba(47, 108, 123, 0)');
          ctx.fillStyle = gLg; ctx.fillRect(f0g[0] - 2, f0g[1] - 2, fBandG + 2, fSpanG + 4);
          var gRg = ctx.createLinearGradient(f0g[0] + fSpanG, 0, f0g[0] + fSpanG - fBandG, 0);
          gRg.addColorStop(0, '#2f6c7b'); gRg.addColorStop(1, 'rgba(47, 108, 123, 0)');
          ctx.fillStyle = gRg; ctx.fillRect(f0g[0] + fSpanG - fBandG, f0g[1] - 2, fBandG + 2, fSpanG + 4);
          var gTg = ctx.createLinearGradient(0, f0g[1], 0, f0g[1] + fBandG);
          gTg.addColorStop(0, '#2f6c7b'); gTg.addColorStop(1, 'rgba(47, 108, 123, 0)');
          ctx.fillStyle = gTg; ctx.fillRect(f0g[0] - 2, f0g[1] - 2, fSpanG + 4, fBandG + 2);
          var gBg = ctx.createLinearGradient(0, f0g[1] + fSpanG, 0, f0g[1] + fSpanG - fBandG);
          gBg.addColorStop(0, '#2f6c7b'); gBg.addColorStop(1, 'rgba(47, 108, 123, 0)');
          ctx.fillStyle = gBg; ctx.fillRect(f0g[0] - 2, f0g[1] + fSpanG - fBandG, fSpanG + 4, fBandG + 2);
          ctx.restore();
        }

        // Macro town dots (s < 3.5)
        if (s < 3.5 && microAlpha < 0.999) {
          ctx.save();
          shared.world.towns.forEach(function (town) {
            var tp = w2s(town.tile[0], town.tile[1]);
            if (tp[0] < -40 || tp[0] > viewW + 40 || tp[1] < -40 || tp[1] > viewH + 40) return;
            if (town.major) {
              var rM = Math.max(4.5, Math.min(10, 14 * s + 3.2));
              ctx.fillStyle = '#b84a2d'; ctx.strokeStyle = '#fdf6e6'; ctx.lineWidth = 1.6;
              ctx.beginPath(); ctx.arc(tp[0], tp[1], rM, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
            } else if (s >= 0.08) {
              var rS = Math.max(2.6, Math.min(5.5, 6 * s + 1.8));
              ctx.fillStyle = '#8b4d31'; ctx.strokeStyle = '#f5ecd8'; ctx.lineWidth = 1.1;
              ctx.beginPath(); ctx.arc(tp[0], tp[1], rS, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
            }
          });
          ctx.restore();
        }

        var playerUnderCanopyGL = false;
        var ppGL = w2s(liveState.x, liveState.y);
        drawnProps = [];
        drawnExitPills = [];
        var pendingNameplates = [];

        // Layer 2 & 3: Mid-zoom & Micro-zoom GPU-baked 16×16 chunks + GPU batched buildings/peaks/trees/doors!
        if (s >= 3.5) {
          var gMin = s2w(0, 0), gMax = s2w(viewW, viewH);
          var gtx0 = Math.max(0, Math.floor(gMin[0]) - 1), gty0 = Math.max(0, Math.floor(gMin[1]) - 1);
          var gtx1 = Math.min(shared.worldTiles - 1, Math.ceil(gMax[0]) + 1), gty1 = Math.min(shared.worldTiles - 1, Math.ceil(gMax[1]) + 1);
          var tileSpanCount = (gtx1 - gtx0 + 1) * (gty1 - gty0 + 1);

          // GPU-baked 16×16 terrain/road/river/bridge/pier/wall/fence chunks (100% opaque by s>=15 so full-city zoom shows crisp paved stone & zero sand inset bleed!)
          if (s >= 9 && tileSpanCount <= 16000) {
            var chunkFade = Math.min(1, Math.max(0, (s - 9) / 6));
            if (chunkFade > 0.02) {
              gl.drawMicroTerrainChunks(effCam, viewW, viewH, gtx0, gty0, gtx1, gty1, chunkFade, bakeStaticTerrainChunk);
            }
          }

          // Dynamic real-tread footpaths on overlay canvas
          if (isMicro && tileSpanCount <= 4500) {
            drawDynamicTreadTraces(ctx, effCam, viewW, viewH, gtx0, gty0, gtx1, gty1);
          }

          // Mountain peaks, foothill crags & mossy boulders on GPU
          if (shared.peakSprites.length > 0) {
            var visRocksGL = queryRocksInRect(gtx0 - 7, gty0 - 7, gtx1 + 7, gty1 + 7);
            for (var rki = 0; rki < visRocksGL.length; rki++) {
              var rkG = visRocksGL[rki];
              if (!isMicro && !rkG.isPeak) continue;
              if (s < 8 && rkG.isPeak && rkG.tier < 3) continue;
              var rkImgG = rkG.isPeak
                ? (shared.peakSprites[rkG.spIdx] || shared.peakSprites[0])
                : (shared.boulderSprites[rkG.spIdx] || shared.boulderSprites[0]);
              if (!rkImgG) continue;
              var rxSG = (rkG.tx - effCam.x) * s + viewW * 0.5;
              var rySG = (rkG.ty - effCam.y) * s + viewH * 0.5;
              var rkSzG = (rkG.size_m / TILE_M) * s;
              if (rxSG < -rkSzG * 0.65 || rxSG > viewW + rkSzG * 0.65 || rySG < -rkSzG * 0.65 || rySG > viewH + rkSzG * 0.65) continue;
              gl.addShadow('dark', rxSG + rkSzG * 0.08, rySG + rkSzG * 0.16, rkSzG * 0.80, rkSzG * 0.50, (rkG.sway || 0) + 0.14, 0.85);
              gl.addWorldImg(rkImgG, rxSG, rySG, rkSzG, rkSzG, rkG.sway || 0, 1);
              if (isMicro && !rkG.isPeak && s >= 38) {
                drawnProps.push({ prop: rkG, sx: rxSG, sy: rySG, hitR: Math.max(14, rkSzG * 0.38) });
                if (hoverPropId === rkG.id && rkG.label) {
                  pendingNameplates.push({ text: rkG.label, x: rxSG, y: rySG - rkSzG * 0.44 - 10, isLandmark: false, isActive: true });
                }
              }
            }
          }

          // Tree ground shadows & woodland beds on GPU
          var visTreesGL = (shared.treeSprites.length > 0 && tileSpanCount <= 16000)
            ? queryTreesInRect(gtx0 - 2, gty0 - 2, gtx1 + 2, gty1 + 2)
            : [];
          var treeStepGL = (!isMicro && visTreesGL.length > 900) ? Math.ceil(visTreesGL.length / 750) : 1;
          var crownBoostGL = (!isMicro) ? (treeStepGL > 1 ? 1.48 : 1.15) : 1.0;
          if (visTreesGL.length > 0) {
            for (var tsG = 0; tsG < visTreesGL.length; tsG += treeStepGL) {
              var trG = visTreesGL[tsG];
              var tsxG = (trG.tx - effCam.x) * s + viewW * 0.5;
              var tsyG = (trG.ty - effCam.y) * s + viewH * 0.5;
              var tsrG = (trG.crown_m * 0.84 * crownBoostGL / TILE_M) * s;
              if (tsxG < -tsrG || tsxG > viewW + tsrG || tsyG < -tsrG || tsyG > viewH + tsrG) continue;
              gl.addShadow('green', tsxG + s * 0.10, tsyG + s * 0.12, tsrG, tsrG, 0, 0.85);
              if (isMicro) gl.addShadow('moss', tsxG, tsyG, tsrG * 0.96, tsrG * 0.96, 0, 0.72);
            }
          }

          // Persistent world props (stone pillars, town steles, milestones) on GPU
          if (isMicro && s >= 28 && shared.propBuckets.size > 0) {
            var visPropsGL = queryPropsInRect(gtx0 - 1.5, gty0 - 1.5, gtx1 + 1.5, gty1 + 1.5);
            for (var vpiG = 0; vpiG < visPropsGL.length; vpiG++) {
              var prpG = visPropsGL[vpiG];
              var isTownSteleG = prpG.id && prpG.id.indexOf(':plaza:stele') >= 0;
              var steleRecG = isTownSteleG && shared.handAtlas && shared.handAtlas.meta ? shared.handAtlas.meta.wgh_lm_founding_stele : null;
              var steleSheetG = steleRecG ? resolveAtlasSheetImg(steleRecG) : null;
              var spPG = resolvePropSprite(prpG);
              if (!steleSheetG && !spPG) continue;
              var lpG = w2s(prpG.tx, prpG.ty);
              var pSizeG = Math.max(18, (prpG.size_m / TILE_M) * s * (steleSheetG ? 1.48 : 1.0));
              if (lpG[0] < -pSizeG || lpG[0] > viewW + pSizeG || lpG[1] < -pSizeG || lpG[1] > viewH + pSizeG) continue;
              var isHovPG = (hoverPropId === prpG.id);
              var isNearPG = Math.hypot(liveState.x - prpG.tx, liveState.y - prpG.ty) <= ((prpG.collide_m || 0.6) + 2.6) / TILE_M;
              gl.addShadow('dark', lpG[0] + pSizeG * 0.06, lpG[1] + pSizeG * 0.10, pSizeG * 0.82, pSizeG * 0.64, 0, 0.78);
              if (steleSheetG && steleRecG) {
                gl.addWorldAtlasSprite('wgh_lm_founding_stele', steleSheetG, steleRecG, lpG[0], lpG[1], pSizeG, pSizeG, 0, 1);
              } else {
                gl.addWorldImg(spPG, lpG[0], lpG[1], pSizeG, pSizeG, 0, 1);
              }
              drawnProps.push({ prop: prpG, sx: lpG[0], sy: lpG[1], hitR: Math.max(18, pSizeG * 0.44) });
              if ((isHovPG || (isNearPG && s >= 78)) && prpG.label) {
                pendingNameplates.push({ text: prpG.label, x: lpG[0], y: lpG[1] - pSizeG * 0.54 - 10, isLandmark: false, isActive: isHovPG });
              }
            }
          }

          // Standalone 1-tile Houses & Shops + Ground-Level Flagstone Thresholds (strictly UNDER roof eaves!) on GPU!
          if (tileSpanCount <= 12000) {
            for (var hyG = gty0; hyG <= gty1; hyG++) {
              var hsyG = (hyG - effCam.y) * s + viewH * 0.5;
              for (var hxG = gtx0; hxG <= gtx1; hxG++) {
                var htG = sampleTileFull(hxG, hyG);
                if (htG.bld === BLD_NONE) continue;
                var hsxG = (hxG - effCam.x) * s + viewW * 0.5;
                var bGeomG = computeBuildingGeom(hxG, hyG, htG.bld, hsxG, hsyG, s, htG.door);
                var boundG = null, permLabelG = null, isActG = false, isHovDoor = false;
                if (htG.door !== DOOR_NONE && s >= 28) {
                  boundG = liveState.sceneDoorsByKey.get(hxG + ',' + hyG) || null;
                  permLabelG = findTownPermanentLabel(hxG, hyG);
                  isActG = !!(liveState.activeDoor && liveState.activeDoor.tx === hxG && liveState.activeDoor.ty === hyG);
                  isHovDoor = (hoverHouseKey === (hxG + ',' + hyG));
                  var doorWG = Math.max(12, s * 0.34);
                  var doorHG = doorWG * 0.44;
                  var dPosG = doorThresholdPos(bGeomG, htG.door, doorHG);
                  gl.addInkedDoor(dPosG[0], dPosG[1], doorWG, doorHG, doorRotationForSide(htG.door), isActG || isHovDoor, isActG || isHovDoor);
                }
                if (htG.bld !== BLD_TOWER && !drawHandInkedBuildingWebGL(gl, hxG, hyG, htG.bld, hsxG, hsyG, s, bGeomG)) {
                  var rImgG = htG.bld === BLD_ROOF_SLATE ? shared.tiles.roof_slate : shared.tiles.roof_red;
                  if (rImgG) {
                    gl.addShadow('dark', hsxG + s * 0.56, hsyG + s * 0.58, s * 0.96, s * 0.96, 0, 0.9);
                    gl.addWorldImg(rImgG, hsxG + s * 0.5, hsyG + s * 0.5, s * 0.94, s * 0.94, 0, 1);
                  }
                }
                if (htG.door !== DOOR_NONE && s >= 28) {
                  var showNameG = (boundG && boundG.label) || permLabelG;
                  var isLmDoor = !!permLabelG;
                  var nearPlayerDoor = !isAtlas && Math.hypot(liveState.x - (hxG + 0.5), liveState.y - (hyG + 0.5)) <= 2.4;
                  if (showNameG && (isActG || isHovDoor || (isLmDoor && s >= 42) || (!isLmDoor && nearPlayerDoor && s >= 58))) {
                    var dpAncG = doorplateAnchorForTile(hsxG, hsyG, s, htG.door, bGeomG, hxG, hyG, showNameG.length);
                    pendingNameplates.push({
                      text: showNameG,
                      x: dpAncG.x,
                      y: dpAncG.y,
                      align: dpAncG.align,
                      clampX: dpAncG.clampX,
                      isLandmark: isLmDoor,
                      isActive: isActG || isHovDoor,
                    });
                  }
                }
              }
            }
          }

          // Harbor landmarks, moored ships, regional decor props & special ruins/camps on GPU
          drawHarborLandmarksAndShipsWebGL(gl, effCam, viewW, viewH);

          // Overhead procedural tree canopies on GPU (native GPU alpha=0.38 when walking underneath!)
          if (visTreesGL.length > 0 && shared.treeSprites.length > 0) {
            var spritesG = shared.treeSprites;
            for (var tcG = 0; tcG < visTreesGL.length; tcG += treeStepGL) {
              var trC = visTreesGL[tcG];
              var spImgC = spritesG[trC.spIdx] || spritesG[0];
              if (!spImgC) continue;
              var txSC = (trC.tx - effCam.x) * s + viewW * 0.5;
              var tySC = (trC.ty - effCam.y) * s + viewH * 0.5;
              var scCC = (trC.crown_m * crownBoostGL / TILE_M) * s;
              if (txSC < -scCC || txSC > viewW + scCC || tySC < -scCC || tySC > viewH + scCC) continue;
              var underC = isMicro && Math.hypot(liveState.x - trC.tx, liveState.y - trC.ty) < (trC.crown_m * 0.50 / TILE_M);
              if (underC) playerUnderCanopyGL = true;
              gl.addCanopyImg(spImgC, txSC, tySC, scCC, scCC, trC.sway || 0, underC ? 0.38 : 1);
              if (isMicro && s >= 42) {
                drawnProps.push({ prop: trC, sx: txSC, sy: tySC, hitR: Math.max(11, s * 0.16) });
                if (hoverPropId === trC.id && trC.label) {
                  pendingNameplates.push({ text: trC.label, x: txSC, y: tySC - scCC * 0.32 - 10, isLandmark: false, isActive: true });
                }
              }
            }
          }
        }

        // Day / Dusk / Deep-Night Atmospheric Lighting + Additive Warm Lantern Halos on GPU (ZERO CPU gradients!)
        var isNightUiG = document.body.classList.contains('sw-night') || document.body.classList.contains('night');
        var clockElG = document.getElementById('oi-weather-pill') || document.getElementById('oi-clock-text');
        var skyTxtG = clockElG ? String(clockElG.textContent || '') : '';
        var isDeepNightG = isNightUiG || skyTxtG.indexOf('深宵') >= 0 || skyTxtG.indexOf('夜闌') >= 0 || skyTxtG.indexOf('夜靜') >= 0 || skyTxtG.indexOf('殘夜') >= 0;
        var isDuskG = !isDeepNightG && (skyTxtG.indexOf('黃昏') >= 0 || skyTxtG.indexOf('夕') >= 0 || skyTxtG.indexOf('入夜') >= 0);
        var isDawnG = !isDeepNightG && !isDuskG && (skyTxtG.indexOf('拂曉') >= 0 || skyTxtG.indexOf('黎明') >= 0);
        if (isDeepNightG) {
          gl.addLightTint(0x0c142e, 0.46, viewW, viewH);
          if (isMicro && !isAtlas) {
            gl.addAdditiveGlow(ppGL[0], ppGL[1], Math.max(70, s * 1.55), 0.55);
            for (var ldi = 0; ldi < liveState.sceneDoors.length; ldi++) {
              var ld = liveState.sceneDoors[ldi];
              var ldv = DOOR_VEC[ld.side];
              var ldp = w2s(ld.tx + 0.5 + ldv[0] * 0.55, ld.ty + 0.5 + ldv[1] * 0.55);
              if (ldp[0] < -100 || ldp[0] > viewW + 100 || ldp[1] < -100 || ldp[1] > viewH + 100) continue;
              gl.addAdditiveGlow(ldp[0], ldp[1], Math.max(48, s * 0.95), 0.52);
            }
          }
        } else if (isDuskG) {
          gl.addLightTint(0xb6622e, 0.16, viewW, viewH);
        } else if (isDawnG) {
          gl.addLightTint(0x5470a4, 0.14, viewW, viewH);
        }

        // Flush entire WebGL2 GPU stage in one batch pass (guarded against transient GPU/driver failures)!
        try {
          gl.endFrame();
          glRenderErrCount = 0;
        } catch (glErr) {
          glRenderErrCount++;
          if (window.console && console.error) {
            console.error('[Island5mEngine] WebGL2 endFrame error (attempt ' + glRenderErrCount + '):', glErr);
          }
          try { gl.invalidateChunks(); } catch (_) {}
          if (glRenderErrCount >= 3) {
            try { gl.destroy(); } catch (_) {}
            if (shared.activeWebGL === gl) shared.activeWebGL = null;
            gl = null;
            if (glCanvas) glCanvas.style.display = 'none';
          }
          return;
        }

        // === TOP TRANSPARENT 2D OVERLAY: ONLY crisp parchment nameplates, NPCs/Player, vehicles, signposts & HUD ===
        resolveNameplateCollisions(ctx, pendingNameplates);
        for (var npi2 = 0; npi2 < pendingNameplates.length; npi2++) {
          var np2 = pendingNameplates[npi2];
          drawCartographicNameplate(ctx, np2.text, np2.x, np2.y, np2.isLandmark, np2.isActive, np2.align, np2.clampX);
        }
        var gameCrowdZoomAlpha = isAtlas ? 1.0 : Math.min(1, Math.max(0, (s - 18) / 8));
        if (liveState.townCrowd && liveState.townCrowd.length > 0 && (isAtlas ? (s >= 7) : (gameCrowdZoomAlpha > 0.015))) {
          for (var tci = 0; tci < liveState.townCrowd.length; tci++) {
            var tc = liveState.townCrowd[tci];
            var tcAlpha = (tc.alpha === undefined ? 0.94 : tc.alpha * 0.94);
            if (!isAtlas) {
              if (Math.hypot(tc.x - liveState.x, tc.y - liveState.y) > NPC_SIGHT_OUTER_TILES) continue;
              var tcSight = (typeof tc.sightAlpha === 'number') ? tc.sightAlpha : computePlayerSightAlpha(tc.x, tc.y);
              tcAlpha *= tcSight * gameCrowdZoomAlpha;
              if (tcAlpha <= 0.015) continue;
            }
            var tcp = w2s(tc.x, tc.y);
            if (tcp[0] < -20 || tcp[0] > viewW + 20 || tcp[1] < -20 || tcp[1] > viewH + 20) continue;
            if (s >= 14) {
              drawHumanoidCircle(tcp[0], tcp[1], s, tc.glyph, false, tc.angle || 0, tc.isMoving ? (tc.walkPhase || 0) : 0, tcAlpha, tc.color);
            } else if (isAtlas) {
              var mRad = Math.max(2.0, s * 0.22);
              ctx.save();
              ctx.fillStyle = 'rgba(20, 14, 9, 0.34)';
              ctx.beginPath(); ctx.ellipse(tcp[0] + 0.6, tcp[1] + mRad * 0.75, mRad * 1.1, mRad * 0.65, 0, 0, Math.PI * 2); ctx.fill();
              ctx.fillStyle = tc.color || '#6d4b3c';
              ctx.beginPath(); ctx.arc(tcp[0], tcp[1], mRad, 0, Math.PI * 2); ctx.fill();
              ctx.strokeStyle = 'rgba(255, 242, 212, 0.72)'; ctx.lineWidth = 0.85; ctx.stroke();
              ctx.restore();
            }
          }
        }
        if (s >= 16) {
          drawWorkshopAtmosphere(ctx, w2s, viewW, viewH, s, performance.now());
        }
        if (!isAtlas && gameCrowdZoomAlpha > 0.015) {
          liveState.scenePeople.forEach(function (npc) {
            if (Math.hypot(npc.x - liveState.x, npc.y - liveState.y) > NPC_SIGHT_OUTER_TILES) return;
            var effNpcA = (npc.alpha || 0) * gameCrowdZoomAlpha;
            if (effNpcA <= 0.015) return;
            var np = w2s(npc.x, npc.y);
            if (np[0] < -30 || np[0] > viewW + 30 || np[1] < -30 || np[1] > viewH + 30) return;
            drawHumanoidCircle(np[0], np[1], s, npc.glyph, false, npc.angle || 0, npc.isMoving ? (npc.walkPhase || 0) : 0, effNpcA);
          });
        }
        if (s >= 44 && !isAtlas && !liveState.transit) {
          ctx.save();
          ctx.font = '600 11.5px "Noto Serif TC", "Noto Sans TC", serif';
          ctx.textAlign = 'center';
          var minYG = 68, maxYG = Math.max(minYG + 10, viewH - 116);
          var pillsG = [];
          liveState.sceneExits.forEach(function (ex) {
            var ep = w2s(ex.tx, ex.ty);
            var txt = (ex.dir ? ex.dir + '・' : '') + ex.label + (ex.isFar ? ' ↗' : '');
            var tw = measureTextCached(ctx, '600 11.5px "Noto Serif TC", "Noto Sans TC", serif', txt) + 16;
            var padX = tw * 0.5 + 10;
            var cxp = Math.max(padX, Math.min(viewW - padX, ep[0]));
            var cyp = Math.max(minYG, Math.min(maxYG, ep[1]));
            pillsG.push({ cx: cxp, cy: cyp, tw: tw, txt: txt, isClamped: (cxp !== ep[0] || cyp !== ep[1]), isFar: !!ex.isFar, ex: ex });
          });
          for (var pA = 0; pA < pillsG.length; pA++) {
            for (var pB = 0; pB < pA; pB++) {
              var pa = pillsG[pB], pb = pillsG[pA];
              if (Math.abs(pa.cx - pb.cx) < (pa.tw + pb.tw) * 0.5 + 8 && Math.abs(pa.cy - pb.cy) < 27) {
                var nUp = pb.cy - 28;
                pb.cy = (nUp >= minYG) ? nUp : Math.min(maxYG, pb.cy + 28);
              }
            }
          }
          pillsG.forEach(function (pl) {
            ctx.fillStyle = pl.isFar ? 'rgba(32, 38, 44, 0.78)' : (pl.isClamped ? 'rgba(42, 31, 20, 0.80)' : 'rgba(38, 28, 18, 0.90)');
            ctx.strokeStyle = pl.isFar ? 'rgba(182, 202, 220, 0.65)' : 'rgba(232, 192, 126, 0.78)';
            ctx.lineWidth = 1.2;
            ctx.beginPath(); ctx.roundRect(pl.cx - pl.tw * 0.5, pl.cy - 11, pl.tw, 22, 11); ctx.fill(); ctx.stroke();
            ctx.fillStyle = pl.isFar ? '#dce8f4' : '#f8ecd4';
            ctx.fillText(pl.txt, pl.cx, pl.cy + 4);
            drawnExitPills.push({ x0: pl.cx - pl.tw * 0.5, y0: pl.cy - 11, x1: pl.cx + pl.tw * 0.5, y1: pl.cy + 11, ex: pl.ex });
          });
          ctx.restore();
        }
        if (s < 11) {
          ctx.save();
          ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
          var drawnG = [];
          shared.world.towns.forEach(function (town) {
            if (!town.major && s < 0.25) return;
            var tp = w2s(town.tile[0], town.tile[1]);
            if (tp[0] < -80 || tp[0] > viewW + 80 || tp[1] < -30 || tp[1] > viewH + 30) return;
            if (!town.major && drawnG.some(function (q) { return Math.hypot(q[0] - tp[0], q[1] - tp[1]) < 42; })) return;
            drawnG.push(tp);
            if (town.major && s >= 2.2) {
              var ly = tp[1] - Math.min(viewH * 0.25, 19 * s + 14);
              drawCartographicNameplate(ctx, town.name, tp[0], ly, true, false);
            } else {
              ctx.fillStyle = town.major ? '#8b2020' : '#5e4a34';
              ctx.beginPath(); ctx.arc(tp[0], tp[1], town.major ? 4 : 2.6, 0, Math.PI * 2); ctx.fill();
              ctx.font = (town.major ? '700 12px' : '600 10.5px') + ' "Noto Serif TC", "Noto Sans TC", serif';
              ctx.lineWidth = 3; ctx.strokeStyle = 'rgba(247, 240, 227, 0.92)';
              var lblX = tp[0] + (town.major ? 14 : 7);
              ctx.strokeText(town.name, lblX, tp[1]);
              ctx.fillStyle = '#2c1e0f'; ctx.fillText(town.name, lblX, tp[1]);
            }
          });
          ctx.restore();
        }
        if (liveState.targetX !== null && isMicro) {
          var rpG = w2s(liveState.targetX, liveState.targetY);
          ctx.save();
          var brG = Math.max(5, s * 0.08);
          ctx.strokeStyle = liveState.clickRun ? 'rgba(240, 146, 62, 0.95)' : 'rgba(255, 226, 168, 0.85)';
          ctx.lineWidth = 2;
          ctx.beginPath(); ctx.arc(rpG[0], rpG[1], brG, 0, Math.PI * 2); ctx.stroke();
          if (liveState.clickRun) {
            ctx.strokeStyle = 'rgba(255, 210, 130, 0.7)'; ctx.lineWidth = 1.4;
            ctx.beginPath(); ctx.arc(rpG[0], rpG[1], brG * 1.65, 0, Math.PI * 2); ctx.stroke();
          }
          ctx.restore();
        }
        drawnVehicles = [];
        if (!isAtlas) drawLiveVehicles(ctx, effCam, viewW, viewH, performance.now(), drawnVehicles);
        var ridingNowG = !!(liveState.transit && liveState.transit.vehicle_id && shared.liveVehicles.has(liveState.transit.vehicle_id));
        if (!isAtlas && !ridingNowG) {
          if (!isMicro) {
            drawHumanoidCircle(ppGL[0], ppGL[1], s, liveState.playerChar, true, liveState.angle, liveState.walkPhase);
          } else if (playerUnderCanopyGL) {
            var rDashG = Math.max(5, (PERSON_DIAM_M * 0.5 / TILE_M) * s);
            var bobDG = Math.sin(liveState.walkPhase || 0) * Math.min(1.8, rDashG * 0.08);
            ctx.save();
            ctx.strokeStyle = 'rgba(255, 244, 210, 0.96)'; ctx.lineWidth = Math.max(2, rDashG * 0.15);
            ctx.setLineDash([4, 3]); ctx.beginPath(); ctx.arc(ppGL[0], ppGL[1] + bobDG, rDashG + 1.5, 0, Math.PI * 2); ctx.stroke(); ctx.setLineDash([]);
            if (rDashG >= 7) {
              ctx.fillStyle = 'rgba(255, 249, 232, 0.96)';
              ctx.font = '700 ' + Math.round(rDashG * 1.08) + 'px "Noto Serif TC", serif';
              ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
              ctx.fillText(liveState.playerChar || '我', ppGL[0], ppGL[1] + bobDG + 0.5);
            }
            ctx.restore();
          } else {
            drawHumanoidCircle(ppGL[0], ppGL[1], s, liveState.playerChar, true, liveState.angle, liveState.walkPhase);
          }
        }
        if (onRenderOverlay) {
          ctx.save();
          onRenderOverlay(ctx, viewW, viewH, cam, {
            w2s: w2s, s2w: s2w, azToTile: azToTile, tileToAz: tileToAz,
            resolveNodeAnchor: resolveNodeAnchor, resolveVehicleAnchor: resolveVehicleAnchor,
            fullIslandTilePx: fullIslandTilePx,
          });
          ctx.restore();
        }
        if (!isModal && !isAtlas) {
          var hudTxtG = null;
          if (liveState.transit) {
            var tIconG = liveState.transit.mode === 'barge' ? '⛵ 航行中' : '🐎 搭乘中';
            var tNextG = liveState.transit.next_stop_name ? (' · 下一站：' + shortName(liveState.transit.next_stop_name)) : '';
            hudTxtG = tIconG + ' · ' + (liveState.transit.line_name || '班車') + tNextG;
          } else if (liveState.waitingTransit) {
            var wtG = liveState.waitingTransit;
            hudTxtG = '⏳ 站牌候車 · ' + (wtG.line_name || '班車') + '（距此 ' + (wtG.stops_away || 1) + ' 站）';
          } else if (isMicro) {
            var walkDistMG = Math.round(Math.hypot(liveState.x - liveState.anchorX, liveState.y - liveState.anchorY) * TILE_M);
            var underG = sampleTileFull(Math.floor(liveState.x), Math.floor(liveState.y));
            if (walkDistMG >= 25 || underG.g === G_FOREST || liveState.targetX !== null) {
              var terrNameG = (underG.ov & OV_ROAD_STONE) ? '石板街'
                : (underG.ov & OV_ROAD_DIRT) ? (isForestDirtAt(Math.floor(liveState.x), Math.floor(liveState.y)) ? '林間泥徑' : '夯土泥道')
                : (underG.ov & OV_PIER) ? '木棧碼頭'
                : underG.g === G_FOREST ? '深林樹海'
                : underG.g === G_MOUNTAIN ? '峻嶺山脈'
                : underG.g === G_CLIFF ? '岩崖坡地'
                : underG.g === G_SAND ? '海岸沙灘'
                : underG.g === G_FARMLAND ? '郊外農田' : '開闊草坡';
              var distStrG = walkDistMG >= 1000 ? ((walkDistMG / 1000).toFixed(2) + 'km') : (walkDistMG + 'm');
              hudTxtG = walkDistMG >= 6 ? (terrNameG + ' · 距' + (liveState.nodeShortName || '起點') + ' ' + distStrG) : (terrNameG + ' · ' + (liveState.nodeShortName || '起點'));
              if (liveState.targetX !== null) {
                var remMG = Math.round(Math.hypot(liveState.targetX - liveState.x, liveState.targetY - liveState.y) * TILE_M);
                if (remMG >= 25) hudTxtG += ' · 目標 ' + (remMG >= 1000 ? ((remMG / 1000).toFixed(2) + 'km') : (remMG + 'm'));
              }
            }
          }
          if (hudTxtG) {
            ctx.save();
            var hFont = '600 11.5px "Noto Sans TC", sans-serif';
            ctx.font = hFont; ctx.textAlign = 'left';
            var placePillG = document.getElementById('oi-place-pill');
            var hudXG = 12, hudYG = 12;
            if (placePillG && placePillG.offsetWidth > 0) {
              var pRectG = placePillG.getBoundingClientRect();
              var cRectG = canvas.getBoundingClientRect();
              hudXG = Math.round(pRectG.right - cRectG.left + 8);
              hudYG = Math.round(pRectG.top - cRectG.top + Math.max(0, (pRectG.height - 24) * 0.5));
              if (hudXG + 140 > viewW - 96) { hudXG = 12; hudYG = Math.round(pRectG.bottom - cRectG.top + 6); }
            }
            var hwG = Math.min(Math.max(80, viewW - hudXG - 96), measureTextCached(ctx, hFont, hudTxtG) + 18);
            ctx.fillStyle = liveState.transit ? 'rgba(34, 24, 12, 0.88)' : (liveState.waitingTransit ? 'rgba(22, 30, 38, 0.86)' : 'rgba(22, 20, 18, 0.78)');
            ctx.strokeStyle = liveState.transit ? 'rgba(246, 206, 118, 0.78)' : 'rgba(232, 198, 144, 0.45)';
            ctx.lineWidth = 1;
            ctx.beginPath(); ctx.roundRect(hudXG, hudYG, hwG, 24, 12); ctx.fill(); ctx.stroke();
            ctx.fillStyle = '#f8ecd4'; ctx.fillText(hudTxtG, hudXG + 9, hudYG + 16, hwG - 16);
            ctx.restore();
          }
        }
        // Update bottom-left metric scale bar on WebGL2 path too (previously skipped by early return!)
        var pxPerMG = s / TILE_M;
        var stepsMG = [1, 2, 5, 10, 20, 50, 100, 500, 1000, 5000, 20000];
        var chosenG = 5;
        for (var siG = 0; siG < stepsMG.length; siG++) {
          var wpxG = stepsMG[siG] * pxPerMG;
          if (wpxG >= 80 && wpxG <= 170) { chosenG = stepsMG[siG]; break; }
          if (wpxG < 80) chosenG = stepsMG[siG];
        }
        scaleBar.style.width = Math.max(24, Math.min(170, Math.round(chosenG * pxPerMG))) + 'px';
        scaleTxt.textContent = chosenG >= 1000 ? (chosenG / 1000) + ' km' : chosenG + ' m';
        return;
      }

      // === FALLBACK CANVAS 2D PATH (if WebGL is unavailable on legacy hardware) ===
      // Google-Maps-style Strictly Layered Stack:
      //   Layer 0 (Bottom) : Full-canvas Deep Sea Base (#4e8a9c)
      //   Layer 1          : Sparse Multi-Level Static Basemap Pyramid (Landmass + Nearshore, z=0..8, 0.00px seam)
      //   Layer 2          : Transparent 5m×5m Logical Coordinate Grid (38,425 × 38,425)
      //   Layer 3 (Top)    : Discrete & Dynamic Objects stacked strictly ABOVE the transparent grid!
      var isMid = s >= 3.5 && microAlpha < 0.999;

      // Layer 0: Full-canvas Deep Sea Base (matches exact outer edge RGB #2f6c7b of hand-painted deep-sea watercolor!)
      ctx.fillStyle = '#2f6c7b';
      ctx.fillRect(0, 0, viewW, viewH);

      // Layer 1: Multi-Level Static Basemap Pyramid (Landmass + Nearshore + Hydrology + Mountains) + High-Res Town Bare-Ground Insets
      var bmState = { minAvailZ: -1, fullyLoaded: false };
      if (shared.basemap.ready) {
        bmState = drawBasemapPyramid(ctx, cam, viewW, viewH);
      } else if (shared.macroImg) {
        var b0 = w2s(0, 0);
        var mapPx = shared.worldTiles * s;
        ctx.imageSmoothingEnabled = true;
        ctx.drawImage(shared.macroImg, b0[0], b0[1], mapPx, mapPx);
      }
      // At macro overview zoom, softly feather the outer 6% ocean border of [0..worldTiles] into #2f6c7b so ZERO square canvas seam appears on widescreen modals!
      if (s < 0.25) {
        var f0 = w2s(0, 0);
        var fSpan = shared.worldTiles * s;
        var fBand = Math.max(18, fSpan * 0.065);
        ctx.save();
        var gL = ctx.createLinearGradient(f0[0], 0, f0[0] + fBand, 0);
        gL.addColorStop(0, '#2f6c7b'); gL.addColorStop(1, 'rgba(47, 108, 123, 0)');
        ctx.fillStyle = gL; ctx.fillRect(f0[0] - 2, f0[1] - 2, fBand + 2, fSpan + 4);
        var gR = ctx.createLinearGradient(f0[0] + fSpan, 0, f0[0] + fSpan - fBand, 0);
        gR.addColorStop(0, '#2f6c7b'); gR.addColorStop(1, 'rgba(47, 108, 123, 0)');
        ctx.fillStyle = gR; ctx.fillRect(f0[0] + fSpan - fBand, f0[1] - 2, fBand + 2, fSpan + 4);
        var gT = ctx.createLinearGradient(0, f0[1], 0, f0[1] + fBand);
        gT.addColorStop(0, '#2f6c7b'); gT.addColorStop(1, 'rgba(47, 108, 123, 0)');
        ctx.fillStyle = gT; ctx.fillRect(f0[0] - 2, f0[1] - 2, fSpan + 4, fBand + 2);
        var gB = ctx.createLinearGradient(0, f0[1] + fSpan, 0, f0[1] + fSpan - fBand);
        gB.addColorStop(0, '#2f6c7b'); gB.addColorStop(1, 'rgba(47, 108, 123, 0)');
        ctx.fillStyle = gB; ctx.fillRect(f0[0] - 2, f0[1] + fSpan - fBand, fSpan + 4, fBand + 2);
        ctx.restore();
      }
      drawTownGroundInsets(ctx, cam, viewW, viewH);

      // Layer 3 (Macro/Regional, s < 3.5): Pure natural island — NO pre-baked static highway lines! Only cartographic town markers stacked ABOVE the transparent 5m grid!
      if (s < 3.5 && microAlpha < 0.999) {
        ctx.save();
        shared.world.towns.forEach(function (town) {
          var tp = w2s(town.tile[0], town.tile[1]);
          if (tp[0] < -40 || tp[0] > viewW + 40 || tp[1] < -40 || tp[1] > viewH + 40) return;
          if (town.major) {
            var rM = Math.max(4.5, Math.min(10, 14 * s + 3.2));
            ctx.fillStyle = '#b84a2d';
            ctx.strokeStyle = '#fdf6e6';
            ctx.lineWidth = 1.6;
            ctx.beginPath();
            ctx.arc(tp[0], tp[1], rM, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
          } else if (s >= 0.08) {
            var rS = Math.max(2.6, Math.min(5.5, 6 * s + 1.8));
            ctx.fillStyle = '#8b4d31';
            ctx.strokeStyle = '#f5ecd8';
            ctx.lineWidth = 1.1;
            ctx.beginPath();
            ctx.arc(tp[0], tp[1], rS, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
          }
        });
        ctx.restore();
      }

      if (isMid) {
        var wMin = s2w(0, 0), wMax = s2w(viewW, viewH);
        var btx0 = Math.max(0, Math.floor(wMin[0]) - 2);
        var bty0 = Math.max(0, Math.floor(wMin[1]) - 2);
        var btx1 = Math.min(shared.worldTiles - 1, Math.ceil(wMax[0]) + 2);
        var bty1 = Math.min(shared.worldTiles - 1, Math.ceil(wMax[1]) + 2);
        var stride = 1;
        while (Math.ceil((btx1 - btx0 + 1) / stride) * Math.ceil((bty1 - bty0 + 1) / stride) > 95000) stride++;
        var mw = Math.max(1, Math.ceil((btx1 - btx0 + 1) / stride));
        var mh = Math.max(1, Math.ceil((bty1 - bty0 + 1) / stride));
        var dx0 = (btx0 - cam.x) * s + viewW * 0.5;
        var dy0 = (bty0 - cam.y) * s + viewH * 0.5;
        var dwM = mw * stride * s;
        var dhM = mh * stride * s;

        // Clean road-free basemap pyramid (z=7..8) already provides the crisp bare terrain floor around major towns underneath the transparent 5m grid!
        // Only run procedural terrain fallback in sparse wilderness where z<7 tiles are omitted.
        var useStaticBasemapFloor = shared.basemap.ready && bmState.minAvailZ >= 7;

        var totalPix = mw * mh;
        var maskSand = useStaticBasemapFloor ? null : new Uint8Array(totalPix);
        var maskFarm = useStaticBasemapFloor ? null : new Uint8Array(totalPix);
        var maskWater = useStaticBasemapFloor ? null : new Uint8Array(totalPix);
        var maskDeep = useStaticBasemapFloor ? null : new Uint8Array(totalPix);
        var hasSand = false, hasFarm = false, hasWater = false, hasDeep = false;
        var townCobble = [], townRoads = [], townDirtPaths = [], townForestDirtPaths = [], townCanals = [], townWalls = [], townFences = [], townPiers = [], townBridges = [], townRoofs = [];

        for (var my = 0; my < mh; my++) {
          var tyM = Math.min(shared.worldTiles - 1, bty0 + my * stride);
          var rowIdx = my * mw;
          for (var mx = 0; mx < mw; mx++) {
            var txM = Math.min(shared.worldTiles - 1, btx0 + mx * stride);
            var tM = sampleTileFull(txM, tyM);
            if (!useStaticBasemapFloor) {
              var piM = rowIdx + mx;
              if (tM.g === G_SAND) { maskSand[piM] = 255; hasSand = true; }
              else if (tM.g === G_FARMLAND) { maskFarm[piM] = 255; hasFarm = true; }
              else if (tM.g === G_SHALLOW) { maskWater[piM] = 255; hasWater = true; }
              else if (tM.g === G_SEA) { maskWater[piM] = 255; maskDeep[piM] = 255; hasWater = true; hasDeep = true; }
            }
            if (tM.g === G_COBBLE && !(tM.ov & OV_RIVER)) townCobble.push(txM, tyM);
            if (tM.ov & OV_ROAD_DIRT) {
              if (isForestDirtAt(txM, tyM)) townForestDirtPaths.push(txM, tyM);
              else townDirtPaths.push(txM, tyM);
            }
            if (tM.ov & OV_ROAD_STONE) townRoads.push(txM, tyM);
            if (tM.ov & OV_RIVER) townCanals.push(txM, tyM);
            if (tM.ov & OV_WALL) townWalls.push(txM, tyM);
            if (tM.ov & OV_FENCE) townFences.push(txM, tyM);
            if (tM.ov & OV_PIER) townPiers.push(txM, tyM);
            if (tM.ov & OV_BRIDGE) townBridges.push(txM, tyM);
            if (tM.bld !== BLD_NONE && tM.bld !== BLD_TOWER) townRoofs.push(txM, tyM, tM.bld);
          }
        }

        if (!useStaticBasemapFloor) {
          if (!shared.midLayerCanvas) {
            shared.midLayerCanvas = document.createElement('canvas');
            shared.midLayerCtx = shared.midLayerCanvas.getContext('2d');
          }
          var lcw = Math.max(8, Math.round(viewW)), lch = Math.max(8, Math.round(viewH));
          if (shared.midLayerCanvas.width !== lcw || shared.midLayerCanvas.height !== lch) {
            shared.midLayerCanvas.width = lcw;
            shared.midLayerCanvas.height = lch;
          }
          var lctx = shared.midLayerCtx;
          var makeWorldPat = function (img, scaleMul) {
            if (!img) return null;
            var p = getCachedPattern(lctx, img);
            if (p && p.setTransform && typeof DOMMatrix !== 'undefined') {
              var scP = (s * scaleMul) / (img.naturalWidth || 160);
              p.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scP, scP));
            }
            return p;
          };
          var blitMaskedPattern = function (maskArr, tileImg, scaleMul, fallbackCol, tintCol) {
            var mImg = ensureMidBuffer(mw, mh);
            var mDat = mImg.data;
            for (var i = 0; i < totalPix; i++) {
              var o = i * 4;
              mDat[o] = 255; mDat[o + 1] = 255; mDat[o + 2] = 255; mDat[o + 3] = maskArr[i];
            }
            shared.midCtx.putImageData(mImg, 0, 0);
            lctx.save();
            lctx.globalCompositeOperation = 'source-over';
            lctx.clearRect(0, 0, lcw, lch);
            lctx.imageSmoothingEnabled = true;
            lctx.drawImage(shared.midCanvas, dx0, dy0, dwM, dhM);
            lctx.globalCompositeOperation = 'source-in';
            lctx.fillStyle = makeWorldPat(tileImg, scaleMul) || fallbackCol;
            lctx.fillRect(0, 0, lcw, lch);
            if (tintCol) {
              lctx.fillStyle = tintCol;
              lctx.fillRect(0, 0, lcw, lch);
            }
            lctx.restore();
            ctx.drawImage(shared.midLayerCanvas, 0, 0, viewW, viewH);
          };

          // Remote wilderness fallback ground (dual-octave aperiodic grass -> ZERO tiling stripes!)
          ctx.save();
          var gPatM = getCachedPattern(ctx, shared.tiles.grass);
          if (gPatM && gPatM.setTransform && typeof DOMMatrix !== 'undefined') {
            var scGM = (s * 1.95) / (shared.tiles.grass.naturalWidth || 160);
            gPatM.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scGM, scGM));
          }
          ctx.fillStyle = gPatM || '#b0ad57';
          ctx.fillRect(0, 0, viewW, viewH);
          if (gPatM && gPatM.setTransform && typeof DOMMatrix !== 'undefined') {
            var scGM2 = (s * 2.71) / (shared.tiles.grass.naturalWidth || 160);
            gPatM.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).rotate(37).scale(scGM2, scGM2));
            ctx.save();
            ctx.globalAlpha = 0.46;
            ctx.fillStyle = gPatM;
            ctx.fillRect(0, 0, viewW, viewH);
            ctx.restore();
          }
          if (hasSand) blitMaskedPattern(maskSand, shared.tiles.sand, 2.2, '#f2dfa8', null);
          if (hasFarm) blitMaskedPattern(maskFarm, shared.tiles.farmland, 1.5, '#b6853c', null);
          if (hasWater) {
            var surfImg = ensureMidBuffer(mw, mh);
            var sDat = surfImg.data;
            for (var si2 = 0; si2 < totalPix; si2++) {
              var so = si2 * 4;
              sDat[so] = 224; sDat[so + 1] = 246; sDat[so + 2] = 242; sDat[so + 3] = maskWater[si2];
            }
            shared.midCtx.putImageData(surfImg, 0, 0);
            ctx.save();
            ctx.imageSmoothingEnabled = true;
            ctx.globalAlpha = 0.65;
            ctx.drawImage(shared.midCanvas, dx0 - 2.5, dy0 - 1.5, dwM + 5, dhM + 3);
            ctx.restore();
            blitMaskedPattern(maskWater, shared.tiles.sea, 2.4, '#8bcfd2', 'rgba(135, 212, 218, 0.24)');
          }
          if (hasDeep) blitMaskedPattern(maskDeep, shared.tiles.sea, 2.6, '#619eac', 'rgba(42, 92, 118, 0.34)');

          // Smooth Anti-Aliased Vector Rivers & Highways for sparse wilderness fallback
          ctx.lineCap = 'round';
          ctx.lineJoin = 'round';
          var rbx0M = Math.floor(btx0 / 128) - 1, rbx1M = Math.floor(btx1 / 128) + 1;
          var rby0M = Math.floor(bty0 / 128) - 1, rby1M = Math.floor(bty1 / 128) + 1;
          var seenRvM = new Set();
          var riverDraws = [];
          for (var rbyM = rby0M; rbyM <= rby1M; rbyM++) {
            for (var rbxM = rbx0M; rbxM <= rbx1M; rbxM++) {
              var rvArr = shared.riverBuckets.get(rbxM + ',' + rbyM);
              if (!rvArr) continue;
              for (var rvi = 0; rvi < rvArr.length; rvi++) {
                var rvS = rvArr[rvi];
                if (seenRvM.has(rvS)) continue;
                seenRvM.add(rvS);
                if (Math.max(rvS.ax, rvS.bx) < btx0 - 8 || Math.min(rvS.ax, rvS.bx) > btx1 + 8 ||
                    Math.max(rvS.ay, rvS.by) < bty0 - 8 || Math.min(rvS.ay, rvS.by) > bty1 + 8) continue;
                riverDraws.push({
                  x0: (rvS.ax - cam.x) * s + viewW * 0.5,
                  y0: (rvS.ay - cam.y) * s + viewH * 0.5,
                  x1: (rvS.bx - cam.x) * s + viewW * 0.5,
                  y1: (rvS.by - cam.y) * s + viewH * 0.5,
                  w: Math.max(4, (rvS.meta.width_tiles || 3) * 1.9 * s),
                });
              }
            }
          }
          if (riverDraws.length > 0) {
            ctx.strokeStyle = 'rgba(72, 120, 128, 0.45)';
            for (var rd1 = 0; rd1 < riverDraws.length; rd1++) {
              var r1 = riverDraws[rd1];
              ctx.beginPath(); ctx.moveTo(r1.x0, r1.y0); ctx.lineTo(r1.x1, r1.y1);
              ctx.lineWidth = r1.w + 3; ctx.stroke();
            }
            ctx.strokeStyle = '#7ec8d8';
            for (var rd2 = 0; rd2 < riverDraws.length; rd2++) {
              var r2 = riverDraws[rd2];
              ctx.beginPath(); ctx.moveTo(r2.x0, r2.y0); ctx.lineTo(r2.x1, r2.y1);
              ctx.lineWidth = r2.w; ctx.stroke();
            }
            ctx.strokeStyle = 'rgba(222, 248, 255, 0.24)';
            for (var rd3 = 0; rd3 < riverDraws.length; rd3++) {
              var r3 = riverDraws[rd3];
              ctx.beginPath(); ctx.moveTo(r3.x0, r3.y0); ctx.lineTo(r3.x1, r3.y1);
              ctx.lineWidth = r3.w * 0.34; ctx.stroke();
            }
          }
          ctx.restore();
        }
        // Re-overlay feathered 1024x1024 pure-watercolor town bare-ground insets above procedural wilderness floor & strictly below town architecture
        drawTownGroundInsets(ctx, cam, viewW, viewH);
        // Layer 3: Everything below this point stacks cleanly ABOVE the transparent 5m coordinate grid!
        ctx.save();

        // M4. Dynamic Real-Tread Wilderness Traces (ONLY where real residents, players, or land carriages actually walk/roll — ZERO pre-baked static wild roads!)
        drawDynamicTreadTraces(ctx, cam, viewW, viewH, btx0, bty0, btx1, bty1);

        // M5. Crisp Architectural Town Layer (Smooth 8-Way Organic Dirt Lanes, Cobble Avenues, Curved Walls, Palisades, Piers, Bridges & Hand-Inked Roofs!)
        var tileDraw = stride * s;
        var strokeConnectedNetwork = function (pts, widthFrac, fillAndStrokeStyle, alpha) {
          if (!pts || pts.length === 0) return;
          var set = new Set();
          for (var si = 0; si < pts.length; si += 2) set.add(pts[si] + ',' + pts[si + 1]);
          ctx.save();
          if (alpha !== undefined && alpha < 1) ctx.globalAlpha *= alpha;
          ctx.fillStyle = fillAndStrokeStyle;
          ctx.strokeStyle = fillAndStrokeStyle;
          ctx.lineWidth = tileDraw * widthFrac;
          ctx.lineCap = 'round';
          ctx.lineJoin = 'round';
          // 1. Solid 2x2 interior blocks so plazas & yards never show pinholes
          for (var qi = 0; qi < pts.length; qi += 2) {
            var qx = pts[qi], qy = pts[qi + 1];
            if (set.has((qx + stride) + ',' + qy) && set.has(qx + ',' + (qy + stride)) && set.has((qx + stride) + ',' + (qy + stride))) {
              ctx.fillRect((qx + 0.5 - cam.x) * s + viewW * 0.5 - 0.4, (qy + 0.5 - cam.y) * s + viewH * 0.5 - 0.4, tileDraw + 0.8, tileDraw + 0.8);
            }
          }
          // 2. Smooth 8-way continuous stroke segments (E, S, SE, SW) — ZERO beaded circles!
          ctx.beginPath();
          for (var li = 0; li < pts.length; li += 2) {
            var lx = pts[li], ly = pts[li + 1];
            var lcx = (lx + 0.5 - cam.x) * s + viewW * 0.5;
            var lcy = (ly + 0.5 - cam.y) * s + viewH * 0.5;
            var hasE = set.has((lx + stride) + ',' + ly);
            var hasS = set.has(lx + ',' + (ly + stride));
            var hasW = set.has((lx - stride) + ',' + ly);
            var hasN = set.has(lx + ',' + (ly - stride));
            var linked = false;
            if (hasE) { ctx.moveTo(lcx, lcy); ctx.lineTo(lcx + tileDraw, lcy); linked = true; }
            if (hasS) { ctx.moveTo(lcx, lcy); ctx.lineTo(lcx, lcy + tileDraw); linked = true; }
            if (set.has((lx + stride) + ',' + (ly + stride)) && !hasE && !hasS) {
              ctx.moveTo(lcx, lcy); ctx.lineTo(lcx + tileDraw, lcy + tileDraw); linked = true;
            }
            if (set.has((lx - stride) + ',' + (ly + stride)) && !hasW && !hasS) {
              ctx.moveTo(lcx, lcy); ctx.lineTo(lcx - tileDraw, lcy + tileDraw); linked = true;
            }
            if (!linked && !hasW && !hasN && !set.has((lx - stride) + ',' + (ly - stride)) && !set.has((lx + stride) + ',' + (ly - stride))) {
              ctx.moveTo(lcx, lcy); ctx.lineTo(lcx + 0.1, lcy);
            }
          }
          ctx.stroke();
          ctx.restore();
        };
        if (townCobble.length > 0) {
          var cobBasePat = getCachedPattern(ctx, shared.tiles.cobble);
          if (cobBasePat && cobBasePat.setTransform && typeof DOMMatrix !== 'undefined') {
            var scCbBase = (s * 1.18) / (shared.tiles.cobble.naturalWidth || 160);
            cobBasePat.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scCbBase, scCbBase));
          }
          ctx.save();
          ctx.fillStyle = cobBasePat || '#e2d8c2';
          for (var cbi = 0; cbi < townCobble.length; cbi += 2) {
            var cbx = (townCobble[cbi] - cam.x) * s + viewW * 0.5;
            var cby = (townCobble[cbi + 1] - cam.y) * s + viewH * 0.5;
            ctx.fillRect(cbx - 0.4, cby - 0.4, tileDraw + 0.8, tileDraw + 0.8);
          }
          ctx.fillStyle = 'rgba(246, 240, 226, 0.46)';
          for (var cbi2 = 0; cbi2 < townCobble.length; cbi2 += 2) {
            var cbx2 = (townCobble[cbi2] - cam.x) * s + viewW * 0.5;
            var cby2 = (townCobble[cbi2 + 1] - cam.y) * s + viewH * 0.5;
            ctx.fillRect(cbx2 - 0.4, cby2 - 0.4, tileDraw + 0.8, tileDraw + 0.8);
          }
          // Stone Quay Seawall Coping along water-facing edges in Canvas2D mid-zoom
          var mqThick = Math.max(2.6, tileDraw * 0.22);
          var mqShad = Math.max(2.0, tileDraw * 0.16);
          var mqOut = Math.max(1.1, tileDraw * 0.045);
          var mqHi = Math.max(0.9, tileDraw * 0.055);
          for (var cbi3 = 0; cbi3 < townCobble.length; cbi3 += 2) {
            var mqtx = townCobble[cbi3], mqty = townCobble[cbi3 + 1];
            var mqsx = (mqtx - cam.x) * s + viewW * 0.5;
            var mqsy = (mqty - cam.y) * s + viewH * 0.5;
            var mwE = sampleTileFull(mqtx + stride, mqty).g <= G_SHALLOW;
            var mwW = sampleTileFull(mqtx - stride, mqty).g <= G_SHALLOW;
            var mwN = sampleTileFull(mqtx, mqty - stride).g <= G_SHALLOW;
            var mwS = sampleTileFull(mqtx, mqty + stride).g <= G_SHALLOW;
            if (!mwE && !mwW && !mwN && !mwS) continue;
            if (mwE) {
              ctx.fillStyle = 'rgba(14, 34, 46, 0.36)'; ctx.fillRect(mqsx + tileDraw, mqsy - 0.4, mqShad, tileDraw + 0.8);
              ctx.fillStyle = '#7e786d'; ctx.fillRect(mqsx + tileDraw - mqThick, mqsy - 0.4, mqThick + 0.4, tileDraw + 0.8);
              ctx.fillStyle = '#efe8d6'; ctx.fillRect(mqsx + tileDraw - mqThick, mqsy - 0.4, mqHi, tileDraw + 0.8);
              ctx.fillStyle = '#2b2723'; ctx.fillRect(mqsx + tileDraw - mqOut * 0.5, mqsy - 0.4, mqOut, tileDraw + 0.8);
            }
            if (mwW) {
              ctx.fillStyle = 'rgba(14, 34, 46, 0.36)'; ctx.fillRect(mqsx - mqShad, mqsy - 0.4, mqShad, tileDraw + 0.8);
              ctx.fillStyle = '#7e786d'; ctx.fillRect(mqsx - 0.4, mqsy - 0.4, mqThick + 0.4, tileDraw + 0.8);
              ctx.fillStyle = '#efe8d6'; ctx.fillRect(mqsx + mqThick - mqHi, mqsy - 0.4, mqHi, tileDraw + 0.8);
              ctx.fillStyle = '#2b2723'; ctx.fillRect(mqsx - mqOut * 0.5, mqsy - 0.4, mqOut, tileDraw + 0.8);
            }
            if (mwS) {
              ctx.fillStyle = 'rgba(14, 34, 46, 0.38)'; ctx.fillRect(mqsx - 0.4, mqsy + tileDraw, tileDraw + 0.8, mqShad);
              ctx.fillStyle = '#7e786d'; ctx.fillRect(mqsx - 0.4, mqsy + tileDraw - mqThick, tileDraw + 0.8, mqThick + 0.4);
              ctx.fillStyle = '#efe8d6'; ctx.fillRect(mqsx - 0.4, mqsy + tileDraw - mqThick, tileDraw + 0.8, mqHi);
              ctx.fillStyle = '#2b2723'; ctx.fillRect(mqsx - 0.4, mqsy + tileDraw - mqOut * 0.5, tileDraw + 0.8, mqOut);
            }
            if (mwN) {
              ctx.fillStyle = 'rgba(14, 34, 46, 0.34)'; ctx.fillRect(mqsx - 0.4, mqsy - mqShad, tileDraw + 0.8, mqShad);
              ctx.fillStyle = '#7e786d'; ctx.fillRect(mqsx - 0.4, mqsy - 0.4, tileDraw + 0.8, mqThick + 0.4);
              ctx.fillStyle = '#efe8d6'; ctx.fillRect(mqsx - 0.4, mqsy + mqThick - mqHi, tileDraw + 0.8, mqHi);
              ctx.fillStyle = '#2b2723'; ctx.fillRect(mqsx - 0.4, mqsy - mqOut * 0.5, tileDraw + 0.8, mqOut);
            }
          }
          ctx.restore();
        }
        if (townDirtPaths.length > 0) {
          var dirtSrcM = shared.dirtTileCanvas;
          var dirtPatM = dirtSrcM ? getCachedPattern(ctx, dirtSrcM) : null;
          if (dirtPatM && dirtPatM.setTransform && typeof DOMMatrix !== 'undefined') {
            var scDm = (s * 1.65) / (dirtSrcM.naturalWidth || dirtSrcM.width || 160);
            dirtPatM.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scDm, scDm));
          }
          strokeConnectedNetwork(townDirtPaths, 0.86, 'rgba(72, 58, 36, 0.36)', 0.90);
          strokeConnectedNetwork(townDirtPaths, 0.76, dirtPatM || 'rgba(136, 106, 70, 0.94)', 0.96);
        }
        if (townForestDirtPaths.length > 0) {
          var fDirtSrcM = shared.forestDirtTileCanvas || shared.dirtTileCanvas;
          var fDirtPatM = fDirtSrcM ? getCachedPattern(ctx, fDirtSrcM) : null;
          if (fDirtPatM && fDirtPatM.setTransform && typeof DOMMatrix !== 'undefined') {
            var scFdm = (s * 1.65) / (fDirtSrcM.naturalWidth || fDirtSrcM.width || 160);
            fDirtPatM.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scFdm, scFdm));
          }
          strokeConnectedNetwork(townForestDirtPaths, 0.80, 'rgba(50, 42, 24, 0.42)', 0.90);
          strokeConnectedNetwork(townForestDirtPaths, 0.68, fDirtPatM || 'rgba(104, 81, 56, 0.96)', 0.96);
        }
        if (townRoads.length > 0) {
          var darkCobMid = getDarkCobbleTile() || shared.tiles.cobble;
          var cobPat = getCachedPattern(ctx, darkCobMid);
          if (cobPat && cobPat.setTransform && typeof DOMMatrix !== 'undefined') {
            var scCb = (s * 1.2) / (darkCobMid.naturalWidth || darkCobMid.width || 160);
            cobPat.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scCb, scCb));
          }
          strokeConnectedNetwork(townRoads, 0.92, '#5a554c', 1.0);
          strokeConnectedNetwork(townRoads, 0.86, cobPat || '#8c867a', 1.0);
        }
        if (townCanals.length > 0) {
          // Only draw procedural river/pond overlays OUTSIDE hand-painted town watercolor insets (keeps WGH's pure watercolor Zeon River untouched!)
          var filteredCanals = [];
          var insArrC = shared.townGroundInsets || [];
          for (var fci = 0; fci < townCanals.length; fci += 2) {
            var fcx = townCanals[fci], fcy = townCanals[fci + 1];
            var inInset = false;
            for (var ic2 = 0; ic2 < insArrC.length; ic2++) {
              var iObj = insArrC[ic2];
              if (iObj && iObj.img && fcx >= iObj.x0 + 2 && fcx <= iObj.x0 + iObj.w - 2 && fcy >= iObj.y0 + 2 && fcy <= iObj.y0 + iObj.h - 2) {
                inInset = true; break;
              }
            }
            if (!inInset) filteredCanals.push(fcx, fcy);
          }
          if (filteredCanals.length > 0) {
            strokeConnectedNetwork(filteredCanals, 1.12, '#cbb88c', 0.80);
            strokeConnectedNetwork(filteredCanals, 0.96, 'rgba(46, 86, 98, 0.50)', 0.90);
            strokeConnectedNetwork(filteredCanals, 0.86, '#7ec4cf', 0.94);
          }
        }
        if (townBridges.length > 0) {
          var brSet = new Set();
          for (var tbs = 0; tbs < townBridges.length; tbs += 2) brSet.add(townBridges[tbs] + ',' + townBridges[tbs + 1]);
          ctx.fillStyle = '#d0bf9c';
          ctx.strokeStyle = '#4c3e2c';
          ctx.lineWidth = Math.max(0.9, s * 0.09);
          for (var tbi = 0; tbi < townBridges.length; tbi += 2) {
            var btx = townBridges[tbi], bty = townBridges[tbi + 1];
            var bxS = (btx - cam.x) * s + viewW * 0.5;
            var byS = (bty - cam.y) * s + viewH * 0.5;
            ctx.fillRect(bxS - 0.3, byS - 0.3, tileDraw + 0.6, tileDraw + 0.6);
            // Only stroke exposed outer bridge parapet edges (no black seam slicing across middle of multi-tile bridges!)
            ctx.beginPath();
            if (!brSet.has(btx + ',' + (bty - stride)) && !brSet.has(btx + ',' + (bty + stride))) {
              ctx.moveTo(bxS, byS); ctx.lineTo(bxS + tileDraw, byS);
              ctx.moveTo(bxS, byS + tileDraw); ctx.lineTo(bxS + tileDraw, byS + tileDraw);
            } else {
              ctx.moveTo(bxS, byS); ctx.lineTo(bxS, byS + tileDraw);
              ctx.moveTo(bxS + tileDraw, byS); ctx.lineTo(bxS + tileDraw, byS + tileDraw);
            }
            ctx.stroke();
          }
        }
        if (townPiers.length > 0) {
          ctx.save();
          for (var tpi = 0; tpi < townPiers.length; tpi += 2) {
            var pxS = (townPiers[tpi] - cam.x) * s + viewW * 0.5;
            var pyS = (townPiers[tpi + 1] - cam.y) * s + viewH * 0.5;
            ctx.fillStyle = 'rgba(20, 38, 44, 0.28)';
            ctx.fillRect(pxS + s * 0.08, pyS + s * 0.12, tileDraw + 0.4, tileDraw + 0.4);
            ctx.fillStyle = '#ad875a';
            ctx.fillRect(pxS - 0.2, pyS - 0.2, tileDraw + 0.4, tileDraw + 0.4);
            ctx.strokeStyle = '#4c341a';
            ctx.lineWidth = Math.max(0.7, s * 0.07);
            ctx.strokeRect(pxS, pyS, tileDraw, tileDraw);
            // Subtle hand-drawn timber deck planks
            ctx.strokeStyle = 'rgba(66, 44, 20, 0.36)';
            ctx.lineWidth = 0.7;
            ctx.beginPath();
            ctx.moveTo(pxS + tileDraw * 0.33, pyS); ctx.lineTo(pxS + tileDraw * 0.33, pyS + tileDraw);
            ctx.moveTo(pxS + tileDraw * 0.67, pyS); ctx.lineTo(pxS + tileDraw * 0.67, pyS + tileDraw);
            ctx.stroke();
          }
          ctx.restore();
        }
        if (townFences.length > 0) {
          ctx.save();
          // Continuous connected wooden palisade rails + round vertical timber posts (ZERO disconnected polka-dot squares!)
          var fenceSet = new Set();
          for (var tfs = 0; tfs < townFences.length; tfs += 2) {
            fenceSet.add(townFences[tfs] + ',' + townFences[tfs + 1]);
          }
          ctx.lineCap = 'round';
          ctx.lineJoin = 'round';
          var railW = Math.max(2.4, tileDraw * 0.46);
          var trace8WayPath = function (pts, set, offX, offY) {
            ctx.beginPath();
            for (var pi = 0; pi < pts.length; pi += 2) {
              var ptx = pts[pi], pty = pts[pi + 1];
              var pcx = (ptx + 0.5 - cam.x) * s + viewW * 0.5 + offX;
              var pcy = (pty + 0.5 - cam.y) * s + viewH * 0.5 + offY;
              var hasE = set.has((ptx + stride) + ',' + pty);
              var hasS = set.has(ptx + ',' + (pty + stride));
              var hasW = set.has((ptx - stride) + ',' + pty);
              var hasN = set.has(ptx + ',' + (pty - stride));
              var linked = false;
              if (hasE) { ctx.moveTo(pcx, pcy); ctx.lineTo(pcx + tileDraw, pcy); linked = true; }
              if (hasS) { ctx.moveTo(pcx, pcy); ctx.lineTo(pcx, pcy + tileDraw); linked = true; }
              if (set.has((ptx + stride) + ',' + (pty + stride)) && !hasE && !hasS) {
                ctx.moveTo(pcx, pcy); ctx.lineTo(pcx + tileDraw, pcy + tileDraw); linked = true;
              }
              if (set.has((ptx - stride) + ',' + (pty + stride)) && !hasW && !hasS) {
                ctx.moveTo(pcx, pcy); ctx.lineTo(pcx - tileDraw, pcy + tileDraw); linked = true;
              }
              if (!linked && !hasW && !hasN && !set.has((ptx - stride) + ',' + (pty - stride)) && !set.has((ptx + stride) + ',' + (pty - stride))) {
                ctx.moveTo(pcx, pcy); ctx.lineTo(pcx + 0.1, pcy);
              }
            }
          };
          // 1. Soft cast shadow beneath continuous 8-way palisade
          trace8WayPath(townFences, fenceSet, s * 0.08, s * 0.10);
          ctx.strokeStyle = 'rgba(24, 18, 10, 0.28)';
          ctx.lineWidth = railW + 1.2;
          ctx.stroke();
          // 2. Dark timber outline + warm weathered palisade rail body
          trace8WayPath(townFences, fenceSet, 0, 0);
          ctx.strokeStyle = '#3d2713';
          ctx.lineWidth = railW + Math.max(1.2, s * 0.14);
          ctx.stroke();
          ctx.strokeStyle = '#9c7345';
          ctx.lineWidth = railW;
          ctx.stroke();
          ctx.strokeStyle = 'rgba(218, 184, 134, 0.42)';
          ctx.lineWidth = Math.max(0.8, railW * 0.28);
          ctx.stroke();
          // 3. Round timber palisade posts seated smoothly onto the continuous rail
          var postR = Math.max(1.8, tileDraw * 0.28);
          ctx.fillStyle = '#73502b';
          ctx.strokeStyle = '#36210f';
          ctx.lineWidth = Math.max(0.7, s * 0.07);
          for (var tf2 = 0; tf2 < townFences.length; tf2 += 2) {
            var fcx2 = (townFences[tf2] + 0.5 - cam.x) * s + viewW * 0.5;
            var fcy2 = (townFences[tf2 + 1] + 0.5 - cam.y) * s + viewH * 0.5;
            ctx.beginPath();
            ctx.arc(fcx2, fcy2, postR, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
          }
          ctx.restore();
        }
        if (townWalls.length > 0) {
          ctx.save();
          var wallSet = new Set();
          for (var tws = 0; tws < townWalls.length; tws += 2) wallSet.add(townWalls[tws] + ',' + townWalls[tws + 1]);
          ctx.lineCap = 'round';
          ctx.lineJoin = 'round';
          var wallW = tileDraw * 0.84;
          var traceWallPath = function (offX, offY) {
            ctx.beginPath();
            for (var wi = 0; wi < townWalls.length; wi += 2) {
              var wtx = townWalls[wi], wty = townWalls[wi + 1];
              var wcx = (wtx + 0.5 - cam.x) * s + viewW * 0.5 + offX;
              var wcy = (wty + 0.5 - cam.y) * s + viewH * 0.5 + offY;
              var hasE = wallSet.has((wtx + stride) + ',' + wty);
              var hasS = wallSet.has(wtx + ',' + (wty + stride));
              var hasW = wallSet.has((wtx - stride) + ',' + wty);
              var hasN = wallSet.has(wtx + ',' + (wty - stride));
              var linked = false;
              if (hasE) { ctx.moveTo(wcx, wcy); ctx.lineTo(wcx + tileDraw, wcy); linked = true; }
              if (hasS) { ctx.moveTo(wcx, wcy); ctx.lineTo(wcx, wcy + tileDraw); linked = true; }
              // Connect 45-deg diagonal chamfers smoothly (eliminates Lego stair-step curved walls!)
              if (wallSet.has((wtx + stride) + ',' + (wty + stride)) && !hasE && !hasS) {
                ctx.moveTo(wcx, wcy); ctx.lineTo(wcx + tileDraw, wcy + tileDraw); linked = true;
              }
              if (wallSet.has((wtx - stride) + ',' + (wty + stride)) && !hasW && !hasS) {
                ctx.moveTo(wcx, wcy); ctx.lineTo(wcx - tileDraw, wcy + tileDraw); linked = true;
              }
              if (!linked && !hasW && !hasN && !wallSet.has((wtx - stride) + ',' + (wty - stride)) && !wallSet.has((wtx + stride) + ',' + (wty - stride))) {
                ctx.moveTo(wcx, wcy); ctx.lineTo(wcx + 0.1, wcy);
              }
            }
          };
          // 1. Soft cast shadow
          traceWallPath(s * 0.14, s * 0.16);
          ctx.strokeStyle = 'rgba(26, 22, 18, 0.30)';
          ctx.lineWidth = wallW + Math.max(2.0, s * 0.22);
          ctx.stroke();
          // 2. Dark hand-inked masonry perimeter outline
          traceWallPath(0, 0);
          ctx.strokeStyle = '#3d362d';
          ctx.lineWidth = wallW + Math.max(1.8, s * 0.18);
          ctx.stroke();
          // 3. Continuous limestone rampart fill
          ctx.strokeStyle = '#8e8679';
          ctx.lineWidth = wallW;
          ctx.stroke();
          // 4. Sunlit NW limestone parapet ridge
          traceWallPath(-s * 0.08, -s * 0.10);
          ctx.strokeStyle = 'rgba(236, 226, 206, 0.38)';
          ctx.lineWidth = Math.max(1.2, wallW * 0.30);
          ctx.stroke();
          ctx.restore();
        }
        if (townRoofs.length > 0) {
          ctx.save();
          ctx.imageSmoothingEnabled = true;
          var rRed = shared.tiles.roof_red, rSlate = shared.tiles.roof_slate;
          for (var rfi = 0; rfi < townRoofs.length; rfi += 3) {
            var rtx = townRoofs[rfi], rty = townRoofs[rfi + 1], rb = townRoofs[rfi + 2];
            var rfx = (rtx - cam.x) * s + viewW * 0.5;
            var rfy = (rty - cam.y) * s + viewH * 0.5;
            if (!drawHandInkedBuilding(ctx, rtx, rty, rb, rfx, rfy, tileDraw)) {
              ctx.fillStyle = 'rgba(24, 18, 12, 0.30)';
              ctx.fillRect(rfx + s * 0.12, rfy + s * 0.14, tileDraw, tileDraw);
              var rImg = (rb === BLD_ROOF_SLATE) ? rSlate : rRed;
              if (rImg) ctx.drawImage(rImg, rfx, rfy, tileDraw, tileDraw);
              else {
                ctx.fillStyle = rb === BLD_ROOF_SLATE ? '#6f828e' : '#b45e3c';
                ctx.fillRect(rfx, rfy, tileDraw, tileDraw);
              }
            }
          }
          ctx.restore();
        }
        drawHarborLandmarksAndShips(ctx, cam, viewW, viewH);

        // M6. Real Hand-Painted Multi-Tile Alpine Peaks & Watercolor Tree Sea Canopies ALL THE WAY DOWN TO s=3.5px! (ZERO dark-green Minecraft squares!)
        if (shared.peakSprites.length > 0) {
          var midRocks = queryRocksInRect(btx0 - 6, bty0 - 6, btx1 + 6, bty1 + 6);
          if (midRocks.length > 0) {
            ctx.save();
            ctx.imageSmoothingEnabled = true;
            for (var mri = 0; mri < midRocks.length; mri++) {
              var mrk = midRocks[mri];
              if (!mrk.isPeak) continue;
              if (s < 5.5 && mrk.tier < 3) continue;
              var mpkImg = shared.peakSprites[mrk.spIdx] || shared.peakSprites[0];
              if (!mpkImg) continue;
              var mrx = (mrk.tx - cam.x) * s + viewW * 0.5;
              var mry = (mrk.ty - cam.y) * s + viewH * 0.5;
              var mrSz = (mrk.size_m / TILE_M) * s;
              if (mrx < -mrSz || mrx > viewW + mrSz || mry < -mrSz || mry > viewH + mrSz) continue;
              ctx.drawImage(mpkImg, mrx - mrSz * 0.5, mry - mrSz * 0.5, mrSz, mrSz);
            }
            ctx.restore();
          }
        }
        if (shared.treeSprites.length > 0) {
          var midTrees = queryTreesInRect(btx0 - 2, bty0 - 2, btx1 + 2, bty1 + 2);
          if (midTrees.length > 0) {
            var treeStep = midTrees.length > 1200 ? Math.ceil(midTrees.length / 900) : (s < 8 ? 2 : 1);
            var crownBoost = treeStep > 1 ? 1.48 : 1.15;
            ctx.save();
            ctx.imageSmoothingEnabled = true;
            // Soft ground shadow pass
            ctx.fillStyle = 'rgba(20, 34, 16, 0.22)';
            ctx.beginPath();
            for (var mti1 = 0; mti1 < midTrees.length; mti1 += treeStep) {
              var mtr1 = midTrees[mti1];
              var mtx1 = (mtr1.tx - cam.x) * s + viewW * 0.5 + s * 0.14;
              var mty1 = (mtr1.ty - cam.y) * s + viewH * 0.5 + s * 0.16;
              var mtrR = (mtr1.crown_m * 0.42 * crownBoost / TILE_M) * s;
              if (mtx1 < -mtrR || mtx1 > viewW + mtrR || mty1 < -mtrR || mty1 > viewH + mtrR) continue;
              ctx.moveTo(mtx1 + mtrR, mty1);
              ctx.arc(mtx1, mty1, mtrR, 0, Math.PI * 2);
            }
            ctx.fill();
            // Crisp hand-painted watercolor tree canopies
            for (var mti2 = 0; mti2 < midTrees.length; mti2 += treeStep) {
              var mtr2 = midTrees[mti2];
              var mtImg = shared.treeSprites[mtr2.spIdx] || shared.treeSprites[0];
              if (!mtImg) continue;
              var mtx2 = (mtr2.tx - cam.x) * s + viewW * 0.5;
              var mty2 = (mtr2.ty - cam.y) * s + viewH * 0.5;
              var mtSz = (mtr2.crown_m * crownBoost / TILE_M) * s;
              if (mtx2 < -mtSz || mtx2 > viewW + mtSz || mty2 < -mtSz || mty2 > viewH + mtSz) continue;
              ctx.drawImage(mtImg, mtx2 - mtSz * 0.5, mty2 - mtSz * 0.5, mtSz, mtSz);
            }
            ctx.restore();
          }
        }
        ctx.restore();
      }

      var playerUnderCanopy = false;
      var pp = w2s(liveState.x, liveState.y);

      if (isMicro) {
        ctx.save();
        ctx.imageSmoothingEnabled = true;
        if (microAlpha < 1) ctx.globalAlpha = microAlpha;
        var mMin = s2w(0, 0), mMax = s2w(viewW, viewH);
        var tx0 = Math.max(0, Math.floor(mMin[0]) - 1), ty0 = Math.max(0, Math.floor(mMin[1]) - 1);
        var tx1 = Math.min(shared.worldTiles - 1, Math.ceil(mMax[0]) + 1), ty1 = Math.min(shared.worldTiles - 1, Math.ceil(mMax[1]) + 1);
        if ((tx1 - tx0 + 1) * (ty1 - ty0 + 1) <= 4500) {
          // Check if viewport is covered by one of our 5 high-res hand-painted town bare-ground watercolor insets!
          var coveredByInset = false;
          var insList = shared.townGroundInsets || [];
          for (var ici = 0; ici < insList.length; ici++) {
            var ic = insList[ici];
            if (ic && ic.img && cam.x >= ic.x0 + 4 && cam.x <= ic.x0 + ic.w - 4 && cam.y >= ic.y0 + 4 && cam.y <= ic.y0 + ic.h - 4) {
              coveredByInset = true;
              break;
            }
          }

          // Uses 16×16 pre-baked terrain/road/river/wall/fence chunks (100% opaque at s>=24 so roads & city walls NEVER fade out!)
          drawMicroTerrainChunks2D(ctx, effCam, viewW, viewH, tx0, ty0, tx1, ty1, 1);
          // Pass 2a: Dynamic Real-Tread Footpaths & Cart Ruts (ZERO pre-baked static wild dirt roads!)
          drawDynamicTreadTraces(ctx, effCam, viewW, viewH, tx0, ty0, tx1, ty1);

          // Pass 3a: Approach A — 3-Tier Stacked Hand-Painted Mountain Peaks & Mossy Foothill Boulders (ZERO 5m square cliff staircases!)
          drawnProps = [];
          var visRocks = (shared.peakSprites.length > 0 && shared.boulderSprites.length > 0)
            ? queryRocksInRect(tx0 - 7.5, ty0 - 7.5, tx1 + 7.5, ty1 + 7.5)
            : [];
          if (visRocks.length > 0) {
            // 1. Soft rocky talus ground cushion strictly tucked underneath placed peak sprites (ZERO exposed polka-dot circles on grass, ZERO green pinholes between peaks!)
            ctx.save();
            ctx.beginPath();
            var hasRockBed = false;
            for (var pbi = 0; pbi < visRocks.length; pbi++) {
              var prk = visRocks[pbi];
              if (!prk.isPeak) continue;
              var pbx = (prk.tx - cam.x) * s + viewW * 0.5;
              var pby = (prk.ty - cam.y) * s + viewH * 0.5;
              var pbSz = (prk.size_m / TILE_M) * s;
              if (pbx < -pbSz * 0.65 || pbx > viewW + pbSz * 0.65 || pby < -pbSz * 0.65 || pby > viewH + pbSz * 0.65) continue;
              var rxBed = pbSz * 0.36, ryBed = pbSz * 0.22;
              ctx.moveTo(pbx + rxBed, pby + pbSz * 0.15);
              ctx.ellipse(pbx, pby + pbSz * 0.15, rxBed, ryBed, prk.sway * 0.5, 0, Math.PI * 2);
              hasRockBed = true;
            }
            if (hasRockBed) {
              ctx.clip();
              var strataImgA = shared.tiles.mountain_strata || shared.tiles.cliff;
              var patA = getCachedPattern(ctx, strataImgA);
              if (patA && patA.setTransform && typeof DOMMatrix !== 'undefined') {
                var scA = (s * 2.0) / (strataImgA.naturalWidth || 320);
                patA.setTransform(new DOMMatrix().translate(viewW * 0.5 - cam.x * s, viewH * 0.5 - cam.y * s).scale(scA, scA));
              }
              ctx.fillStyle = patA || '#9c9382';
              ctx.fillRect(0, 0, viewW, viewH);
              ctx.fillStyle = 'rgba(54, 58, 66, 0.22)';
              ctx.fillRect(0, 0, viewW, viewH);
            }
            ctx.restore();

            // 2. Y-sorted hand-painted NW-lit Alpine Peaks (34–58m), Foothill Crags (15–26m) & Clickable Mossy Boulders (2.5–4.3m)!
            for (var vri = 0; vri < visRocks.length; vri++) {
              var rk = visRocks[vri];
              var rkImg = rk.isPeak
                ? (shared.peakSprites[rk.spIdx] || shared.peakSprites[0])
                : (shared.boulderSprites[rk.spIdx] || shared.boulderSprites[0]);
              if (!rkImg) continue;
              var rxS = (rk.tx - cam.x) * s + viewW * 0.5;
              var ryS = (rk.ty - cam.y) * s + viewH * 0.5;
              var rkSz = (rk.size_m / TILE_M) * s;
              if (rxS < -rkSz * 0.65 || rxS > viewW + rkSz * 0.65 || ryS < -rkSz * 0.65 || ryS > viewH + rkSz * 0.65) continue;
              var isHovRk = (!rk.isPeak && hoverPropId === rk.id);

              ctx.save();
              ctx.translate(rxS, ryS);
              ctx.rotate(rk.sway);
              // Soft directional SE cast shadow grounding every peak & boulder onto the landscape
              ctx.fillStyle = rk.isPeak ? 'rgba(22, 28, 40, 0.24)' : 'rgba(20, 24, 20, 0.26)';
              ctx.beginPath();
              ctx.ellipse(rkSz * 0.08, rkSz * 0.16, rkSz * 0.39, rkSz * 0.24, 0.14, 0, Math.PI * 2);
              ctx.fill();
              if (isHovRk) {
                ctx.shadowColor = 'rgba(255, 228, 156, 0.85)';
                ctx.shadowBlur = 9;
              }
              ctx.drawImage(rkImg, -rkSz * 0.5, -rkSz * 0.5, rkSz, rkSz);
              ctx.restore();

              if (!rk.isPeak && s >= 38) {
                drawnProps.push({
                  prop: rk,
                  sx: rxS,
                  sy: ryS,
                  hitR: Math.max(14, rkSz * 0.38),
                });
                if (isHovRk && rk.label) {
                  ctx.save();
                  ctx.font = '600 11px "Noto Sans TC", sans-serif';
                  ctx.textAlign = 'center';
                  var rtw = ctx.measureText(rk.label).width + 12;
                  var rly0 = ryS - rkSz * 0.44 - 16;
                  ctx.fillStyle = 'rgba(24, 20, 15, 0.88)';
                  ctx.strokeStyle = 'rgba(240, 196, 118, 0.84)';
                  ctx.lineWidth = 1;
                  ctx.beginPath();
                  ctx.roundRect(rxS - rtw * 0.5, rly0, rtw, 19, 9);
                  ctx.fill(); ctx.stroke();
                  ctx.fillStyle = '#f8eed9';
                  ctx.fillText(rk.label, rxS, rly0 + 13);
                  ctx.restore();
                }
              }
            }
          }

          // Pass 3b: Procedural Tree Sea Ground Shadows & Trunks (ground-layer base; actual canopies render OVER player in Pass 4b!)
          var visTrees = (shared.treeSprites.length > 0) ? queryTreesInRect(tx0 - 1.5, ty0 - 1.5, tx1 + 1.5, ty1 + 1.5) : [];
          if (visTrees.length > 0) {
            // 1. Unified soft circular SE woodland canopy cast shadow onto grass (pure circles -> ZERO 90° square corners!)
            ctx.save();
            ctx.beginPath();
            for (var ts1 = 0; ts1 < visTrees.length; ts1++) {
              var tr1 = visTrees[ts1];
              var tsx = (tr1.tx - cam.x) * s + viewW * 0.5 + s * 0.10;
              var tsy = (tr1.ty - cam.y) * s + viewH * 0.5 + s * 0.12;
              var tsr = (tr1.crown_m * 0.42 / TILE_M) * s;
              ctx.moveTo(tsx + tsr, tsy);
              ctx.arc(tsx, tsy, tsr, 0, Math.PI * 2);
            }
            ctx.fillStyle = 'rgba(18, 32, 16, 0.24)';
            ctx.fill();
            ctx.restore();
            // 2. Soft mossy woodland under-bed strictly tucked beneath actual remaining tree clusters (never paints flat opaque green over open trodden trails!)
            ctx.save();
            ctx.beginPath();
            for (var tm1 = 0; tm1 < visTrees.length; tm1++) {
              var trM = visTrees[tm1];
              var tmx = (trM.tx - cam.x) * s + viewW * 0.5;
              var tmy = (trM.ty - cam.y) * s + viewH * 0.5;
              var tmr = (trM.crown_m * 0.41 / TILE_M) * s;
              ctx.moveTo(tmx + tmr, tmy);
              ctx.arc(tmx, tmy, tmr, 0, Math.PI * 2);
            }
            ctx.fillStyle = 'rgba(34, 56, 22, 0.38)';
            ctx.fill();
            ctx.restore();
            // 3. Real ground-level tree trunks (visible through faded canopy when walking underneath!)
            if (s >= 42) {
              ctx.save();
              ctx.fillStyle = '#5a3d24';
              ctx.strokeStyle = '#2d1c0e';
              ctx.lineWidth = Math.max(0.8, s * 0.01);
              for (var tt1 = 0; tt1 < visTrees.length; tt1++) {
                var trT = visTrees[tt1];
                if (!trT.collide_m || trT.collide_m <= 0) continue;
                var ttxS = (trT.tx - cam.x) * s + viewW * 0.5;
                var ttyS = (trT.ty - cam.y) * s + viewH * 0.5;
                var trR = Math.max(2.5, (trT.collide_m / TILE_M) * s);
                ctx.beginPath();
                ctx.arc(ttxS, ttyS, trR, 0, Math.PI * 2);
                ctx.fill(); ctx.stroke();
              }
              ctx.restore();
            }
          }

          // Pass 3c: Persistent World Props Layer (roadside stone pillars, town steles, milestones — Y-sorted with real physical scale, circular collision & click inspection!)
          if (s >= 28 && shared.propBuckets.size > 0) {
            var visProps = queryPropsInRect(tx0 - 1.5, ty0 - 1.5, tx1 + 1.5, ty1 + 1.5);
            for (var vpi = 0; vpi < visProps.length; vpi++) {
              var prp = visProps[vpi];
              var isTownStele = prp.id && prp.id.indexOf(':plaza:stele') >= 0;
              var steleRec = isTownStele && shared.handAtlas && shared.handAtlas.meta ? shared.handAtlas.meta.wgh_lm_founding_stele : null;
              var steleSheet = steleRec ? resolveAtlasSheetImg(steleRec) : null;
              var spP = resolvePropSprite(prp);
              if (!steleSheet && !spP) continue;
              var lp = w2s(prp.tx, prp.ty);
              var pSize = Math.max(18, (prp.size_m / TILE_M) * s * (steleSheet ? 1.48 : 1.0));
              if (lp[0] < -pSize || lp[0] > viewW + pSize || lp[1] < -pSize || lp[1] > viewH + pSize) continue;
              var isHov = (hoverPropId === prp.id);
              var distP = Math.hypot(liveState.x - prp.tx, liveState.y - prp.ty);
              var isNearProp = distP <= ((prp.collide_m || 0.6) + 2.6) / TILE_M;

              ctx.save();
              ctx.fillStyle = 'rgba(20, 22, 18, 0.24)';
              ctx.beginPath();
              ctx.ellipse(lp[0] + pSize * 0.06, lp[1] + pSize * 0.10, pSize * 0.41, pSize * 0.32, 0, 0, Math.PI * 2);
              ctx.fill();
              if (isHov) {
                ctx.shadowColor = 'rgba(255, 226, 152, 0.85)';
                ctx.shadowBlur = 10;
              }
              if (steleSheet && steleRec) {
                ctx.drawImage(steleSheet, steleRec.x, steleRec.y, steleRec.w, steleRec.h, lp[0] - pSize * 0.5, lp[1] - pSize * 0.5, pSize, pSize);
              } else {
                ctx.drawImage(spP, lp[0] - pSize * 0.5, lp[1] - pSize * 0.5, pSize, pSize);
              }
              ctx.restore();

              drawnProps.push({
                prop: prp,
                sx: lp[0],
                sy: lp[1],
                hitR: Math.max(18, pSize * 0.44),
              });

              if ((isHov || (isNearProp && s >= 78)) && prp.label) {
                ctx.save();
                ctx.font = '600 11px "Noto Sans TC", sans-serif';
                ctx.textAlign = 'center';
                var ltxt = prp.label;
                var ltw = ctx.measureText(ltxt).width + 12;
                var ly0 = lp[1] - pSize * 0.54 - 16;
                ctx.fillStyle = isHov ? 'rgba(24, 20, 15, 0.90)' : 'rgba(24, 20, 15, 0.72)';
                ctx.strokeStyle = isHov ? 'rgba(240, 196, 118, 0.85)' : 'rgba(232, 198, 144, 0.45)';
                ctx.lineWidth = 1;
                ctx.beginPath();
                ctx.roundRect(lp[0] - ltw * 0.5, ly0, ltw, 19, 9);
                ctx.fill(); ctx.stroke();
                ctx.fillStyle = '#f8eed9';
                ctx.fillText(ltxt, lp[0], ly0 + 13);
                ctx.restore();
              }
            }
          }

          // Pass 4: Standalone 1-tile (5m×5m) Houses & Shops (ground-level flagstone step drawn strictly UNDER roof eaves!)
          var pendingNameplates2D = [];
          for (var hy = ty0; hy <= ty1; hy++) {
            var hsy = (hy - cam.y) * s + viewH * 0.5;
            for (var hx = tx0; hx <= tx1; hx++) {
              var ht = sampleTileFull(hx, hy);
              if (ht.bld !== BLD_NONE) {
                var hsx = (hx - cam.x) * s + viewW * 0.5;
                var bGeom2 = computeBuildingGeom(hx, hy, ht.bld, hsx, hsy, s, ht.door);
                var bound = null, permLabel = null, isAct = false, isHov2d = false;
                if (ht.door !== DOOR_NONE && s >= 28) {
                  bound = liveState.sceneDoorsByKey.get(hx + ',' + hy) || null;
                  permLabel = findTownPermanentLabel(hx, hy);
                  isAct = !!(liveState.activeDoor && liveState.activeDoor.tx === hx && liveState.activeDoor.ty === hy);
                  isHov2d = (hoverHouseKey === (hx + ',' + hy));
                  var doorW2 = Math.max(12, s * 0.34), doorH2 = doorW2 * 0.44;
                  var dPos2 = doorThresholdPos(bGeom2, ht.door, doorH2);
                  ctx.save();
                  ctx.translate(dPos2[0], dPos2[1]);
                  ctx.rotate(doorRotationForSide(ht.door));
                  if (isAct || isHov2d) {
                    var glowR2 = doorW2 * 0.95;
                    var gg2 = ctx.createRadialGradient(0, 0, glowR2 * 0.08, 0, 0, glowR2);
                    gg2.addColorStop(0, 'rgba(255, 214, 128, 0.52)');
                    gg2.addColorStop(1, 'rgba(255, 180, 72, 0)');
                    ctx.fillStyle = gg2;
                    ctx.beginPath(); ctx.arc(0, 0, glowR2, 0, Math.PI * 2); ctx.fill();
                  }
                  ctx.globalAlpha = (isAct || isHov2d) ? 0.96 : 0.72;
                  ctx.drawImage(getFallbackDoorCanvas(!!(isAct || isHov2d)), -doorW2 * 0.5, -doorH2 * 0.5, doorW2, doorH2);
                  ctx.restore();
                }
                if (ht.bld !== BLD_TOWER && !drawHandInkedBuilding(ctx, hx, hy, ht.bld, hsx, hsy, s, bGeom2)) {
                  var roofImg = ht.bld === BLD_ROOF_SLATE ? shared.tiles.roof_slate : shared.tiles.roof_red;
                  var padH = s * 0.03;
                  var rwH = s - padH * 2;
                  ctx.save();
                  ctx.fillStyle = 'rgba(20, 16, 12, 0.30)';
                  ctx.beginPath();
                  ctx.roundRect(hsx + padH + s * 0.05, hsy + padH + s * 0.06, rwH, rwH, Math.max(2, s * 0.04));
                  ctx.fill();
                  ctx.beginPath();
                  ctx.roundRect(hsx + padH, hsy + padH, rwH, rwH, Math.max(2, s * 0.03));
                  ctx.clip();
                  var trim = Math.round((roofImg.naturalWidth || 160) * 0.05);
                  var sw = (roofImg.naturalWidth || 160) - trim * 2;
                  var sh = (roofImg.naturalHeight || 160) - trim * 2;
                  ctx.drawImage(roofImg, trim, trim, sw, sh, hsx + padH, hsy + padH, rwH, rwH);
                  ctx.restore();
                }
                if (ht.door !== DOOR_NONE && s >= 28) {
                  var showName = (bound && bound.label) || permLabel;
                  var isLm2d = !!permLabel;
                  var near2d = !isAtlas && Math.hypot(liveState.x - (hx + 0.5), liveState.y - (hy + 0.5)) <= 2.4;
                  if (showName && (isAct || isHov2d || (isLm2d && s >= 42) || (!isLm2d && near2d && s >= 58))) {
                    var dpAnc2 = doorplateAnchorForTile(hsx, hsy, s, ht.door, bGeom2, hx, hy, showName.length);
                    pendingNameplates2D.push({
                      text: showName,
                      x: dpAnc2.x,
                      y: dpAnc2.y,
                      align: dpAnc2.align,
                      clampX: dpAnc2.clampX,
                      isLandmark: isLm2d,
                      isActive: !!(isAct || isHov2d),
                    });
                  }
                }
              }
            }
          }
          drawHarborLandmarksAndShips(ctx, cam, viewW, viewH);
          resolveNameplateCollisions(ctx, pendingNameplates2D);
          for (var np2i = 0; np2i < pendingNameplates2D.length; np2i++) {
            var np2d = pendingNameplates2D[np2i];
            drawCartographicNameplate(ctx, np2d.text, np2d.x, np2d.y, np2d.isLandmark, np2d.isActive, np2d.align, np2d.clampX);
          }

          // Ground-level live NPCs & Player (drawn BEFORE overhead tree canopies so characters naturally walk under foliage!)
          if (!isAtlas) {
            liveState.scenePeople.forEach(function (npc) {
              if (npc.alpha <= 0.015) return;
              if (Math.hypot(npc.x - liveState.x, npc.y - liveState.y) > NPC_SIGHT_OUTER_TILES) return;
              var np = w2s(npc.x, npc.y);
              if (np[0] < -30 || np[0] > viewW + 30 || np[1] < -30 || np[1] > viewH + 30) return;
              drawHumanoidCircle(np[0], np[1], s, npc.glyph, false, npc.angle || 0, npc.isMoving ? (npc.walkPhase || 0) : 0, npc.alpha);
            });
            drawHumanoidCircle(pp[0], pp[1], s, liveState.playerChar, true, liveState.angle, liveState.walkPhase, 1);
          }

          // Pass 4b: Overhead Procedural Tree Canopy Objects (Y-sorted, auto-translucent when player steps beneath + trunk click inspect!)
          if (visTrees.length > 0 && shared.treeSprites.length > 0) {
            var sprites = shared.treeSprites;
            for (var ti2 = 0; ti2 < visTrees.length; ti2++) {
              var tr = visTrees[ti2];
              var spImg = sprites[tr.spIdx] || sprites[0];
              var txS = (tr.tx - cam.x) * s + viewW * 0.5;
              var tyS = (tr.ty - cam.y) * s + viewH * 0.5;
              var scC = (tr.crown_m / TILE_M) * s;
              if (txS < -scC || txS > viewW + scC || tyS < -scC || tyS > viewH + scC) continue;
              var distPl = Math.hypot(liveState.x - tr.tx, liveState.y - tr.ty);
              var underThis = distPl < (tr.crown_m * 0.50 / TILE_M);
              if (underThis) playerUnderCanopy = true;
              var isHovTree = (hoverPropId === tr.id);

              ctx.save();
              ctx.translate(txS, tyS);
              ctx.rotate(tr.sway);
              if (underThis) ctx.globalAlpha = 0.38;
              else if (isHovTree) {
                ctx.shadowColor = 'rgba(255, 232, 166, 0.72)';
                ctx.shadowBlur = 8;
              }
              ctx.fillStyle = 'rgba(14, 24, 12, 0.20)';
              ctx.beginPath();
              ctx.ellipse(scC * 0.08, scC * 0.10, scC * 0.38, scC * 0.34, 0, 0, Math.PI * 2);
              ctx.fill();
              ctx.drawImage(spImg, -scC * 0.5, -scC * 0.5, scC, scC);
              ctx.restore();

              // Register trunk core for click-to-inspect (compact hit radius so clicking outer canopy still walks smoothly!)
              if (s >= 42) {
                drawnProps.push({
                  prop: tr,
                  sx: txS,
                  sy: tyS,
                  hitR: Math.max(11, s * 0.16),
                });
              }
              if (isHovTree && tr.label) {
                ctx.save();
                ctx.font = '600 11px "Noto Sans TC", sans-serif';
                ctx.textAlign = 'center';
                var ttw = ctx.measureText(tr.label).width + 12;
                var tly0 = tyS - scC * 0.32 - 18;
                ctx.fillStyle = 'rgba(24, 20, 15, 0.88)';
                ctx.strokeStyle = 'rgba(240, 196, 118, 0.82)';
                ctx.lineWidth = 1;
                ctx.beginPath();
                ctx.roundRect(txS - ttw * 0.5, tly0, ttw, 19, 9);
                ctx.fill(); ctx.stroke();
                ctx.fillStyle = '#f8eed9';
                ctx.fillText(tr.label, txS, tly0 + 13);
                ctx.restore();
              }
            }
          }

          // Real outdoor exit street signposts (drawn ABOVE canopies so signposts are never buried by trees!)
          drawnExitPills = [];
          if (s >= 44 && !isAtlas && !liveState.transit) {
            ctx.save();
            ctx.font = '600 11.5px "Noto Sans TC", sans-serif';
            ctx.textAlign = 'center';
            var minY = 68, maxY = Math.max(minY + 10, viewH - 116);
            var pills = [];
            liveState.sceneExits.forEach(function (ex) {
              var ep = w2s(ex.tx, ex.ty);
              var txt = (ex.dir ? ex.dir + '・' : '') + ex.label + (ex.isFar ? ' ↗' : '');
              var tw = ctx.measureText(txt).width + 14;
              var padX = tw * 0.5 + 10;
              var cxp = Math.max(padX, Math.min(viewW - padX, ep[0]));
              var cyp = Math.max(minY, Math.min(maxY, ep[1]));
              var isClamped = (cxp !== ep[0] || cyp !== ep[1]);
              pills.push({ cx: cxp, cy: cyp, tw: tw, txt: txt, isClamped: isClamped, isFar: !!ex.isFar, ex: ex });
            });
            for (var piA = 0; piA < pills.length; piA++) {
              for (var piB = 0; piB < piA; piB++) {
                var a = pills[piB], b = pills[piA];
                if (Math.abs(a.cx - b.cx) < (a.tw + b.tw) * 0.5 + 8 && Math.abs(a.cy - b.cy) < 27) {
                  var nextUp = b.cy - 28;
                  var nextDown = b.cy + 28;
                  b.cy = (nextUp >= minY) ? nextUp : Math.min(maxY, nextDown);
                }
              }
            }
            pills.forEach(function (pl) {
              ctx.fillStyle = pl.isFar
                ? 'rgba(24, 28, 34, 0.74)'
                : (pl.isClamped ? 'rgba(28, 22, 16, 0.78)' : 'rgba(28, 22, 16, 0.90)');
              ctx.strokeStyle = pl.isFar
                ? 'rgba(176, 196, 214, 0.62)'
                : 'rgba(232, 188, 120, 0.75)';
              ctx.lineWidth = 1.2;
              ctx.beginPath();
              ctx.roundRect(pl.cx - pl.tw * 0.5, pl.cy - 11, pl.tw, 22, 11);
              ctx.fill(); ctx.stroke();
              ctx.fillStyle = pl.isFar ? '#dce8f4' : '#f8ecd4';
              ctx.fillText(pl.txt, pl.cx, pl.cy + 4);
              drawnExitPills.push({
                x0: pl.cx - pl.tw * 0.5, y0: pl.cy - 11,
                x1: pl.cx + pl.tw * 0.5, y1: pl.cy + 11,
                ex: pl.ex,
              });
            });
            ctx.restore();
          }
        }
        ctx.restore();
      }

      if (s < 11) {
        ctx.save();
        ctx.textAlign = 'left';
        ctx.textBaseline = 'middle';
        var drawn = [];
        shared.world.towns.forEach(function (town) {
          if (!town.major && s < 0.25) return;
          var tp = w2s(town.tile[0], town.tile[1]);
          if (tp[0] < -80 || tp[0] > viewW + 80 || tp[1] < -30 || tp[1] > viewH + 30) return;
          if (!town.major && drawn.some(function (q) { return Math.hypot(q[0] - tp[0], q[1] - tp[1]) < 42; })) return;
          drawn.push(tp);
          if (town.major && s >= 2.2) {
            // Clean floating parchment badge above the north wall so town name NEVER collides with dark rooftops!
            var ly = tp[1] - Math.min(viewH * 0.25, 19 * s + 14);
            ctx.font = '700 12.5px "Noto Sans TC", serif';
            var lw2 = ctx.measureText(town.name).width + 16;
            ctx.fillStyle = 'rgba(26, 20, 15, 0.84)';
            ctx.strokeStyle = 'rgba(235, 202, 136, 0.78)';
            ctx.lineWidth = 1.2;
            ctx.beginPath();
            ctx.roundRect(tp[0] - lw2 * 0.5, ly - 11, lw2, 22, 11);
            ctx.fill(); ctx.stroke();
            ctx.textAlign = 'center';
            ctx.fillStyle = '#fff5e2';
            ctx.fillText(town.name, tp[0], ly + 0.5);
            ctx.textAlign = 'left';
          } else {
            ctx.fillStyle = town.major ? '#8b2020' : '#5e4a34';
            ctx.beginPath(); ctx.arc(tp[0], tp[1], town.major ? 4 : 2.6, 0, Math.PI * 2); ctx.fill();
            ctx.font = (town.major ? '700 12px' : '600 10.5px') + ' "Noto Sans TC", serif';
            ctx.lineWidth = 3;
            ctx.strokeStyle = 'rgba(247, 240, 227, 0.92)';
            var lblX = tp[0] + (town.major ? 14 : 7);
            ctx.strokeText(town.name, lblX, tp[1]);
            ctx.fillStyle = '#2c1e0f';
            ctx.fillText(town.name, lblX, tp[1]);
          }
        });
        ctx.restore();
      }

      if (liveState.targetX !== null && isMicro) {
        var rp = w2s(liveState.targetX, liveState.targetY);
        ctx.save();
        var br = Math.max(5, s * 0.08);
        ctx.strokeStyle = liveState.clickRun ? 'rgba(240, 146, 62, 0.95)' : 'rgba(255, 226, 168, 0.85)';
        ctx.lineWidth = 2;
        ctx.beginPath(); ctx.arc(rp[0], rp[1], br, 0, Math.PI * 2); ctx.stroke();
        if (liveState.clickRun) {
          ctx.strokeStyle = 'rgba(255, 210, 130, 0.7)';
          ctx.lineWidth = 1.4;
          ctx.beginPath(); ctx.arc(rp[0], rp[1], br * 1.65, 0, Math.PI * 2); ctx.stroke();
        }
        ctx.restore();
      }

      // Pass 5: Real Day / Dusk / Deep-Night Atmospheric Lighting + Warm Lantern Halos!
      var isNightUi = document.body.classList.contains('sw-night') || document.body.classList.contains('night');
      var clockEl = document.getElementById('oi-weather-pill') || document.getElementById('oi-clock-text');
      var skyTxt = clockEl ? String(clockEl.textContent || '') : '';
      var isDeepNight = isNightUi || skyTxt.indexOf('深宵') >= 0 || skyTxt.indexOf('夜闌') >= 0 || skyTxt.indexOf('夜靜') >= 0 || skyTxt.indexOf('殘夜') >= 0;
      var isDusk = !isDeepNight && (skyTxt.indexOf('黃昏') >= 0 || skyTxt.indexOf('夕') >= 0 || skyTxt.indexOf('入夜') >= 0);
      var isDawn = !isDeepNight && !isDusk && (skyTxt.indexOf('拂曉') >= 0 || skyTxt.indexOf('黎明') >= 0);
      if (isDeepNight || isDusk || isDawn) {
        ctx.save();
        if (isDeepNight) {
          ctx.fillStyle = 'rgba(12, 20, 46, 0.46)';
          ctx.fillRect(0, 0, viewW, viewH);
          // Warm player lantern pool & town doorway lamplight glow
          if (isMicro && !isAtlas) {
            ctx.globalCompositeOperation = 'lighter';
            var lRad = Math.max(70, s * 1.55);
            var pg = ctx.createRadialGradient(pp[0], pp[1], 4, pp[0], pp[1], lRad);
            pg.addColorStop(0, 'rgba(255, 206, 126, 0.28)');
            pg.addColorStop(0.5, 'rgba(255, 184, 96, 0.10)');
            pg.addColorStop(1, 'rgba(255, 168, 72, 0)');
            ctx.fillStyle = pg;
            ctx.fillRect(pp[0] - lRad, pp[1] - lRad, lRad * 2, lRad * 2);
            liveState.sceneDoors.forEach(function (d) {
              var dv = DOOR_VEC[d.side];
              var dp = w2s(d.tx + 0.5 + dv[0] * 0.55, d.ty + 0.5 + dv[1] * 0.55);
              if (dp[0] < -100 || dp[0] > viewW + 100 || dp[1] < -100 || dp[1] > viewH + 100) return;
              var dr = Math.max(48, s * 0.95);
              var dg = ctx.createRadialGradient(dp[0], dp[1], 2, dp[0], dp[1], dr);
              dg.addColorStop(0, 'rgba(255, 198, 108, 0.32)');
              dg.addColorStop(1, 'rgba(255, 174, 72, 0)');
              ctx.fillStyle = dg;
              ctx.fillRect(dp[0] - dr, dp[1] - dr, dr * 2, dr * 2);
            });
          }
        } else if (isDusk) {
          ctx.fillStyle = 'rgba(182, 98, 46, 0.16)';
          ctx.fillRect(0, 0, viewW, viewH);
        } else if (isDawn) {
          ctx.fillStyle = 'rgba(84, 112, 164, 0.14)';
          ctx.fillRect(0, 0, viewW, viewH);
        }
        ctx.restore();
      }

      // Live embodied carriages & harbor barges (rendered on game views; /world_atlas draws its own observatory vehicle overlay!)
      drawnVehicles = [];
      if (!isAtlas) {
        drawLiveVehicles(ctx, cam, viewW, viewH, performance.now(), drawnVehicles);
      }

      // Live real outdoor residents: /world_atlas (isAtlas) sees entire island; main game (!isAtlas) strictly enforces 56m sight radius + wall/building occlusion + anti-ant-colony zoom fade!
      var gameCrowdZoomAlpha2 = isAtlas ? 1.0 : Math.min(1, Math.max(0, (s - 18) / 8));
      if (liveState.townCrowd && liveState.townCrowd.length > 0 && (isAtlas ? (s >= 7) : (gameCrowdZoomAlpha2 > 0.015))) {
        for (var tci2 = 0; tci2 < liveState.townCrowd.length; tci2++) {
          var tc2 = liveState.townCrowd[tci2];
          var tc2Alpha = (tc2.alpha === undefined ? 0.96 : tc2.alpha * 0.96);
          if (!isAtlas) {
            if (Math.hypot(tc2.x - liveState.x, tc2.y - liveState.y) > NPC_SIGHT_OUTER_TILES) continue;
            var tc2Sight = (typeof tc2.sightAlpha === 'number') ? tc2.sightAlpha : computePlayerSightAlpha(tc2.x, tc2.y);
            tc2Alpha *= tc2Sight * gameCrowdZoomAlpha2;
            if (tc2Alpha <= 0.015) continue;
          }
          var tcp2 = w2s(tc2.x, tc2.y);
          if (tcp2[0] < -20 || tcp2[0] > viewW + 20 || tcp2[1] < -20 || tcp2[1] > viewH + 20) continue;
          if (s >= 14) {
            drawHumanoidCircle(tcp2[0], tcp2[1], s, tc2.glyph, false, tc2.angle || 0, tc2.isMoving ? (tc2.walkPhase || 0) : 0, tc2Alpha, tc2.color);
          } else if (isAtlas) {
            var mRad2 = Math.max(2.0, s * 0.22);
            ctx.save();
            ctx.fillStyle = 'rgba(20, 14, 9, 0.34)';
            ctx.beginPath(); ctx.ellipse(tcp2[0] + 0.6, tcp2[1] + mRad2 * 0.75, mRad2 * 1.1, mRad2 * 0.65, 0, 0, Math.PI * 2); ctx.fill();
            ctx.fillStyle = tc2.color || '#6d4b3c';
            ctx.beginPath(); ctx.arc(tcp2[0], tcp2[1], mRad2, 0, Math.PI * 2); ctx.fill();
            ctx.strokeStyle = 'rgba(255, 242, 212, 0.72)'; ctx.lineWidth = 0.85; ctx.stroke();
            ctx.restore();
          }
        }
      }
      if (s >= 16) {
        drawWorkshopAtmosphere(ctx, w2s, viewW, viewH, s, performance.now());
      }

      var ridingVehicleNow = !!(liveState.transit && liveState.transit.vehicle_id && shared.liveVehicles.has(liveState.transit.vehicle_id));
      if (!isAtlas && !ridingVehicleNow) {
        if (!isMicro) {
          drawHumanoidCircle(pp[0], pp[1], s, liveState.playerChar, true, liveState.angle, liveState.walkPhase);
        } else if (playerUnderCanopy) {
          // Crisp dashed-ring silhouette (虛線圓) on top of translucent tree canopy so player NEVER loses sight under foliage!
          var rDash = Math.max(5, (PERSON_DIAM_M * 0.5 / TILE_M) * s);
          var bobD = Math.sin(liveState.walkPhase || 0) * Math.min(1.8, rDash * 0.08);
          ctx.save();
          ctx.strokeStyle = 'rgba(255, 244, 210, 0.96)';
          ctx.lineWidth = Math.max(2, rDash * 0.15);
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.arc(pp[0], pp[1] + bobD, rDash + 1.5, 0, Math.PI * 2);
          ctx.stroke();
          ctx.setLineDash([]);
          if (rDash >= 7) {
            ctx.fillStyle = 'rgba(255, 249, 232, 0.96)';
            ctx.font = '700 ' + Math.round(rDash * 1.08) + 'px "Noto Sans TC", serif';
            ctx.textAlign = 'center';
            ctx.textBaseline = 'middle';
            ctx.fillText(liveState.playerChar || '我', pp[0], pp[1] + bobD + 0.5);
          }
          ctx.restore();
        } else {
          // Crisp bright player beacon above night dim layer when standing in open air
          drawHumanoidCircle(pp[0], pp[1], s, liveState.playerChar, true, liveState.angle, liveState.walkPhase);
        }
      }

      if (onRenderOverlay) {
        ctx.save();
        onRenderOverlay(ctx, viewW, viewH, cam, {
          w2s: w2s,
          s2w: s2w,
          azToTile: azToTile,
          tileToAz: tileToAz,
          resolveNodeAnchor: resolveNodeAnchor,
    resolveVehicleAnchor: resolveVehicleAnchor,
          fullIslandTilePx: fullIslandTilePx,
        });
        ctx.restore();
      }

      // Live local terrain, transit & waiting HUD pill
      if (!isModal && !isAtlas) {
        var hudTxt = null;
        if (liveState.transit) {
          var tIcon = liveState.transit.mode === 'barge' ? '⛵ 航行中' : '🐎 搭乘中';
          var tNext = liveState.transit.next_stop_name ? (' · 下一站：' + shortName(liveState.transit.next_stop_name)) : '';
          hudTxt = tIcon + ' · ' + (liveState.transit.line_name || '班車') + tNext;
        } else if (liveState.waitingTransit) {
          var wt = liveState.waitingTransit;
          hudTxt = '⏳ 站牌候車 · ' + (wt.line_name || '班車') + '（距此 ' + (wt.stops_away || 1) + ' 站）';
        } else if (isMicro) {
          var walkDistM = Math.round(Math.hypot(liveState.x - liveState.anchorX, liveState.y - liveState.anchorY) * TILE_M);
          var under = sampleTileFull(Math.floor(liveState.x), Math.floor(liveState.y));
          if (walkDistM >= 25 || under.g === G_FOREST || liveState.targetX !== null) {
            var terrName = (under.ov & OV_ROAD_STONE) ? '石板街'
              : (under.ov & OV_ROAD_DIRT) ? (isForestDirtAt(Math.floor(liveState.x), Math.floor(liveState.y)) ? '林間泥徑' : '夯土泥道')
              : (under.ov & OV_PIER) ? '木棧碼頭'
              : under.g === G_FOREST ? '深林樹海'
              : under.g === G_MOUNTAIN ? '峻嶺山脈'
              : under.g === G_CLIFF ? '岩崖坡地'
              : under.g === G_SAND ? '海岸沙灘'
              : under.g === G_FARMLAND ? '郊外農田'
              : '開闊草坡';
            var distStr = walkDistM >= 1000 ? ((walkDistM / 1000).toFixed(2) + 'km') : (walkDistM + 'm');
            hudTxt = walkDistM >= 6
              ? (terrName + ' · 距' + (liveState.nodeShortName || '起點') + ' ' + distStr)
              : (terrName + ' · ' + (liveState.nodeShortName || '起點'));
            if (liveState.targetX !== null) {
              var remM = Math.round(Math.hypot(liveState.targetX - liveState.x, liveState.targetY - liveState.y) * TILE_M);
              if (remM >= 25) {
                hudTxt += ' · 目標 ' + (remM >= 1000 ? ((remM / 1000).toFixed(2) + 'km') : (remM + 'm'));
              }
            }
          }
        }
        if (hudTxt) {
          ctx.save();
          ctx.font = '600 11.5px "Noto Sans TC", sans-serif';
          ctx.textAlign = 'left';
          var placePill2 = document.getElementById('oi-place-pill');
          var hudX2 = 12, hudY2 = 12;
          if (placePill2 && placePill2.offsetWidth > 0) {
            var pRect2 = placePill2.getBoundingClientRect();
            var cRect2 = canvas.getBoundingClientRect();
            hudX2 = Math.round(pRect2.right - cRect2.left + 8);
            hudY2 = Math.round(pRect2.top - cRect2.top + Math.max(0, (pRect2.height - 24) * 0.5));
            if (hudX2 + 140 > viewW - 96) { hudX2 = 12; hudY2 = Math.round(pRect2.bottom - cRect2.top + 6); }
          }
          var hw = Math.min(Math.max(80, viewW - hudX2 - 96), ctx.measureText(hudTxt).width + 18);
          ctx.fillStyle = liveState.transit
            ? 'rgba(34, 24, 12, 0.88)'
            : (liveState.waitingTransit ? 'rgba(22, 30, 38, 0.86)' : 'rgba(22, 20, 18, 0.78)');
          ctx.strokeStyle = liveState.transit
            ? 'rgba(246, 206, 118, 0.78)'
            : 'rgba(232, 198, 144, 0.45)';
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.roundRect(hudX2, hudY2, hw, 24, 12);
          ctx.fill(); ctx.stroke();
          ctx.fillStyle = '#f5e9d4';
          ctx.fillText(hudTxt, hudX2 + 9, hudY2 + 16, hw - 16);
          ctx.restore();
        }
      }

      var pxPerM = s / TILE_M;
      var stepsM = [1, 2, 5, 10, 20, 50, 100, 500, 1000, 5000, 20000];
      var chosen = 5;
      for (var si = 0; si < stepsM.length; si++) {
        var wpx = stepsM[si] * pxPerM;
        if (wpx >= 80 && wpx <= 170) { chosen = stepsM[si]; break; }
        if (wpx < 80) chosen = stepsM[si];
      }
      scaleBar.style.width = Math.max(24, Math.min(170, Math.round(chosen * pxPerM))) + 'px';
      scaleTxt.textContent = chosen >= 1000 ? (chosen / 1000) + ' km' : chosen + ' m';
    }

    var lastT = performance.now();
    var glRenderErrCount = 0;
    var lastLoopErrAt = 0;
    function maybeSyncPos5m(now, force) {
      if (!onSyncPos5m || liveState.transit || isAtlas) return;
      var movedSinceSync = (liveState.lastSyncedX === null || liveState.lastSyncedY === null)
        ? Infinity
        : Math.hypot(liveState.x - liveState.lastSyncedX, liveState.y - liveState.lastSyncedY);
      if (movedSinceSync < 0.35) return;
      if (!force && now - liveState.lastSyncTs < 2400) return;
      liveState.lastSyncedX = liveState.x;
      liveState.lastSyncedY = liveState.y;
      liveState.lastSyncTs = now;
      onSyncPos5m(liveState.x, liveState.y);
    }

    function loop(now) {
      if (destroyed) return;
      var dt = Math.min(0.05, (now - lastT) / 1000);
      lastT = now;

      try {
        if (shared.ready && !frozen && viewW > 10 && viewH > 10) {
          if (isInputOwner()) {
            stepScenePeople(dt, now);
          }
        if (isInputOwner()) {
          if (liveState.transit) {
            if (!wasRidingCam) {
              wasRidingCam = true;
              userZoomedDuringRide = false;
              cam.follow = true;
            }
            // Strictly lock player position onto their live moving carriage or barge!
            var rideVeh = liveState.transit.vehicle_id ? shared.liveVehicles.get(liveState.transit.vehicle_id) : null;
            if (rideVeh) {
              var rtp = sampleVehicleTilePos(rideVeh, now);
              if (rideVeh.raw && rideVeh.raw.mode === 'barge') {
                rtp = findNearestSeaTile(rtp[0], rtp[1], 'q:' + Math.round(rtp[0] / 4) + ',' + Math.round(rtp[1] / 4));
              }
              liveState.x = rtp[0];
              liveState.y = rtp[1];
              liveState.angle = rideVeh.heading || 0;
              liveState.walkPhase = 0;
            }
            // Smoothly ease camera to a scenic travel zoom so carriage/barge glide across the island cleanly without micro-chunk thrashing!
            if (!userZoomedDuringRide) {
              var desiredRidePx = liveState.transit.mode === 'barge' ? 0.55 : 1.4;
              if (Math.abs(cam.tilePx - desiredRidePx) > 0.02) {
                cam.tilePx += (desiredRidePx - cam.tilePx) * Math.min(1, dt * 4.5);
                if (cam.tilePx < MICRO_THRESHOLD_PX) updateBtns();
              }
            }
            liveState.activeDoor = null;
          } else {
            if (wasRidingCam) {
              wasRidingCam = false;
              userZoomedDuringRide = false;
              cam.follow = true;
              cam.tilePx = initNearPx;
              updateBtns();
            }
            var mx = 0, my = 0;
            if (keys.has('w') || keys.has('arrowup')) my -= 1;
            if (keys.has('s') || keys.has('arrowdown')) my += 1;
            if (keys.has('a') || keys.has('arrowleft')) mx -= 1;
            if (keys.has('d') || keys.has('arrowright')) mx += 1;
            if (mx !== 0 || my !== 0) {
              liveState.targetX = null; liveState.targetY = null; liveState.walkPath = [];
              liveState.pendingMoveNode = null; liveState.pendingEnterDoor = null;
              liveState.pendingInspectProp = null; liveState.clickRun = false;
              cam.follow = true;
              var l = Math.hypot(mx, my);
              mx /= l; my /= l;
            } else if (liveState.targetX !== null) {
              var dtx = liveState.targetX - liveState.x, dty = liveState.targetY - liveState.y;
              var dist = Math.hypot(dtx, dty);
              if (liveState.pendingInspectProp) {
                var pip = liveState.pendingInspectProp;
                var reachNow = ((pip.collide_m || 0.6) + PERSON_DIAM_M * 0.5 + 0.9) / TILE_M;
                if (Math.hypot(liveState.x - pip.tx, liveState.y - pip.ty) <= reachNow) {
                  liveState.targetX = null; liveState.targetY = null; liveState.walkPath = []; liveState.clickRun = false;
                  liveState.pendingInspectProp = null;
                  onInspectProp(pip);
                  dist = 0;
                }
              }
              if (liveState.targetX !== null) {
                if (dist < 0.14) {
                  if (liveState.walkPath && liveState.walkPath.length > 0) {
                    var nextWp = liveState.walkPath.shift();
                    liveState.targetX = nextWp[0];
                    liveState.targetY = nextWp[1];
                    dtx = liveState.targetX - liveState.x;
                    dty = liveState.targetY - liveState.y;
                    dist = Math.hypot(dtx, dty);
                    if (dist > 1e-4) { mx = dtx / dist; my = dty / dist; }
                  } else {
                    liveState.targetX = null; liveState.targetY = null; liveState.walkPath = []; liveState.clickRun = false;
                    if (liveState.pendingEnterDoor) {
                      var enterD = liveState.pendingEnterDoor;
                      liveState.pendingEnterDoor = null;
                      liveState.lastSyncTs = now;
                      liveState.lastSyncedX = liveState.x;
                      liveState.lastSyncedY = liveState.y;
                      rememberEnterDoorSide(enterD);
                      onMoveNode(enterD.nodeId, liveState.x, liveState.y);
                    } else if (liveState.pendingMoveNode) {
                      var go = liveState.pendingMoveNode;
                      liveState.pendingMoveNode = null;
                      liveState.lastSyncTs = now;
                      liveState.lastSyncedX = liveState.x;
                      liveState.lastSyncedY = liveState.y;
                      onMoveNode(go, liveState.x, liveState.y);
                    } else if (liveState.pendingInspectProp) {
                      maybeSyncPos5m(now, true);
                      var goP = liveState.pendingInspectProp;
                      liveState.pendingInspectProp = null;
                      onInspectProp(goP);
                    } else {
                      maybeSyncPos5m(now, true);
                    }
                  }
                } else {
                  mx = dtx / dist; my = dty / dist;
                }
              }
            }
            if (mx !== 0 || my !== 0) {
              var isRun = liveState.clickRun || keys.has('shift');
              var underFoot = sampleTileFull(Math.floor(liveState.x), Math.floor(liveState.y));
              var onPaved = !!(underFoot && (underFoot.ov & (OV_ROAD_STONE | OV_ROAD_DIRT | OV_BRIDGE | OV_PIER)));
              var slopeFactor = (!onPaved && underFoot && underFoot.g === G_MOUNTAIN)
                ? 0.65
                : ((!onPaved && underFoot && underFoot.g === G_CLIFF) ? 0.78 : 1.0);
              var speedMps = (isRun ? 3.8 : 1.4) * slopeFactor;
              var step = (speedMps / TILE_M) * dt;
              var nx = liveState.x + mx * step, ny = liveState.y + my * step;
              var moved = false;
              if (canStandAt(nx, liveState.y)) { liveState.x = nx; moved = true; }
              if (canStandAt(liveState.x, ny)) { liveState.y = ny; moved = true; }
              // Gentle angular sidestep around single tree trunks/rocks while click-walking
              if (!moved && liveState.targetX !== null) {
                var baseAng = Math.atan2(my, mx);
                var steerOffs = [0.65, -0.65, 1.25, -1.25];
                for (var si2 = 0; si2 < steerOffs.length; si2++) {
                  var sa = baseAng + steerOffs[si2];
                  var sx2 = liveState.x + Math.cos(sa) * step;
                  var sy2 = liveState.y + Math.sin(sa) * step;
                  if (canStandAt(sx2, sy2)) {
                    liveState.x = sx2;
                    liveState.y = sy2;
                    mx = Math.cos(sa);
                    my = Math.sin(sa);
                    moved = true;
                    break;
                  }
                }
              }
              liveState.angle = Math.atan2(my, mx);
              if (moved) {
                liveState.walkPhase += dt * (isRun ? 12 : 6.5);
                maybeSyncPos5m(now, false);
              } else if (liveState.targetX !== null) {
                liveState.targetX = null; liveState.targetY = null; liveState.walkPath = [];
                liveState.pendingMoveNode = null; liveState.pendingEnterDoor = null; liveState.clickRun = false;
                maybeSyncPos5m(now, true);
              }

              // TRUE 1:1 WALKING SYNC: only transitions when feet physically reach the destination's TRUE 5m coordinate!
              if (moved && now >= liveState.autoMoveCooldownUntil) {
                for (var ei = 0; ei < liveState.sceneExits.length; ei++) {
                  var ex = liveState.sceneExits[ei];
                  var edx = ex.tx - liveState.x, edy = ex.ty - liveState.y;
                  var edist = Math.hypot(edx, edy);
                  var movingToward = (edx * mx + edy * my) > 0;
                  if (edist <= (ex.radius || 1.45) && (movingToward || edist < 0.45)) {
                    liveState.autoMoveCooldownUntil = now + 1200;
                    liveState.pendingMoveNode = null;
                    onMoveNode(ex.to, liveState.x, liveState.y);
                    break;
                  }
                }
              }
            } else {
              maybeSyncPos5m(now, true);
            }

            // Strict front-doorway prompt (NEVER triggers from back/side walls!)
            var nd = detectActiveDoor();
            liveState.activeDoor = nd;
          }
        }
        var activeD = liveState.activeDoor;
        if (activeD && !liveState.transit && cam.tilePx >= MICRO_THRESHOLD_PX) {
          doorText.textContent = '推門進入【' + activeD.label + '】';
          doorPrompt.hidden = false;
        } else {
          doorPrompt.hidden = true;
        }

          if (cam.follow) {
            cam.x += (liveState.x - cam.x) * Math.min(1, dt * 10);
            cam.y += (liveState.y - cam.y) * Math.min(1, dt * 10);
          }
          renderFrame();
        }
      } catch (loopErr) {
        if (now - lastLoopErrAt > 2000 && window.console && console.error) {
          lastLoopErrAt = now;
          console.error('[Island5mEngine] Frame loop error:', loopErr);
        }
      } finally {
        if (!destroyed) {
          rafId = requestAnimationFrame(loop);
        }
      }
    }

    ensureLoaded().then(function () {
      if (destroyed) return;
      resize();
      if (opts.initialView) syncFromServerView(opts.initialView);
      if (opts.startOverview) setOverview(true);
      else {
        cam.x = liveState.x;
        cam.y = liveState.y;
        updateBtns();
      }
    });
    resize();
    rafId = requestAnimationFrame(loop);

    return {
      updateView: function (v) {
        ensureLoaded().then(function () {
          if (destroyed) return;
          syncFromServerView(v);
        });
      },
      setOverview: setOverview,
      setFrozen: function (on) {
        frozen = !!on;
        if (frozen) {
          keys.clear();
          dragging = false;
          pointers.clear();
          liveState.targetX = null;
          liveState.targetY = null;
          liveState.walkPath = [];
          liveState.pendingMoveNode = null;
          liveState.pendingEnterDoor = null;
          liveState.pendingInspectProp = null;
          liveState.clickRun = false;
          liveState.activeDoor = null;
          if (doorPrompt) doorPrompt.hidden = true;
        } else {
          resize();
        }
      },
      setViewportInset: function (inset) {
        viewportInset.right = Math.max(0, Number(inset && inset.right) || 0);
        viewportInset.bottom = Math.max(0, Number(inset && inset.bottom) || 0);
      },
      centerOnPlayer: function () {
        cam.follow = true;
        cam.x = liveState.x;
        cam.y = liveState.y;
        if (cam.tilePx < MICRO_THRESHOLD_PX * 2) cam.tilePx = initNearPx;
        updateBtns();
      },
      walkToStopAnchor: function () {
        if (!shared.ready || liveState.transit) return { ok: false, distM: 0 };
        var distM = Math.round(Math.hypot(liveState.anchorX - liveState.x, liveState.anchorY - liveState.y) * TILE_M);
        liveState.clickRun = false;
        setWalkGoal(liveState.anchorX, liveState.anchorY);
        liveState.pendingMoveNode = null;
        liveState.pendingEnterDoor = null;
        liveState.pendingInspectProp = null;
        cam.follow = true;
        if (cam.tilePx < MICRO_THRESHOLD_PX * 2) cam.tilePx = initNearPx;
        updateBtns();
        return { ok: true, distM: distM };
      },
      walkToExit: function (nodeId, runFast) {
        if (!shared.ready || !nodeId) return { ok: false, reason: 'not_ready' };
        if (liveState.transit) return { ok: false, reason: 'in_transit' };
        for (var di = 0; di < liveState.sceneDoors.length; di++) {
          var d = liveState.sceneDoors[di];
          if (d.nodeId === nodeId) {
            var chosenS = pickDoorSideForPlayer(d, d.side);
            var dv = DOOR_VEC[chosenS];
            var sOff = d.side2 ? 0.85 : 0.72;
            var tx = d.tx + 0.5 + dv[0] * sOff;
            var ty = d.ty + 0.5 + dv[1] * sOff;
            liveState.clickRun = !!runFast;
            setWalkGoal(tx, ty);
            liveState.pendingEnterDoor = d;
            liveState.pendingMoveNode = null;
            liveState.pendingInspectProp = null;
            cam.follow = true;
            if (cam.tilePx < MICRO_THRESHOLD_PX * 2) cam.tilePx = initNearPx;
            updateBtns();
            return { ok: true, kind: 'door', label: d.label, distM: Math.round(Math.hypot(tx - liveState.x, ty - liveState.y) * TILE_M) };
          }
        }
        for (var ei = 0; ei < liveState.sceneExits.length; ei++) {
          var ex = liveState.sceneExits[ei];
          if (ex.to === nodeId) {
            liveState.clickRun = !!runFast;
            setWalkGoal(ex.tx, ex.ty);
            liveState.pendingMoveNode = ex.isFar ? null : ex.to;
            liveState.pendingEnterDoor = null;
            liveState.pendingInspectProp = null;
            cam.follow = true;
            if (cam.tilePx < MICRO_THRESHOLD_PX * 2) cam.tilePx = initNearPx;
            updateBtns();
            return {
              ok: true,
              kind: ex.isFar ? 'far_road' : 'near_exit',
              label: ex.label,
              distM: Math.round(Math.hypot(ex.tx - liveState.x, ex.ty - liveState.y) * TILE_M),
            };
          }
        }
        return { ok: false, reason: 'not_found' };
      },
      jumpTo: function (tx, ty, tilePx, label) {
        ensureLoaded().then(function () {
          if (destroyed) return;
          var safe = findNearestWalkable(tx, ty);
          liveState.x = safe[0];
          liveState.y = safe[1];
          liveState.anchorX = safe[0];
          liveState.anchorY = safe[1];
          liveState.targetX = null;
          liveState.targetY = null;
          liveState.pendingMoveNode = null;
          liveState.pendingInspectProp = null;
          liveState.clickRun = false;
          if (label) liveState.nodeShortName = label;
          cam.follow = true;
          cam.x = safe[0];
          cam.y = safe[1];
          if (typeof tilePx === 'number' && tilePx > 0) cam.tilePx = tilePx;
          else if (cam.tilePx < MICRO_THRESHOLD_PX * 2) cam.tilePx = initNearPx;
          updateBtns();
        });
      },
      getCamera: function () {
        var tx = Math.floor(liveState.x), ty = Math.floor(liveState.y);
        var ctxX = Math.floor(cam.x), ctxY = Math.floor(cam.y);
        return {
          x: cam.x,
          y: cam.y,
          tilePx: cam.tilePx,
          playerX: liveState.x,
          playerY: liveState.y,
          follow: cam.follow,
          tile: shared.ready ? sampleTileFull(tx, ty) : null,
          camTile: shared.ready ? sampleTileFull(ctxX, ctxY) : null,
          ready: shared.ready,
        };
      },
      setCamera: function (tx, ty, tilePx) {
        ensureLoaded().then(function () {
          if (destroyed) return;
          cam.follow = false;
          if (typeof tx === 'number' && isFinite(tx)) cam.x = tx;
          if (typeof ty === 'number' && isFinite(ty)) cam.y = ty;
          if (typeof tilePx === 'number' && isFinite(tilePx) && tilePx > 0) {
            var minZ = Math.max(0.012, fullIslandTilePx() * 0.85);
            cam.tilePx = Math.max(minZ, Math.min(MAX_TILE_PX, tilePx));
          }
          updateBtns();
        });
      },
      zoomBy: function (factor) {
        if (!shared.ready || !factor) return;
        cam.follow = false;
        zoomAt(viewW * 0.5, viewH * 0.5, factor);
      },
      resize: resize,
      destroy: function () {
        if (destroyed) return;
        destroyed = true;
        if (isModal) shared.modalCount = Math.max(0, shared.modalCount - 1);
        if (!isAtlas) {
          shared.nonAtlasCount = Math.max(0, shared.nonAtlasCount - 1);
          stopLiveLayerPollingIfIdle();
        }
        if (rafId) cancelAnimationFrame(rafId);
        if (ro) ro.disconnect();
        if (gl) {
          gl.destroy();
          if (shared.activeWebGL === gl) shared.activeWebGL = null;
          gl = null;
        }
        window.removeEventListener('keydown', onKeyDown);
        window.removeEventListener('keyup', onKeyUp);
      },
    };
  }

  window.Island5mEngine = {
    VERSION: VER,
    mount: mount,
    ensureLoaded: ensureLoaded,
    syncFromServerView: syncFromServerView,
    setTownOutdoorNpcs: setTownOutdoorNpcs,
    setTreadTraces: setTreadTraces,
    setLiveVehicles: setLiveVehicles,
    setSpecialSites: function (list) {
      shared.dynamicSites = Array.isArray(list) ? list : [];
    },
    getWorld: function () { return shared.world; },
    getTownBlueprint: function (slug) {
      if (!shared.ready || !slug) return null;
      var bp = shared.townBlueprints.get(slug);
      if (!bp) {
        var t = shared.townBySlug.get(slug);
        if (t) {
          bp = buildTownBlueprint(t);
          shared.townBlueprints.set(slug, bp);
        }
      }
      return bp || null;
    },
    azToTile: azToTile,
    tileToAz: tileToAz,
    resolveNodeAnchor: resolveNodeAnchor,
    resolveVehicleAnchor: resolveVehicleAnchor,
    _debugState: function () { return liveState; },
    _webglStats: function () { return shared.activeWebGL && shared.activeWebGL.isReady() ? shared.activeWebGL.getStats() : null; },
    _canStandAt: canStandAt,
    _queryProps: queryPropsInRect,
  };
})();
