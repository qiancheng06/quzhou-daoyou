#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""标准库自检：知识条目完整性 + 软匹配召回 + 不编价格。

    cd kb-trial
    python3 -I -m unittest discover -s tests -v
"""

from __future__ import annotations

import json
import re
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
REPO = ROOT.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

import ai  # noqa: E402
import eval as evaluator  # noqa: E402
import kb  # noqa: E402
import validate_output  # noqa: E402

REQUIRED_FIELDS = [
    "id", "title", "aliases", "tags", "area", "type",
    "price", "hours", "images", "related", "verified", "source", "summary",
]


class VaultIntegrityTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.entries = kb.load_vault()
        cls.by_id = {e.eid: e for e in cls.entries}

    def test_entry_count_and_types(self):
        self.assertGreaterEqual(len(self.entries), 30)
        types = {e.typ for e in self.entries}
        self.assertTrue({"商家", "景点", "传说", "FAQ"} <= types)

    def test_required_frontmatter(self):
        for e in self.entries:
            missing = [f for f in REQUIRED_FIELDS if f not in e.extra]
            self.assertFalse(missing, f"{e.eid} 缺少字段 {missing}")
            self.assertTrue(e.title.strip(), f"{e.eid} title 为空")

    def test_ids_unique(self):
        ids = [e.eid for e in self.entries]
        self.assertEqual(len(ids), len(set(ids)), "存在重复 id")

    def test_related_ids_exist(self):
        for e in self.entries:
            for rid in e.related:
                self.assertIn(rid, self.by_id, f"{e.eid} 的 related 指向不存在的 {rid}")

    def test_image_paths_exist(self):
        for e in self.entries:
            for img in e.images:
                self.assertTrue(img.startswith("assets/"), f"{e.eid} 图片路径不规范：{img}")
                self.assertTrue((REPO / img).is_file(), f"{e.eid} 图片不存在：{img}")

    def test_media_paths_exist_and_video_has_poster(self):
        with_media = 0
        for e in self.entries:
            self.assertEqual(e.media, kb.sort_media(e.media), f"{e.eid} media 未按角色排序")
            for m in e.media:
                with_media += 1
                self.assertIn(m["type"], ("image", "video"), f"{e.eid} 媒体类型非法：{m}")
                self.assertTrue(m["path"].startswith("assets/"), f"{e.eid} 媒体路径不规范：{m}")
                self.assertTrue((REPO / m["path"]).is_file(), f"{e.eid} 媒体不存在：{m['path']}")
                if m["type"] == "video":
                    self.assertTrue(m.get("poster"), f"{e.eid} 视频缺封面：{m}")
                    self.assertTrue((REPO / m["poster"]).is_file(), f"{e.eid} 封面不存在：{m['poster']}")
        self.assertGreaterEqual(with_media, 2, "至少应有一条带多图/视频的条目")
        self.assertTrue(any(not e.media for e in self.entries), "旧条目无 media 应保持为空")

    def test_bad_media_is_dropped(self):
        # 视频没封面 / 路径为空 / 类型非法：解析层直接丢弃，不把坏数据带进检索。
        raw = ('[{"type":"video","path":"assets/media/x.mp4"},'
               '{"type":"image","path":""},{"type":"audio","path":"assets/a.mp3"},'
               '{"type":"image","path":"assets/dishes/shiliu.png","role":"菜品"}]')
        rows = kb._parse_media(raw)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["path"], "assets/dishes/shiliu.png")


class SoftMatchTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.entries = kb.load_vault()
        cls.retriever = kb.Retriever(cls.entries)
        cls.questions = json.loads((ROOT / "eval" / "questions.json").read_text(encoding="utf-8"))

    def test_all_questions_hit_top5(self):
        for q in self.questions:
            ids = [c.entry.eid for c in self.retriever.retrieve(q["question"], k=5)]
            self.assertTrue(set(ids) & set(q["expected"]), f"{q['id']} 未召回：{q['question']} -> {ids}")

    def test_at_least_10_paraphrases_miss_baseline(self):
        misses = 0
        for q in self.questions:
            if q.get("subset") != "paraphrase":
                continue
            base_ids = [e.eid for e, _ in kb.baseline_rank(self.entries, q["question"], k=5)]
            if not set(base_ids) & set(q["expected"]):
                misses += 1
        self.assertGreaterEqual(misses, 10, f"只有 {misses} 条改写题基线召回不到")

    def test_always_returns_candidates_without_keyword(self):
        # 不含任何条目原词也能拿到候选和分数，不设硬门槛
        cands = self.retriever.retrieve("今天心情不错随便转转", k=5)
        self.assertEqual(len(cands), 5)
        for c in cands:
            self.assertGreaterEqual(c.score, 0.0)
        self.assertTrue(any(c.reasons for c in cands), "候选应带命中理由")

    def test_offline_says_unknown_for_unrelated(self):
        question = "量子计算机怎么造"
        cands = self.retriever.retrieve(question, k=5)
        result = kb.offline_answer(question, cands)
        self.assertEqual(result["used_entries"], [])
        self.assertIn("没有找到", result["answer"])

    def test_offline_does_not_invent_price(self):
        question = "江郎山门票多少钱"
        cands = self.retriever.retrieve(question, k=5)
        result = kb.offline_answer(question, cands)
        self.assertIn("明确价格", result["missing"])
        self.assertFalse(re.search(r"\d+\s*元", result["answer"]), result["answer"])
        self.assertTrue(("没有" in result["answer"]) or ("没写" in result["answer"]))


class ProviderConfigTest(unittest.TestCase):
    def setUp(self):
        self.cfg = {
            "providers": {
                "offline": {"name": "offline", "api_style": "offline"},
                "p": {
                    "name": "测试平台",
                    "base_url": "https://example.com",
                    "base_url_env": "TEST_BASE",
                    "model": "m1",
                    "api_key_env": "TEST_KEY",
                    "api_style": "openai",
                },
                "noauth": {
                    "name": "无鉴权",
                    "base_url": "http://127.0.0.1:1/v1",
                    "model": "local",
                    "api_key_env": "",
                    "api_style": "openai",
                },
            },
            "local": {"provider": "p", "overrides": {}},
        }

    def test_registry_has_expected_platforms(self):
        cfg = ai.load_config()
        for name in ("offline", "deepseek", "openai", "ollama", "custom", "gateway"):
            self.assertIn(name, cfg["providers"])

    def test_env_key_and_url_building(self):
        p = ai.resolve_provider("p", self.cfg, env={"TEST_KEY": "secret"})
        self.assertEqual(p["api_key"], "secret")
        self.assertEqual(ai._openai_url("https://api.deepseek.com"), "https://api.deepseek.com/v1/chat/completions")
        self.assertEqual(ai._openai_url("http://127.0.0.1:11434/v1"), "http://127.0.0.1:11434/v1/chat/completions")

    def test_missing_key_is_reported_without_value(self):
        with self.assertRaises(ai.ProviderError) as ctx:
            ai.resolve_provider("p", self.cfg, env={})
        self.assertIn("TEST_KEY", str(ctx.exception))
        self.assertNotIn("secret", str(ctx.exception))

    def test_local_override_and_env_precedence(self):
        cfg = dict(self.cfg)
        cfg["local"] = {
            "provider": "p",
            "overrides": {"p": {"base_url": "https://override.example/v1", "model": "m2"}},
        }
        p = ai.resolve_provider("p", cfg, env={"TEST_KEY": "k"})
        self.assertEqual(p["base_url"], "https://override.example/v1")
        self.assertEqual(p["model"], "m2")
        p2 = ai.resolve_provider(
            "p", cfg, env={"TEST_KEY": "k", "TEST_BASE": "https://env.example/v1"}
        )
        # 环境变量优先级最高，能临时顶掉 local.json 覆盖，不动任何文件
        self.assertEqual(p2["base_url"], "https://env.example/v1")

    def test_noauth_platform_allows_empty_key(self):
        p = ai.resolve_provider("noauth", self.cfg, env={})
        self.assertEqual(p["api_key"], "")

    def test_unknown_provider_lists_choices(self):
        with self.assertRaises(ai.ProviderError) as ctx:
            ai.resolve_provider("nope", self.cfg, env={})
        self.assertIn("可选", str(ctx.exception))


class ValidateOutputTest(unittest.TestCase):
    def _card(self, **overrides):
        card = {
            "id": "qingwei",
            "title": "清味私房菜",
            "type": "商家",
            "area": "柯城区",
            "summary": "衢州菜",
            "price": "",
            "hours": "",
            "images": ["assets/dishes/santouyizhang.png"],
            "media": [
                {"type": "image", "path": "assets/dishes/santouyizhang.png",
                 "poster": "", "caption": "三头一掌", "role": "菜品"},
                {"type": "video", "path": "assets/media/demo-qingwei.mp4",
                 "poster": "assets/dishes/santouyizhang.png", "caption": "占位", "role": "宣传片"},
            ],
        }
        card.update(overrides)
        return card

    def _payload(self, **overrides):
        data = {
            "answer": "推荐清味私房菜。",
            "facts": [{"claim": "招牌三头一掌", "source": "qingwei"}],
            "inferences": [{"claim": "适合小聚", "basis": "标签适合约会"}],
            "missing": ["明确价格"],
            "used_entries": ["qingwei"],
            "confidence": "medium",
            "cards": [self._card()],
        }
        data.update(overrides)
        return data

    def test_valid_payload_passes(self):
        errors, _ = validate_output.validate_payload(self._payload(), check_paths=True)
        self.assertEqual(errors, [])

    def test_video_without_poster_fails(self):
        data = self._payload()
        data["cards"][0]["media"][1].pop("poster")
        errors, _ = validate_output.validate_payload(data)
        self.assertTrue(any("poster" in e for e in errors), errors)

    def test_missing_sections_fail(self):
        data = self._payload()
        data.pop("facts")
        data.pop("cards")
        errors, _ = validate_output.validate_payload(data)
        self.assertTrue(any(e.startswith("facts") for e in errors), errors)

    def test_bad_image_path_detected(self):
        data = self._payload()
        data["cards"][0]["images"] = ["assets/dishes/not-exist.png"]
        errors, _ = validate_output.validate_payload(data, check_paths=True)
        self.assertTrue(any("不存在" in e for e in errors), errors)

    def test_extracts_raw_from_ask_output(self):
        raw = json.dumps(self._payload(), ensure_ascii=False)
        errors, _ = validate_output.validate_payload(
            validate_output.extract_payload({"result": {"raw": raw}})
        )
        self.assertEqual(errors, [])


if __name__ == "__main__":
    unittest.main()
