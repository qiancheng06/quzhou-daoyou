//! 游客端按会话拉取人工回复。每次拉取无论成败都要通知主线程。

use sanguai_infrastructure::api_contract::VisitorMessagesResponse;
use sanguai_infrastructure::http_client::VisitorClient;
use std::collections::HashMap;
use std::sync::mpsc::Sender;

pub enum Update {
    RequestFailed,
    Messages(Result<VisitorMessagesResponse, String>),
}

/// 后台线程把每个请求的结果交回主线程，包括超时和连接错误。
pub fn fetch_replies(
    client: &VisitorClient,
    jobs: Vec<(String, u64)>,
    tx: Sender<(String, Update)>,
) {
    for (id, after) in jobs {
        let result = client.visitor_messages(&id, after);
        if tx.send((id, Update::Messages(result))).is_err() {
            break;
        }
    }
}

#[derive(Default)]
pub struct ReplyPolls {
    sessions: HashMap<String, Cursor>,
}

struct Cursor {
    after: u64,
    in_flight: bool,
}

impl ReplyPolls {
    pub fn contains(&self, session: &str) -> bool {
        self.sessions.contains_key(session)
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// 转人工请求和紧接着的首次拉取共用一个占位，避免定时轮询也从 0 开始拉。
    pub fn start(&mut self, session: &str) {
        self.sessions.insert(
            session.to_owned(),
            Cursor {
                after: 0,
                in_flight: true,
            },
        );
    }

    pub fn ready_jobs(&mut self) -> Vec<(String, u64)> {
        self.sessions
            .iter_mut()
            .filter(|(_, cursor)| !cursor.in_flight)
            .map(|(id, cursor)| {
                cursor.in_flight = true;
                (id.clone(), cursor.after)
            })
            .collect()
    }

    /// 拉取失败保留游标，下一轮重试。未能转人工时允许游客重新发起请求。
    pub fn finish(&mut self, session: &str, update: Update) -> Option<VisitorMessagesResponse> {
        let cursor = self.sessions.get_mut(session)?;
        cursor.in_flight = false;
        match update {
            Update::RequestFailed => {
                self.sessions.remove(session);
                None
            }
            Update::Messages(Err(_)) => None,
            Update::Messages(Ok(reply)) => {
                if reply.state == "closed" {
                    self.sessions.remove(session);
                } else {
                    cursor.after = reply.next_after;
                }
                Some(reply)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: &str, next_after: u64, state: &str) -> Update {
        Update::Messages(Ok(VisitorMessagesResponse {
            session_id: id.into(),
            state: state.into(),
            messages: vec![],
            next_after,
        }))
    }

    #[test]
    fn retry_keeps_the_cursor_and_closed_sessions_stop() {
        let mut polls = ReplyPolls::default();
        polls.start("a");
        assert!(polls.ready_jobs().is_empty()); // 首次拉取仍在进行
        polls.finish("a", reply("a", 3, "human"));
        for _ in 0..2 {
            assert_eq!(polls.ready_jobs(), [("a".to_string(), 3)]);
            assert!(polls.ready_jobs().is_empty());
            assert!(polls
                .finish("a", Update::Messages(Err("断线".into())))
                .is_none());
        }
        assert_eq!(polls.ready_jobs(), [("a".to_string(), 3)]);
        polls.finish("a", reply("a", 4, "human"));
        assert_eq!(polls.ready_jobs(), [("a".to_string(), 4)]);
        assert!(polls.finish("a", reply("a", 5, "closed")).is_some());
        assert!(polls.is_empty());
    }

    #[test]
    fn failed_first_fetch_retries_without_reposting_or_unlocking_other_sessions() {
        let mut polls = ReplyPolls::default();
        polls.start("a");
        polls.start("b");
        polls.finish("a", Update::Messages(Err("超时".into())));
        assert!(polls.contains("a"));
        assert_eq!(polls.ready_jobs(), [("a".to_string(), 0)]);
        polls.finish("b", Update::RequestFailed);
        assert!(!polls.contains("b"));
        assert!(polls.ready_jobs().is_empty());
    }

    #[test]
    fn dropped_connection_still_reports_completion_and_resumes_from_last_reply() {
        use sanguai_infrastructure::ConnConfig;
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = VisitorClient::new(&ConnConfig {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            ..Default::default()
        });
        let server = std::thread::spawn(move || {
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let request = lines.next().unwrap().unwrap();
                assert!(request.starts_with("GET /v1/visitor/messages?session_key=a&after=3 "));
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                if attempt == 0 {
                    continue; // 收到请求后断开，不返回 HTTP 响应
                }
                let body = r#"{"session_id":"a","state":"human","next_after":4,"messages":[{"session_id":"a","seq":4,"text":"您好","created_ms":1}]}"#;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let mut polls = ReplyPolls::default();
        polls.start("a");
        polls.finish("a", reply("a", 3, "human"));
        let mut fetch = || {
            let (tx, rx) = std::sync::mpsc::channel();
            fetch_replies(&client, polls.ready_jobs(), tx);
            let (id, update) = rx.recv().expect("断线也要返回结果");
            polls.finish(&id, update)
        };
        assert!(fetch().is_none());
        let recovered = fetch().expect("恢复连接后应收到回复");
        assert_eq!(recovered.messages[0].seq, 4);
        assert_eq!(polls.ready_jobs(), [("a".to_string(), 4)]);
        server.join().unwrap();
    }
}
