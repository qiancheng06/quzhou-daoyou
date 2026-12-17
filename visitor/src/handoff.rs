/// 沿用三个转人工关键词。游客改口时，以最后一次提到的对象为准。
pub fn wants_human(text: &str) -> bool {
    let Some(pos) = ["人工", "真人", "找老板"]
        .into_iter()
        .filter_map(|word| text.rfind(word))
        .max()
    else {
        return false;
    };

    // 只看紧挨关键词的否定，例如「不要 + 帮我 + 转接到 + 人工」。
    // 整句搜索“不”会误伤「不需要发票，请转人工」。
    let prefix = strip_one(
        &text[..pos],
        &[
            "转接到",
            "转接给",
            "转接",
            "转到",
            "转给",
            "转",
            "联系",
            "找",
        ],
    );
    let prefix = strip_one(prefix, &["帮我", "给我"]);
    let prefix = prefix.strip_suffix('再').unwrap_or(prefix).trim_end();
    ![
        "不",
        "别",
        "不要",
        "不用",
        "不必",
        "不想",
        "不需要",
        "无需",
        "取消",
    ]
    .iter()
    .any(|word| prefix.ends_with(word))
}

fn strip_one<'a>(text: &'a str, suffixes: &[&str]) -> &'a str {
    let text = text.trim_end();
    suffixes
        .iter()
        .find_map(|suffix| text.strip_suffix(suffix))
        .unwrap_or(text)
        .trim_end()
}

#[cfg(test)]
mod tests {
    use super::wants_human;

    #[test]
    fn explicit_refusals_do_not_request_handoff() {
        for text in [
            "我不需要人工",
            "不用转人工客服了",
            "请不要帮我转接到真人",
            "暂时不想找老板",
            "先别给我转 人工",
            "不用再转接给人工了",
            "不转人工",
        ] {
            assert!(!wants_human(text), "{text}");
        }
    }

    #[test]
    fn keeps_requests_and_ignores_unrelated_negation() {
        for text in [
            "人工",
            "请转真人客服",
            "我要找老板",
            "能不能帮我转人工？",
            "不需要发票，请帮我转人工",
        ] {
            assert!(wants_human(text), "{text}");
        }
        assert!(!wants_human("江郎山怎么去？"));
    }

    #[test]
    fn last_request_wins_when_the_visitor_changes_their_mind() {
        assert!(wants_human("不用找老板，还是转人工吧"));
        assert!(!wants_human("帮我转人工，算了，不需要真人了"));
    }
}
