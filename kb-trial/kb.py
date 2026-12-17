#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""kb-trial 软匹配检索层（纯标准库，离线可跑）。

设计目标
--------
1. Obsidian 兼容：每个条目是一份带 YAML frontmatter 的 Markdown。
2. 不做「关键词硬命中」：查询先归一化，再按同义词/方言口语扩展，
   用 BM25 + 字符模糊 + 概念命中联合打分，永远返回 top-k 候选。
3. 可解释：每个候选都带分数拆解和命中理由，方便排查为什么召回/没召回。

这个文件只负责「读知识 + 找候选」，不负责生成回答。
回答由 ai.py 的 AI 推断层完成；没有模型时由 offline_answer 兜底。
"""

from __future__ import annotations

import json
import math
import re
import unicodedata
from dataclasses import dataclass, field
from difflib import SequenceMatcher
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Sequence, Tuple

CJK_RE = re.compile(r"[㐀-鿿]+")
WORD_RE = re.compile(r"[a-z0-9]+")

# ---------------------------------------------------------------------------
# 1. 概念 / 同义词 / 方言口语扩展
# ---------------------------------------------------------------------------
# 每一项：(概念名, 触发说法, 说明)
# 查询里出现任一「触发说法」，就把概念名加进扩展查询；
# 文档里出现任一触发说法，就算命中这个概念。
CONCEPTS: List[Tuple[str, List[str], str]] = [
    (
        "有情调",
        ["有情调", "情调", "氛围", "有氛围", "气氛", "浪漫", "小资", "烛光",
         "灯光好看", "灯光好", "夜景好看", "安静", "清静", "不吵", "情调好"],
        "氛围/环境类口语",
    ),
    (
        "适合约会",
        ["约会", "情侣", "小情侣", "对象", "二人世界", "二人", "两个人",
         "二人食", "谈对象", "相亲", "过纪念日", "周年"],
        "两个人/约会场景",
    ),
    (
        "性价比高",
        ["性价比", "性价比高", "实惠", "划算", "便宜", "不贵", "平价", "省钱",
         "学生党", "预算不多", "预算有限", "钱包友好", "量大", "量足", "平民",
         "价格亲民", "不心疼"],
        "价格敏感型口语",
    ),
    (
        "适合带娃",
        ["带娃", "亲子", "孩子", "小孩", "小朋友", "儿童", "遛娃", "一家人",
         "全家", "家庭", "宝宝", "带小孩", "带老人", "一家老小"],
        "家庭/亲子场景",
    ),
    (
        "适合拍照",
        ["拍照", "出片", "打卡", "好看", "颜值", "网红", "上镜", "摄影",
         "照片", "朋友圈", "发圈", "美照", "拍点", "拍拍照"],
        "拍照/出片场景",
    ),
    (
        "本地特色",
        ["本地特色", "本地", "地道", "衢州味", "老字号", "当地", "土生土长",
         "老店", "老味道", "衢州本地", "本地味儿", "本地味道", "苍蝇馆子"],
        "本地/老字号",
    ),
    (
        "辣",
        ["辣", "重口", "够味", "下饭", "香辣", "麻辣", "辣得", "无辣不欢",
         "鸭头", "兔头", "鱼头", "鸭掌", "三头一掌", "辣卤"],
        "辣味/三头一掌",
    ),
    (
        "清淡",
        ["清淡", "不辣", "不吃辣", "怕辣", "微辣", "吃不了辣", "不能吃辣",
         "素", "口味轻"],
        "不吃辣/清淡",
    ),
    (
        "特产伴手礼",
        ["特产", "伴手礼", "带回去", "带走", "值得带", "送礼", "手信", "土特产", "纪念品",
         "买点", "带点", "给同事", "给朋友", "零食", "伴手"],
        "带得走的特产",
    ),
    (
        "景点游玩",
        ["景点", "景区", "玩", "逛", "游玩", "旅游", "去哪", "好玩", "遛弯",
         "走走", "转悠", "转转", "目的地", "周末去哪", "逛吃", "溜达", "消磨时间"],
        "景点/游玩意图",
    ),
    (
        "爬山自然",
        ["爬山", "登山", "山上", "自然", "丹霞", "峡谷", "瀑布", "森林",
         "避暑", "吸氧", "徒步", "一线天", "山水", "看山"],
        "山水/自然",
    ),
    (
        "文化历史",
        ["文化", "历史", "古迹", "古建", "博物馆", "孔庙", "儒学", "南孔",
         "底蕴", "人文", "书香", "书卷气", "文物", "非遗"],
        "文化/历史",
    ),
    (
        "古城街区",
        ["古城", "老街", "街区", "城门", "城墙", "古街", "老城", "老地方", "巷子"],
        "古城/街区",
    ),
    (
        "夜游",
        ["晚上", "夜景", "夜游", "夜里", "夜生活", "晚饭后", "散步", "灯光",
         "看星星", "星空", "观星", "夜色"],
        "晚上/夜景",
    ),
    (
        "雨天室内",
        ["下雨", "雨天", "落雨", "淋雨", "室内", "避雨", "阴天", "雨小", "雨停了"],
        "雨天/室内",
    ),
    (
        "交通",
        ["怎么去", "怎么走", "交通", "高铁", "火车", "机场", "车站", "自驾",
         "班车", "路程", "坐车", "打车", "停车", "停车场", "车位"],
        "交通/到达方式",
    ),
    (
        "门票预约",
        ["门票", "票价", "多少钱", "收费", "预约", "免票", "贵不贵",
         "提前订", "开放时间", "几点开门", "几点关门"],
        "门票/预约",
    ),
    (
        "免费",
        ["免费", "不要钱", "不收费", "不用花钱", "免票", "免门票", "零元"],
        "免费",
    ),
    (
        "住宿",
        ["住宿", "民宿", "酒店", "过夜", "住一晚", "房间", "住哪", "住哪里",
         "订房", "大床房", "亲子房"],
        "住宿",
    ),
    (
        "美食",
        ["吃", "吃饭", "餐馆", "馆子", "饭店", "小吃", "美食", "好吃",
         "餐厅", "夜宵", "宵夜", "觅食", "下馆子", "推荐吃的", "正餐"],
        "吃饭/美食",
    ),
    (
        "老人轻松",
        ["老人", "爸妈", "长辈", "腿脚", "不方便", "轻松", "不累", "休闲",
         "走不动", "休闲游", "慢游"],
        "老人/轻松",
    ),
    (
        "传说故事",
        ["传说", "故事", "来历", "由来", "神话", "民间", "三小妖", "妖怪",
         "小妖", "讲古", "典故"],
        "传说/故事",
    ),
    (
        "地名打卡",
        ["钟楼", "县学塘", "蛟池塘", "打卡线", "地名", "街", "路线"],
        "三小妖地名/打卡线",
    ),
    (
        "行程安排",
        ["一日游", "一天", "两日游", "两天", "行程", "路线", "安排",
         "怎么玩", "周末", "规划", "几天", "玩几天"],
        "行程规划",
    ),
    (
        "卫生间",
        ["厕所", "洗手间", "卫生间", "上厕所", "找个厕所"],
        "卫生间",
    ),
    (
        "客服身份",
        ["真人", "客服", "你是谁", "ai", "机器人", "人工"],
        "客服身份",
    ),
]

# 不吃辣时，辣味店要降权，而不是直接排除（软匹配原则）。
SPICY_NEGATIVE = ["不吃辣", "吃不了辣", "不能吃辣", "怕辣", "清淡", "不辣", "微辣"]
SPICY_POSITIVE_TERMS = ["香辣", "麻辣", "重口", "辣得", "越辣", "辣卤", "辣味", "辣椒", "三头一掌"]

STOP_PREFIXES = ["请问", "麻烦", "帮我", "告诉我", "想问", "想问问", "问一下"]
STOP_SUFFIXES = ["谢谢", "一下", "呢", "吗", "呀", "啊", "吧"]

TRAD_TO_SIMP = str.maketrans({
    "這": "这", "個": "个", "們": "们", "麼": "么", "甚": "什", "裡": "里",
    "裏": "里", "臺": "台", "灣": "湾", "開": "开", "關": "关", "門": "门",
    "點": "点", "幾": "几", "塊": "块", "錢": "钱", "貴": "贵", "嗎": "吗",
    "呢": "呢", "還": "还", "沒": "没", "為": "为", "與": "与", "對": "对",
    "從": "从", "來": "来", "時": "时", "間": "间", "車": "车", "風": "风",
    "景": "景", "區": "区", "遊": "游", "龍": "龙", "廟": "庙", "歷": "历",
    "術": "术", "館": "馆", "飯": "饭", "廳": "厅", "麵": "面", "點": "点",
})


def normalize(text: str) -> str:
    """统一全角/大小写/标点，去掉空白，方便中文口语匹配。"""
    if not text:
        return ""
    s = unicodedata.normalize("NFKC", str(text)).lower().translate(TRAD_TO_SIMP)
    s = re.sub(r"[\s　]+", "", s)
    # 保留中文、字母、数字；标点全部去掉
    s = re.sub(r"[^0-9a-z㐀-鿿]+", "", s)
    for w in STOP_PREFIXES:
        s = s.replace(w, "")
    for w in STOP_SUFFIXES:
        if s.endswith(w):
            s = s[: -len(w)]
    return s


def tokenize(text: str) -> List[str]:
    """中文按字符二元组切，英文/数字按词切。

    不依赖 jieba 等第三方分词，保证任何机器 clone 下来就能跑。
    中文二元组对「江郎山」「性价比」「烂柯山」这类专名足够稳。
    """
    s = normalize(text)
    tokens: List[str] = []
    for run in CJK_RE.findall(s):
        if len(run) == 1:
            tokens.append(run)
        else:
            tokens.extend(run[i : i + 2] for i in range(len(run) - 1))
    tokens.extend(WORD_RE.findall(s))
    return tokens


def bigrams(text: str) -> set:
    s = normalize(text)
    return {s[i : i + 2] for i in range(len(s) - 1)} if len(s) >= 2 else set()


def jaccard(a: set, b: set) -> float:
    if not a or not b:
        return 0.0
    return len(a & b) / len(a | b)


def contains_any(haystack: str, needles: Iterable[str]) -> List[str]:
    h = normalize(haystack)
    hits = []
    for n in needles:
        nn = normalize(n)
        if nn and nn in h and nn not in hits:
            hits.append(nn)
    return hits


# ---------------------------------------------------------------------------
# 2. Markdown / YAML frontmatter 读取
# ---------------------------------------------------------------------------
@dataclass
class Entry:
    eid: str
    title: str
    aliases: List[str]
    tags: List[str]
    area: str
    typ: str
    subtype: str
    price: str
    hours: str
    images: List[str]
    related: List[str]
    verified: str
    source: str
    summary: str
    body: str
    path: Path
    # 多图 / 视频宣传素材：每项 {type,path,poster?,caption?,role?}，没有就是 []。
    media: List[Dict[str, str]] = field(default_factory=list)
    extra: Dict[str, Any] = field(default_factory=dict)

    @property
    def blob(self) -> str:
        captions = " ".join(str(m.get("caption", "")) for m in self.media)
        return " ".join(
            [
                self.title,
                " ".join(self.aliases),
                " ".join(self.tags),
                self.area,
                self.subtype,
                self.price,
                self.hours,
                self.summary,
                captions,
                self.body,
            ]
        )


# 媒体角色排序：门头 → 环境 → 菜品 → 宣传片 → 其他；同角色图片在视频前。
MEDIA_ROLE_ORDER = {"门头": 0, "环境": 1, "菜品": 2, "宣传片": 3}


def sort_media(media: Sequence[Dict[str, str]]) -> List[Dict[str, str]]:
    """按角色稳定排序（不修改原列表）。"""
    def key(m: Dict[str, str]):
        role = MEDIA_ROLE_ORDER.get(str(m.get("role", "")), 4)
        kind = 1 if str(m.get("type", "")) == "video" else 0
        return (role, kind)

    return sorted([dict(m) for m in media if str(m.get("path", "")).strip()], key=key)


def _parse_list(val: str) -> List[str]:
    val = val.strip()
    if not val:
        return []
    if val.startswith("["):
        try:
            data = json.loads(val)
            if isinstance(data, list):
                return [str(x).strip() for x in data if str(x).strip()]
        except Exception:
            pass
        inner = val.strip("[]")
        return [x.strip().strip("'\"") for x in inner.split(",") if x.strip()]
    return [val.strip().strip("'\"")]


def _parse_media(val: str) -> List[Dict[str, str]]:
    """解析 media 行：只接受 JSON 数组（元素是对象），格式不对就当没有。

    示例：
        media: [{"type":"image","path":"assets/dishes/youzha.png","role":"菜品"}]
    视频必须带 poster；不合法项直接丢弃，绝不把不存在的路径带进数据。
    """
    val = val.strip()
    if not val.startswith("["):
        return []
    try:
        data = json.loads(val)
    except Exception:
        return []
    if not isinstance(data, list):
        return []
    out: List[Dict[str, str]] = []
    for item in data:
        if not isinstance(item, dict):
            continue
        kind = str(item.get("type", "")).strip().lower()
        path = str(item.get("path", "")).strip()
        if kind not in ("image", "video") or not path:
            continue
        row: Dict[str, str] = {"type": kind, "path": path}
        for key in ("poster", "caption", "role"):
            value = str(item.get(key, "")).strip()
            if value:
                row[key] = value
        if kind == "video" and not row.get("poster"):
            # 视频没封面会在客户端显示黑块，宁可不收。
            continue
        out.append(row)
    return out


def _parse_frontmatter(text: str) -> Tuple[Dict[str, Any], str]:
    if not text.startswith("---"):
        return {}, text
    end = text.find("\n---", 3)
    if end < 0:
        return {}, text
    fm = text[3:end].strip("\n")
    body = text[end + 4 :].lstrip("\n")
    data: Dict[str, Any] = {}
    for line in fm.splitlines():
        if not line.strip() or line.lstrip().startswith("#") or ":" not in line:
            continue
        key, _, val = line.partition(":")
        key = key.strip()
        val = val.strip()
        if key == "media":
            data[key] = _parse_media(val)
        elif val.startswith("["):
            data[key] = _parse_list(val)
        elif val.lower() in ("true", "false"):
            data[key] = val.lower() == "true"
        elif val in ("''", '""'):
            data[key] = ""
        else:
            data[key] = val.strip("'\"")
    return data, body


def load_vault(vault_dir: Optional[Path] = None) -> List[Entry]:
    root = Path(__file__).resolve().parent
    vault = Path(vault_dir) if vault_dir else root / "vault"
    entries: List[Entry] = []
    for md in sorted(vault.rglob("*.md")):
        if "_templates" in md.parts or md.name.lower() == "readme.md":
            continue
        text = md.read_text(encoding="utf-8")
        fm, body = _parse_frontmatter(text)
        if not fm.get("id") and not fm.get("title"):
            continue
        eid = str(fm.get("id") or md.stem)
        entries.append(
            Entry(
                eid=eid,
                title=str(fm.get("title") or md.stem),
                aliases=[str(x) for x in fm.get("aliases", [])],
                tags=[str(x) for x in fm.get("tags", [])],
                area=str(fm.get("area", "")),
                typ=str(fm.get("type", "")),
                subtype=str(fm.get("subtype", "")),
                price=str(fm.get("price", "")),
                hours=str(fm.get("hours", "")),
                images=[str(x) for x in fm.get("images", [])],
                related=[str(x) for x in fm.get("related", [])],
                verified=str(fm.get("verified", "")),
                source=str(fm.get("source", "")),
                summary=str(fm.get("summary", "")).strip(),
                body=body.strip(),
                path=md,
                media=sort_media(fm.get("media", [])),
                extra=fm,
            )
        )
    return entries


# ---------------------------------------------------------------------------
# 3. BM25
# ---------------------------------------------------------------------------
class BM25:
    def __init__(self, docs_tokens: Sequence[Sequence[str]], k1: float = 1.5, b: float = 0.75):
        self.k1 = k1
        self.b = b
        self.docs = docs_tokens
        self.N = len(docs_tokens)
        self.avgdl = (sum(len(d) for d in docs_tokens) / self.N) if self.N else 1.0
        self.df: Dict[str, int] = {}
        for d in docs_tokens:
            for t in set(d):
                self.df[t] = self.df.get(t, 0) + 1
        self.idf = {
            t: math.log(1 + (self.N - df + 0.5) / (df + 0.5)) for t, df in self.df.items()
        }

    def score(self, qterms: Dict[str, float], idx: int) -> float:
        doc = self.docs[idx]
        dl = len(doc)
        if dl == 0:
            return 0.0
        tf: Dict[str, int] = {}
        for t in doc:
            tf[t] = tf.get(t, 0) + 1
        s = 0.0
        for term, qwt in qterms.items():
            f = tf.get(term, 0)
            if not f:
                continue
            idf = self.idf.get(term, 0.0)
            denom = f + self.k1 * (1 - self.b + self.b * dl / self.avgdl)
            s += qwt * idf * (f * (self.k1 + 1) / denom)
        return s


def _doc_tokens(e: Entry) -> List[str]:
    """字段加权：标题/别名/标签最重要，正文兜底。"""
    t: List[str] = []
    t += tokenize(e.title) * 6
    for a in e.aliases:
        t += tokenize(a) * 4
    for tag in e.tags:
        t += tokenize(tag) * 4
    t += tokenize(e.area) * 2
    t += tokenize(e.subtype) * 2
    t += tokenize(e.price)
    t += tokenize(e.hours)
    t += tokenize(e.summary) * 2
    t += tokenize(e.body)
    return t


# ---------------------------------------------------------------------------
# 4. 软匹配检索
# ---------------------------------------------------------------------------
@dataclass
class Candidate:
    entry: Entry
    score: float
    bm25: float
    fuzzy: float
    concept: float
    prior: float
    penalty: float
    name_bonus: float
    matched_concepts: List[str]
    reasons: List[str]

    def as_dict(self) -> Dict[str, Any]:
        return {
            "id": self.entry.eid,
            "title": self.entry.title,
            "type": self.entry.typ,
            "score": round(self.score, 4),
            "bm25": round(self.bm25, 4),
            "fuzzy": round(self.fuzzy, 4),
            "concept": round(self.concept, 4),
            "prior": round(self.prior, 4),
            "penalty": round(self.penalty, 4),
            "name_bonus": round(self.name_bonus, 4),
            "matched_concepts": self.matched_concepts,
            "reasons": self.reasons,
            "path": str(self.entry.path),
        }


class Retriever:
    def __init__(self, entries: Sequence[Entry]):
        self.entries = list(entries)
        self.docs = [_doc_tokens(e) for e in self.entries]
        self.bm25 = BM25(self.docs)

    # ---- 查询侧 ----
    def query_info(self, query: str) -> Dict[str, Any]:
        qn = normalize(query)
        matched: List[Tuple[str, List[str], str]] = []
        for name, terms, desc in CONCEPTS:
            hits = contains_any(qn, terms)
            if hits:
                # 「不吃辣」时不要再把「辣」当成正向推荐概念。
                if name == "辣" and any(x in qn for x in [normalize(v) for v in SPICY_NEGATIVE]):
                    continue
                matched.append((name, hits, desc))
        # 原始词 + 概念名扩展
        qterms: Dict[str, float] = {}
        for tok in tokenize(qn):
            qterms[tok] = qterms.get(tok, 0.0) + 1.0
        for name, _hits, _desc in matched:
            for tok in tokenize(name):
                qterms[tok] = qterms.get(tok, 0.0) + 0.8
        return {"normalized": qn, "concepts": matched, "qterms": qterms}

    def retrieve(self, query: str, k: int = 6) -> List[Candidate]:
        info = self.query_info(query)
        qn: str = info["normalized"]
        matched = info["concepts"]
        qterms: Dict[str, float] = info["qterms"]
        concept_names = [m[0] for m in matched]

        spicy_negative = any(normalize(v) in qn for v in SPICY_NEGATIVE)
        exclude_food = any(x in qn for x in ["除了吃", "不是吃", "不吃东西", "不吃饭"])
        wants_attraction = any(x in qn for x in ["玩", "逛", "景点", "景区", "山", "古镇", "石窟", "庙", "街区", "公园", "避暑", "拍照", "溜达"])
        wants_food = any(x in qn for x in ["吃", "饭", "馆", "小吃", "夜宵", "宵夜", "美食", "特产", "伴手礼", "零食"])
        wants_legend = any(x in qn for x in ["传说", "故事", "来历", "由来", "小妖"])
        wants_faq = any(x in qn for x in ["怎么去", "交通", "停车", "门票", "票价", "几点", "多少钱", "预约", "住哪"])

        raw_bm25 = [self.bm25.score(qterms, i) for i in range(len(self.entries))]
        max_bm25 = max(raw_bm25) if raw_bm25 else 0.0

        out: List[Candidate] = []
        for i, e in enumerate(self.entries):
            bm = raw_bm25[i] / (raw_bm25[i] + 8.0) if raw_bm25[i] > 0 else 0.0
            if max_bm25 > 0 and raw_bm25[i] > 0:
                # 保留绝对强度，同时让真正的第一名有区分度
                bm = 0.65 * bm + 0.35 * (raw_bm25[i] / max_bm25)

            # 模糊：标题/别名
            fz = 0.0
            for name in [e.title] + e.aliases:
                nn = normalize(name)
                if len(nn) < 2 or not qn:
                    continue
                if nn in qn or qn in nn:
                    fz = max(fz, 1.0)
                else:
                    ratio = SequenceMatcher(None, qn, nn).ratio()
                    jac = jaccard(bigrams(qn), bigrams(nn))
                    fz = max(fz, 0.55 * ratio + 0.45 * jac)

            # 概念命中
            blob = normalize(e.blob)
            hit_concepts: List[str] = []
            concept_terms_hit: List[str] = []
            for name, _hits, _desc in matched:
                terms = [name] + [t for n2, ts, _ in CONCEPTS if n2 == name for t in ts]
                hs = contains_any(blob, terms)
                if hs:
                    hit_concepts.append(name)
                    concept_terms_hit.extend(hs[:2])
            concept_score = (len(hit_concepts) / len(matched)) if matched else 0.0

            # 类型先验（很小，只帮忙排序，不决定生死）
            prior = 0.0
            if wants_attraction and e.typ == "景点":
                prior += 0.06
            if wants_food and e.typ == "商家":
                prior += 0.06
            if wants_legend and e.typ == "传说":
                prior += 0.08
            if wants_faq and e.typ == "FAQ":
                prior += 0.05
            if "爬" in qn and ("山" in e.title or "山" in e.area):
                prior += 0.04
            if "免费" in qn and ("免费" in normalize(e.price) or "免费" in normalize(e.body)):
                prior += 0.05

            # 点名加成
            name_bonus = 0.0
            for name in [e.title] + e.aliases:
                nn = normalize(name)
                if len(nn) >= 2 and nn in qn:
                    name_bonus = max(name_bonus, 0.40 if name == e.title else 0.32)

            # 负向：不吃辣降权辣味店
            penalty = 0.0
            reasons: List[str] = []
            if spicy_negative:
                pos = sum(1 for t in SPICY_POSITIVE_TERMS if t in blob)
                neg = sum(1 for t in ["不辣", "不吃辣", "清淡", "微辣"] if t in blob)
                if pos > neg:
                    penalty += 0.22
                    reasons.append("负向：你在说不吃辣，这家辣味较强，已降权")
            if exclude_food:
                if e.typ == "商家" and not hit_concepts:
                    penalty += 0.08
                if any(x in normalize(e.subtype + e.title) for x in ["美食", "夜宵", "吃"]):
                    penalty += 0.18
                    reasons.append("负向：你说了「除了吃」，纯美食条目已降权")

            score = (
                0.34 * concept_score
                + 0.28 * bm
                + 0.14 * fz
                + 0.10 * min(prior, 0.12)
                + name_bonus
                - penalty
            )
            score = max(0.0, min(1.0, score))

            if hit_concepts:
                reasons.append("概念命中：" + "、".join(hit_concepts))
            if concept_terms_hit:
                reasons.append("词面依据：" + "、".join(concept_terms_hit[:6]))
            if bm > 0.15:
                reasons.append(f"正文词面相关 BM25={bm:.2f}")
            if fz > 0.45:
                reasons.append(f"标题/别名相似={fz:.2f}")
            if name_bonus > 0:
                reasons.append("问题里点名了这条")
            if prior > 0:
                reasons.append(f"类型/条件加成 +{min(prior, 0.12):.2f}")
            if not reasons:
                reasons.append("无直接词面重合：作为弱候选交给 AI 判断，不直接判死")

            out.append(
                Candidate(
                    entry=e,
                    score=score,
                    bm25=bm,
                    fuzzy=fz,
                    concept=concept_score,
                    prior=min(prior, 0.12),
                    penalty=penalty,
                    name_bonus=name_bonus,
                    matched_concepts=hit_concepts,
                    reasons=reasons,
                )
            )

        out.sort(key=lambda c: (-c.score, c.entry.eid))
        return out[:k]


# ---------------------------------------------------------------------------
# 5. 纯关键词基线（只用于评测对比，不参与线上回答）
# ---------------------------------------------------------------------------
def baseline_rank(entries: Sequence[Entry], query: str, k: int = 5) -> List[Tuple[Entry, int]]:
    """旧式硬关键词：问题必须完整包含标题/别名/标签才算命中。

    这就是「没说到原词就召回不了」的基线，用来证明软匹配的增量。
    """
    qn = normalize(query)
    scored: List[Tuple[Entry, int]] = []
    for e in entries:
        s = 0
        for name in [e.title] + e.aliases:
            nn = normalize(name)
            if len(nn) >= 2 and nn in qn:
                s += 2
        for tag in e.tags:
            nt = normalize(tag)
            if len(nt) >= 2 and nt in qn:
                s += 1
        if s > 0:
            scored.append((e, s))
    scored.sort(key=lambda x: (-x[1], x[0].eid))
    return scored[:k]


# ---------------------------------------------------------------------------
# 6. 离线模板回答（没有模型 / 模型失败时的可复现路径）
# ---------------------------------------------------------------------------
def _field_status(value: str, missing_words: Sequence[str] = ()) -> str:
    v = (value or "").strip()
    if not v:
        return "missing"
    if any(w in v for w in missing_words):
        return "unclear"
    return "ok"


def offline_answer(query: str, candidates: Sequence[Candidate]) -> Dict[str, Any]:
    """不调用模型，按候选资料拼一个诚实、带标注的回答。

    明确标注 mode=offline-template，绝不当成真实模型输出。
    """
    top = candidates[0] if candidates else None
    # 离线模板没有模型的理解力，阈值要比检索层更保守：低分噪声宁可说「没查到」。
    # 检索层本身仍然不设门槛，候选会完整交给真实模型判断。
    if top is None or top.score < 0.30:
        closest = "、".join(c.entry.title for c in candidates[:3]) if candidates else "无"
        return {
            "mode": "offline-template",
            "answer": (
                "我翻了资料库，没有找到足够相关的内容，不敢硬答。"
                f"最接近的候选是：{closest}，但只沾一点边，不能当成答案。"
                "你可以换个说法，或者直接问某个景点/店名。"
            ),
            "facts": [],
            "inferences": [],
            "missing": ["相关资料"],
            "used_entries": [],
            "confidence": "low",
            "offline": True,
        }

    # 推荐类问题：把前 2-3 个候选组合成一句自然回答
    picked: List[Candidate] = [top]
    if top.score >= 0.35:
        for c in candidates[1:3]:
            if c.score >= max(0.22, top.score - 0.20) and c.entry.typ == top.entry.typ:
                picked.append(c)

    facts: List[Dict[str, str]] = []
    inferences: List[Dict[str, str]] = []
    missing: List[str] = []

    parts: List[str] = []
    if len(picked) == 1:
        parts.append(f"按资料库，先推荐「{top.entry.title}」。")
    else:
        names = "」「".join(c.entry.title for c in picked)
        parts.append(f"按资料库，可以看这几处：「{names}」。")

    for c in picked:
        e = c.entry
        if e.summary:
            parts.append(e.summary.rstrip("。") + "。")
            facts.append({"claim": e.summary.rstrip("。"), "source": e.eid})
        if e.tags:
            parts.append("标签写的是：" + "、".join(e.tags) + "。")
            facts.append({"claim": "标签：" + "、".join(e.tags), "source": e.eid})
        if e.area:
            parts.append(f"位置在{e.area}。")
            facts.append({"claim": f"位置：{e.area}", "source": e.eid})

        price_state = _field_status(e.price, ["以", "未提供", "未核实", "公告", "为准"])
        hours_state = _field_status(e.hours, ["以", "未提供", "未核实", "公告", "为准"])
        if price_state == "ok":
            parts.append(f"价格：{e.price}。")
            facts.append({"claim": f"价格：{e.price}", "source": e.eid})
        else:
            missing.append("明确价格")
        if hours_state == "ok":
            parts.append(f"营业/开放：{e.hours}。")
            facts.append({"claim": f"营业/开放：{e.hours}", "source": e.eid})
        else:
            missing.append("明确营业/开放时间")
        if e.images:
            facts.append({"claim": "有图片：" + "、".join(e.images), "source": e.eid})
        if e.media:
            facts.append({
                "claim": "有宣传素材：" + "、".join(
                    f"{m.get('role') or m.get('type')}（{m['path']}）" for m in e.media
                ),
                "source": e.eid,
            })

        # 推断：只从标签/正文已有信息往前推一步
        if "适合约会" in e.tags or "有情调" in e.tags:
            inferences.append({
                "claim": "适合小情侣安静坐一坐、慢慢吃",
                "basis": f"{e.eid} 的标签「{'、'.join(t for t in e.tags if t in ('有情调','适合约会'))}」",
            })
        elif "适合带娃" in e.tags:
            inferences.append({
                "claim": "带孩子去比较省心",
                "basis": f"{e.eid} 的标签「适合带娃」",
            })

    if picked:
        top_entry = picked[0].entry
        media_images = [m["path"] for m in top_entry.media if m.get("type") == "image"]
        if media_images:
            parts.append(f"\n\n![{top_entry.title}]({media_images[0]})\n\n")
        elif top_entry.images:
            parts.append(f"\n\n![{top_entry.title}]({top_entry.images[0]})\n\n")
        videos = [m for m in top_entry.media if m.get("type") == "video"]
        if videos:
            v = videos[0]
            label = v.get("caption") or "宣传片"
            # 视频不要伪装成图片；给可点击链接，封面图由客户端按 poster 渲染。
            parts.append(f"\n\n[▶ {label}]({v['path']})\n\n")

    # 多条候选常推出同一句结论，去重后再展示，避免「带孩子去比较省心」重复三遍
    uniq_inferences: List[Dict[str, str]] = []
    seen_claims = set()
    for item in inferences:
        if item["claim"] not in seen_claims:
            seen_claims.add(item["claim"])
            uniq_inferences.append(item)
    inferences = uniq_inferences

    if inferences:
        parts.append("这些是基于标签的合理推断：" + "；".join(x["claim"] for x in inferences) + "。")
    if missing:
        parts.append("资料里没有写死的：" + "、".join(sorted(set(missing))) + "，以官方/店家当天公告为准。")

    return {
        "mode": "offline-template",
        "answer": "".join(parts),
        "facts": facts,
        "inferences": inferences,
        "missing": sorted(set(missing)),
        "used_entries": [c.entry.eid for c in picked],
        "confidence": "medium" if top.score >= 0.35 else "low",
        "offline": True,
    }
