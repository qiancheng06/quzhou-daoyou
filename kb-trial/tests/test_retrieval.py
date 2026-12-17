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

import eval as evaluator  # noqa: E402
import kb  # noqa: E402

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


if __name__ == "__main__":
    unittest.main()
