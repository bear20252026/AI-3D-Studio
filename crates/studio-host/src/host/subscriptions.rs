//! 观察订阅注册表：最新值语义、有界队列与慢消费者丢弃策略。
//!
//! - 订阅连接在 `subscribe` 后收到 `SubscribeResult`，随后接收服务端推送的
//!   `SubscriptionEventEnvelope`（`state` / `frame` / `fault` 主题）。
//! - 慢消费者：有界队列满时丢弃旧状态 / 旧帧事件，**不阻塞**模拟、命令处理与
//!   其他观察者；故障事件尽力推送，队列满则丢弃并记录。
//! - 连接断开即退订；任务结果按请求完整留存，不依赖订阅是否在线。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::mpsc;

use studio_protocol::{
    ErrorBody, FrameEvent, SessionSnapshot, SnapshotEvent, SubscribeFaultEvent, Topic,
    SubscriptionEvent, SubscriptionEventEnvelope,
};

use super::time::now_rfc3339;

/// 每个订阅的事件队列上限。
pub const SUB_QUEUE_CAPACITY: usize = 16;

/// 一条观察订阅。
#[derive(Debug)]
pub struct Subscription {
    pub id: String,
    pub topics: Vec<Topic>,
    pub tx: mpsc::Sender<SubscriptionEventEnvelope>,
    seq: AtomicU64,
}

impl Subscription {
    fn has_topic(&self, topic: Topic) -> bool {
        self.topics.contains(&topic)
    }

    fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// 订阅注册表（按订阅 ID 索引）。
#[derive(Debug, Default)]
pub struct Subscriptions {
    inner: Mutex<HashMap<String, Arc<Subscription>>>,
    delivered: AtomicU64,
    dropped_slow: AtomicU64,
    dropped_by_topic: AtomicU64,
}

impl Subscriptions {
    /// 注册一条订阅，返回订阅句柄与事件接收通道。
    pub fn register(
        self: &Arc<Self>,
        id: String,
        topics: Vec<Topic>,
    ) -> (Arc<Subscription>, mpsc::Receiver<SubscriptionEventEnvelope>) {
        let (tx, rx) = mpsc::channel(SUB_QUEUE_CAPACITY);
        let sub = Arc::new(Subscription {
            id: id.clone(),
            topics,
            tx,
            seq: AtomicU64::new(0),
        });
        self.inner.lock().unwrap().insert(id, sub.clone());
        (sub, rx)
    }

    /// 退订（连接断开时调用）。
    pub fn unregister(&self, id: &str) {
        self.inner.lock().unwrap().remove(id);
    }

    /// 当前订阅数。
    pub fn count(&self) -> usize {
        self.inner.lock().unwrap().len()
    }

    /// 推送统计（M2 慢消费者语义埋点）。
    pub fn stats(&self) -> (usize, u64, u64, u64) {
        (
            self.count(),
            self.delivered.load(Ordering::Relaxed),
            self.dropped_slow.load(Ordering::Relaxed),
            self.dropped_by_topic.load(Ordering::Relaxed),
        )
    }

    /// 推送最新快照（`state` 主题）。
    pub fn publish_snapshot(&self, snapshot: &SessionSnapshot) {
        let event = SubscriptionEvent::State(SnapshotEvent {
            snapshot: snapshot.clone(),
        });
        self.broadcast(Topic::State, event, |sub| sub.has_topic(Topic::State));
    }

    /// 推送最新帧引用（`frame` 主题）。
    pub fn publish_frame(&self, frame: &FrameEvent) {
        let event = SubscriptionEvent::Frame(frame.clone());
        self.broadcast(Topic::Frame, event, |sub| sub.has_topic(Topic::Frame));
    }

    /// 推送故障通知（`fault` 主题）。
    pub fn publish_fault(&self, session_id: &str, generation: u32, error: ErrorBody) {
        let event = SubscriptionEvent::Fault(SubscribeFaultEvent {
            session_id: session_id.to_string(),
            generation,
            error,
        });
        self.broadcast(Topic::Fault, event, |sub| sub.has_topic(Topic::Fault));
    }

    fn broadcast<F>(&self, topic: Topic, event: SubscriptionEvent, matches: F)
    where
        F: Fn(&Subscription) -> bool,
    {
        let subs: Vec<Arc<Subscription>> = self
            .inner
            .lock()
            .unwrap()
            .values()
            .filter(|s| matches(s.as_ref()))
            .cloned()
            .collect();
        for sub in subs {
            let envelope = SubscriptionEventEnvelope {
                subscription_id: sub.id.clone(),
                seq: sub.next_seq(),
                at: now_rfc3339(),
                event: event.clone(),
            };
            // 有界队列：慢消费者满则丢弃（最新值语义），不阻塞服务端。
            match sub.tx.try_send(envelope) {
                Ok(()) => {
                    self.delivered.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {
                    self.dropped_slow.fetch_add(1, Ordering::Relaxed);
                    if topic == Topic::Fault {
                        self.dropped_by_topic.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }
}
