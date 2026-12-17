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

use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sanguai_application::{AiGateway, SanGuaiServices};
use sanguai_domain::{ConfigRepository, DEFAULT_CONFIDENCE_THRESHOLD, DishCard, ShopRepository};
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
    assert_eq!(gw.calls.load(Ordering::SeqCst), 0, "推荐链路不应调模型");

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

    // 3) 事实型问题 → 原知识库链路不受影响（种子知识库命中江郎山门票）。
    let d = ask(&base, "江郎山门票多少钱");
    assert_eq!(d["data"]["source"], "kb", "事实问题不该被推荐截胡：{d}");
    let cards = d["data"]["cards"].as_array().cloned().unwrap_or_default();
    assert!(cards.is_empty(), "非推荐回复不应带卡片");

    // 4) 推荐类问题但没有任何店铺命中（没有任何店带这个标签）→ 也走兜底，绝不硬凑。
    let (base2, _) = serve("miss", vec![shop("c", "实惠大排档", &["性价比高"], false)]);
    let d = ask(&base2, "推荐一家能唱歌的KTV店");
    assert_ne!(d["data"]["source"], "recommend", "未命中不得伪装推荐：{d}");
    assert!(d["data"]["cards"].as_array().unwrap().is_empty(), "未命中不应带卡片");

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

    println!("==== 推荐链路验收通过：卡片×2 / 推广标注 / 未命中兜底 / 静态图 / 端点 ====");
}
