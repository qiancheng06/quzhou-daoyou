//! 店铺推荐链路集成测试（v0.8 商业化预留验收）。
//!
//! 覆盖：
//! 1. 「有情调 / 性价比高」等推荐类问题 → source=recommend + 结构化店铺卡
//!    （含店名、标签、招牌菜、图片文件名、推广标注）；
//! 2. 推广位（sponsored）：排序加权 + 回复文本必须带 [推广]，绝不伪装普通推荐；
//! 3. 未命中（没有店铺标签匹配时）→ 回复走原有三级链（fallback），不硬凑推荐；
//! 4. 非推荐类问题（如江郎山门票）→ 原知识库链路不受影响；
//! 5. GET /shops/recommend?q=... 端点与 GET /dishes/<file> 静态图。
#![cfg(feature = "http-server")]

use std::io::Read as _;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sanguai_application::{AiGateway, SanGuaiServices};
use sanguai_domain::{ConfigRepository, DEFAULT_CONFIDENCE_THRESHOLD, DishCard, ShopRepository, MAX_IMAGES_PER_ANSWER};
use sanguai_infrastructure::http_server::router_with_stores_and_admin;
use sanguai_infrastructure::platform_admin::PlatformAdmin;
use sanguai_infrastructure::sled_store::SledPlatformStore;

const APP_TOKEN: &str = "ci-sanguai-demo-0123456789abcdef";

/// 记录模型是否被调用的桩网关（推荐链路不应碰模型）。
struct Capture {
    calls: AtomicUsize,
}

impl AiGateway for Capture {
    fn complete(&self, _system: &str, _user: &str) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok("模型不会参与推荐链路".to_string())
    }
}

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sanguai-reco-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 样板店铺（tags / signature / sponsored 与 kb.json 同构）。
fn shop(id: &str, name: &str, tags: &[&str], sponsored: bool) -> sanguai_domain::Shop {
    sanguai_domain::Shop {
        id: id.into(),
        name: name.into(),
        monster: "dujiao".into(),
        typ: "餐馆".into(),
        phone: None,
        qa: vec![],
        blurb: Some(format!("{name}的一句话定位")),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        signature: vec![DishCard {
            name: "三头一掌".into(),
            image: "santouyizhang.png".into(),
            note: "越辣越香".into(),
        }],
        media: Vec::new(),
        address: Some("水亭街".into()),
        hours: Some("16:00-24:00".into()),
        sponsored,
    }
}

fn serve(tag: &str, shops: Vec<sanguai_domain::Shop>) -> (String, Arc<Capture>) {
    std::env::set_var("SANXIAOYAO_APP_TOKEN", APP_TOKEN);
    let store = SledPlatformStore::open(tmp_dir(tag));
    store.save_ai_settings(&sanguai_domain::AiSettings {
        base_url: "http://127.0.0.1:9".into(), // 不可达：证明推荐不依赖模型
        api_key: "stub-key".into(),
        model: "stub-model".into(),
        ai_enabled: true,
        answer_confidence_threshold: DEFAULT_CONFIDENCE_THRESHOLD,
    });
    for s in shops {
        store.save_shop(s);
    }
    let gateway = Arc::new(Capture { calls: AtomicUsize::new(0) });
    let config: Arc<dyn ConfigRepository> = store.clone();
    let services = Arc::new(SanGuaiServices::new(
        store.clone(),
        store.clone(),
        store.clone(),
        config,
        gateway.clone(),
        store.clone(),
        store.clone(),
        store.clone(),
        store.clone(),
    ));
    let admin = PlatformAdmin::demo();
    let app = router_with_stores_and_admin(
        services,
        Arc::new(sanguai_infrastructure::support::SupportStore::demo()),
        Arc::new(sanguai_infrastructure::support::BillingStore::demo()),
        Arc::new(sanguai_infrastructure::support::MerchantStore::demo()),
        admin,
    );
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let base = format!("http://127.0.0.1:{port}");
    let base_srv = base.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let _ = rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}"))
                .await
                .expect("recommend_chain 端口绑定失败");
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await
        });
    });
    wait_ready(&base_srv);
    (base, gateway)
}

