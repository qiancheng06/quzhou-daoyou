//! 客服会话与订单的状态机（P2-18 上提）。
//!
//! 转人工会话与订单的**状态、合法迁移白名单**是纯业务规则，
//! 唯一真源原本长在 infrastructure 的 `api_contract` 里，domain /
//! application 对客服与计费一无所知（P0-4 / P0-5 / P1-11 的共同根因）。
//! 这里把规则本体上提到 domain；`infrastructure` 只保留错误码翻译
//! （`SessionState::illegal` 仍在 api_contract，因为要构造 `ApiError`）。
//!
//! 序列化形态保持 `snake_case` 不变，磁盘上已落库的 JSON 读取不受影响。

use serde::{Deserialize, Serialize};

/// 会话状态机（转人工）：`bot → waiting_human → human → closed`。
/// 只允许白名单里的迁移，其余一律由 infrastructure 翻成
/// [`sanguai_infrastructure::api_contract::code::HANDOFF_ILLEGAL_STATE`]。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// 机器人自动答复中。
    Bot,
    /// 访客已请求人工，排队等客服接单。
    WaitingHuman,
    /// 已有客服接单，人工对话中。
    Human,
    /// 已结束（客服结束或访客离开）。
    Closed,
}

impl SessionState {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionState::Bot => "bot",
            SessionState::WaitingHuman => "waiting_human",
            SessionState::Human => "human",
            SessionState::Closed => "closed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bot" => Some(SessionState::Bot),
            "waiting_human" => Some(SessionState::WaitingHuman),
            "human" => Some(SessionState::Human),
            "closed" => Some(SessionState::Closed),
            _ => None,
        }
    }

    /// 合法迁移白名单（**唯一真源**，文档与实现都指这里）。
    ///
    /// * bot → waiting_human（访客点「转人工」）
    /// * waiting_human → human（客服接单）
    /// * waiting_human → closed（访客取消 / 队列超时放弃）
    /// * human → closed（客服结束 / 访客离开）
    /// * human → waiting_human（客服掉线或超时，自动回队列）
    pub fn transition_allowed(from: SessionState, to: SessionState) -> bool {
        matches!(
            (from, to),
            (SessionState::Bot, SessionState::WaitingHuman)
                | (SessionState::WaitingHuman, SessionState::Human)
                | (SessionState::WaitingHuman, SessionState::Closed)
                | (SessionState::Human, SessionState::Closed)
                | (SessionState::Human, SessionState::WaitingHuman)
        )
    }
}

/// 订单状态机：`pending → paid → refunded`，或 `pending → cancelled`。
/// 重复支付（已 paid 再打 mock-pay）按**幂等成功**处理，不是非法迁移。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Pending,
    Paid,
    Refunded,
    Cancelled,
}

impl OrderState {
    pub fn as_str(self) -> &'static str {
        match self {
            OrderState::Pending => "pending",
            OrderState::Paid => "paid",
            OrderState::Refunded => "refunded",
            OrderState::Cancelled => "cancelled",
        }
    }

    pub fn transition_allowed(from: OrderState, to: OrderState) -> bool {
        matches!(
            (from, to),
            (OrderState::Pending, OrderState::Paid)
                | (OrderState::Pending, OrderState::Cancelled)
                | (OrderState::Paid, OrderState::Refunded)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_transition_whitelist() {
        assert!(SessionState::transition_allowed(
            SessionState::Bot,
            SessionState::WaitingHuman
        ));
        assert!(SessionState::transition_allowed(
            SessionState::Human,
            SessionState::WaitingHuman
        ));
        assert!(!SessionState::transition_allowed(
            SessionState::Bot,
            SessionState::Human
        ));
        assert!(!SessionState::transition_allowed(
            SessionState::Closed,
            SessionState::Bot
        ));
    }

    #[test]
    fn session_roundtrip_serde() {
        let s = SessionState::WaitingHuman;
        assert_eq!(serde_json::to_string(&s).unwrap(), "\"waiting_human\"");
        assert_eq!(SessionState::parse("waiting_human"), Some(s));
    }

    #[test]
    fn order_transition_whitelist() {
        assert!(OrderState::transition_allowed(
            OrderState::Pending,
            OrderState::Paid
        ));
        assert!(OrderState::transition_allowed(
            OrderState::Paid,
            OrderState::Refunded
        ));
        assert!(!OrderState::transition_allowed(
            OrderState::Paid,
            OrderState::Cancelled
        ));
    }
}