fn wait_ready(base: &str) {
    for _ in 0..100 {
        if ureq::get(&format!("{base}/healthz")).timeout(Duration::from_secs(2)).call().is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("服务没起来：{base}");
}

fn ask(base: &str, message: &str) -> serde_json::Value {
    let resp = ureq::post(&format!("{base}/v1/chat"))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(30))
        .send_json(serde_json::json!({
            "context": "visitor",
            "monster": "dujiao",
            "message": message,
        }))
        .unwrap_or_else(|e| panic!("提问「{message}」失败：{e}"));
    resp.into_json().unwrap()
}

#[test]
fn recommend_chain_integration() {
    // 两家命中有情调（一家推广）、一家只命中性价比。
    let (base, gw) = serve(
        "main",
        vec![
            shop("a", "河边小灶", &["有情调", "适合约会"], false),
            shop("b", "烂柯山下小院", &["有情调", "适合拍照"], true),
            shop("c", "实惠大排档", &["性价比高"], false),
        ],
    );

    // 1) 「有情调」→ recommend + 卡片 + 推广标注 + 不碰模型。
    let d = ask(&base, "推荐一家有情调的店");
    // 取证输出（--nocapture 时打进日志，交付报告引用）：
    println!("==== EVIDENCE 请求：POST /v1/chat {{\"context\":\"visitor\",\"monster\":\"dujiao\",\"message\":\"推荐一家有情调的店\"}}");
    println!("==== EVIDENCE 响应：{}", serde_json::to_string_pretty(&d).unwrap());
    assert_eq!(d["data"]["source"], "recommend", "推荐类问题应走推荐链：{d}");
    let answer = d["data"]["answer"].as_str().unwrap_or_default();
    assert!(answer.contains("[推广]"), "推广必须可见：{answer}");
    let cards = d["data"]["cards"].as_array().cloned().unwrap_or_default();
    // 测试建的 2 家 + kb.json 种子里的样板店（minsu/hebian 也带「有情调」标签），
    // 上限 3 张卡。
    assert_eq!(cards.len(), 3, "有情调店都应出卡（上限3）：{cards:#?}");
    assert!(cards.iter().any(|c| c["sponsored"] == true));
    let first = &cards[0];
    assert_eq!(first["name"], "烂柯山下小院", "推广店应排第一（排序加权）");
    assert_eq!(first["sponsored"], true);
    assert!(first["signature"][0]["image"] == "santouyizhang.png", "招牌菜要带图：{first:#?}");
    // 旧店铺没配 media：字段存在但为空数组，signature 等旧字段照旧。
    assert!(
        cards.iter().any(|c| c["media"].as_array().map(|a| a.is_empty()).unwrap_or(false)),
        "没有 media 的旧店铺应输出空数组：{cards:#?}"
    );
    assert_eq!(gw.calls.load(Ordering::SeqCst), 0, "推荐链路不应调模型");
    // 1b) images 扁平数组：非空、都是真实可请求地址、数量≤6、视频带 type=video。
    let images = d["data"]["images"].as_array().cloned().unwrap_or_default();
    assert!(!images.is_empty(), "推荐回复应带 images（图片直接给前端看）：{d:#?}");
    assert!(images.len() <= MAX_IMAGES_PER_ANSWER, "每条回复最多 {MAX_IMAGES_PER_ANSWER} 张图");
    for img in &images {
        let url = img["url"].as_str().unwrap_or_default();
        assert!(
            url.starts_with("/api/dishes/") || url.starts_with("/api/media/"),
            "图片地址必须是本服务真实静态地址：{url}"
        );
        assert!(!img["caption"].as_str().unwrap_or_default().is_empty(), "图要带说明（菜名）：{img:#?}");
        let kind = img["type"].as_str().unwrap_or_default();
        assert!(kind == "image" || kind == "video", "type 只能 image/video：{kind}");
    }
    // 卡片里的图必须进 images（前端只认 images，卡片里的只是档案）。
    assert!(
        images.iter().any(|i| i["url"] == "/api/dishes/santouyizhang.png"),
        "招牌菜图应出现在 images：{images:#?}"
    );
    // 返回的地址必须真的能取到（curl 级验证）。
    let first_url = images[0]["url"].as_str().unwrap().to_string();
    let r = ureq::get(&format!("{}{}", base, first_url))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(10))
        .call()
        .expect("images 里的地址必须可直接 GET");
    assert_eq!(r.status(), 200, "images[0] 应 200：{first_url}");
    println!("==== EVIDENCE images[0] GET {} -> 200 {}", first_url, r.header("Content-Type").unwrap_or_default());

    // 2) 「性价比」→ 出性价比的店（测试建的 c + kb.json 种子里的 qingwei 推广店）。
    let d = ask(&base, "衢州哪家吃划算实惠");
    assert_eq!(d["data"]["source"], "recommend");
    let cards = d["data"]["cards"].as_array().cloned().unwrap_or_default();
    assert!(cards.len() >= 2, "性价比店都应出卡：{cards:#?}");
    assert!(cards.iter().all(|c| {
        let tags = c["tags"].as_array().cloned().unwrap_or_default();
        tags.iter().any(|t| t == "性价比高")
    }));
    // 推广店 qingwei 排第一。
    assert_eq!(cards[0]["name"], "马站底辣味馆（样板）");
    assert_eq!(cards[0]["sponsored"], true);
    // 多图 / 视频：媒体数组按「菜品 → 宣传片」输出，路径可直接请求，视频带封面。
    let media = cards[0]["media"].as_array().cloned().unwrap_or_default();
    assert_eq!(media.len(), 3, "qingwei 应有 2 图 + 1 视频：{media:#?}");
    assert_eq!(media[0]["type"], "image");
    assert_eq!(media[0]["role"], "菜品");
    assert_eq!(media[0]["path"], "/api/media/assets/dishes/santouyizhang.png");
    assert!(media[0]["caption"].as_str().unwrap_or("").contains("三头一掌"));
    assert_eq!(media[2]["type"], "video");
    assert_eq!(media[2]["path"], "/api/media/assets/media/demo-qingwei.mp4");
    assert_eq!(
        media[2]["poster"], "/api/media/assets/dishes/santouyizhang.png",
        "视频必须带封面，避免客户端黑块"
    );

    // 2b) 性价比推荐也应带 images（媒体图直接给前端）。
    let images2 = d["data"]["images"].as_array().cloned().unwrap_or_default();
    assert!(!images2.is_empty(), "性价比推荐也应带 images：{d:#?}");
    assert!(
        images2.iter().any(|i| i["url"] == "/api/media/assets/media/demo-qingwei.mp4"),
        "宣传片应进 images：{images2:#?}"
    );

    // 3) 事实型问题 → 原知识库链路不受影响（种子知识库命中江郎山门票）。
    let d = ask(&base, "江郎山门票多少钱");
    assert_eq!(d["data"]["source"], "kb", "事实问题不该被推荐截胡：{d}");
    let cards = d["data"]["cards"].as_array().cloned().unwrap_or_default();
    assert!(cards.is_empty(), "非推荐回复不应带卡片");
    assert!(
        d["data"]["images"].as_array().cloned().unwrap_or_default().is_empty(),
        "纯问答不带图，绝不编造图片地址"
    );
    println!("==== EVIDENCE 请求：POST /v1/chat {{\"context\":\"visitor\",\"monster\":\"dujiao\",\"message\":\"江郎山门票多少钱\"}}");
    println!("==== EVIDENCE 响应（纯问答，images 为空）：{}", serde_json::to_string_pretty(&d).unwrap());

    // 4) 推荐类问题但没有任何店铺命中（没有任何店带这个标签）→ 也走兜底，绝不硬凑。
    let (base2, _) = serve("miss", vec![shop("c", "实惠大排档", &["性价比高"], false)]);
    let d = ask(&base2, "推荐一家能唱歌的KTV店");
    assert_ne!(d["data"]["source"], "recommend", "未命中不得伪装推荐：{d}");
    assert!(d["data"]["cards"].as_array().unwrap().is_empty(), "未命中不应带卡片");
    assert!(
        d["data"]["images"].as_array().cloned().unwrap_or_default().is_empty(),
        "未命中兜底不带图，绝不硬凑"
    );
    println!("==== EVIDENCE 请求（未命中兜底）：POST /v1/chat message=\"推荐一家能唱歌的KTV店\"");
    println!("==== EVIDENCE 响应（images 为空，老实兜底）：{}", serde_json::to_string_pretty(&d).unwrap());

    // 5) GET /shops/recommend 端点。
    let resp = ureq::get(&format!("{base}/v1/shops/recommend"))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(10))
        .query("q", "哪家有情调")
        .call()
        .expect("recommend 端点失败");
    let v: serde_json::Value = resp.into_json().unwrap();
    println!("==== EVIDENCE 请求：GET /v1/shops/recommend?q=哪家有情调");
    println!("==== EVIDENCE 响应：{}", serde_json::to_string_pretty(&v).unwrap());
    let cards = v["data"].as_array().cloned().unwrap_or_default();
    assert_eq!(cards.len(), 3, "端点与 chat 口径一致：{v:#?}");
    assert!(cards[0]["sponsored"] == true);

    // 6) 招牌菜图：白名单内 200 + PNG（免 JSON 信封）；名单外 404（防路径穿越）。
    let img = ureq::get(&format!("{base}/api/dishes/santouyizhang.png"))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(10))
        .call()
        .expect("取图失败");
    assert_eq!(img.status(), 200);
    assert_eq!(img.header("Content-Type").unwrap_or_default(), "image/png");
    // ureq 对非 2xx 返回 Err，从错误里取状态码。
    let bad = ureq::get(&format!("{base}/api/dishes/secret.png"))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(10))
        .call();
    match bad {
        Ok(r) => panic!("白名单外的图不应 200：{}", r.status()),
        Err(ureq::Error::Status(code, _)) => assert_eq!(code, 404, "白名单外的路径必须 404"),
        Err(e) => panic!("白名单外请求异常：{e}"),
    }

    // 7) 多图 / 视频静态服务：图片 200、视频 Range 206、白名单外 404。
    let img = ureq::get(&format!("{base}/api/media/assets/dishes/santouyizhang.png"))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(10))
        .call()
        .expect("取宣传图失败");
    assert_eq!(img.status(), 200);
    assert_eq!(img.header("Content-Type").unwrap_or_default(), "image/png");
    println!("==== EVIDENCE GET /api/media/assets/dishes/santouyizhang.png -> 200 image/png");

    let video = ureq::get(&format!("{base}/api/media/assets/media/demo-qingwei.mp4"))
        .set("X-App-Token", APP_TOKEN)
        .set("Range", "bytes=0-99")
        .timeout(Duration::from_secs(10))
        .call()
        .expect("视频 Range 请求失败");
    assert_eq!(video.status(), 206, "视频 Range 必须 206");
    assert_eq!(video.header("Content-Type").unwrap_or_default(), "video/mp4");
    assert_eq!(video.header("Accept-Ranges").unwrap_or_default(), "bytes");
    let cr = video.header("Content-Range").unwrap_or_default().to_string();
    assert!(cr.starts_with("bytes 0-99/"), "Content-Range 不对：{cr}");
    assert_eq!(video.header("Content-Length").unwrap_or_default(), "100");
    let mut body = Vec::new();
    video.into_reader().read_to_end(&mut body).unwrap();
    assert_eq!(body.len(), 100, "Range 响应体应正好 100 字节");
    println!("==== EVIDENCE GET ...demo-qingwei.mp4 Range: bytes=0-99 -> 206 video/mp4 Content-Range: {cr}");

    let bad = ureq::get(&format!("{base}/api/media/assets/media/secret.mp4"))
        .set("X-App-Token", APP_TOKEN)
        .timeout(Duration::from_secs(10))
        .call();
    match bad {
        Ok(r) => panic!("白名单外的视频不应 200：{}", r.status()),
        Err(ureq::Error::Status(code, _)) => assert_eq!(code, 404, "白名单外必须 404"),
        Err(e) => panic!("白名单外请求异常：{e}"),
    }
    // 416：起点越界，明确拒绝而不是把整段视频当部分内容返回。
    let bad_range = ureq::get(&format!("{base}/api/media/assets/media/demo-qingwei.mp4"))
        .set("X-App-Token", APP_TOKEN)
        .set("Range", "bytes=99999999-")
        .timeout(Duration::from_secs(10))
        .call();
    match bad_range {
        Ok(r) => panic!("越界 Range 不应 200/206：{}", r.status()),
        Err(ureq::Error::Status(code, _)) => assert_eq!(code, 416, "越界 Range 应 416"),
        Err(e) => panic!("越界 Range 请求异常：{e}"),
    }
    println!("==== EVIDENCE 白名单外 404 / 越界 Range 416 均通过 ====");

    println!("==== 推荐链路验收通过：卡片×2 / 推广标注 / 未命中兜底 / 静态图 / 多图视频 Range / 端点 ====");
}
