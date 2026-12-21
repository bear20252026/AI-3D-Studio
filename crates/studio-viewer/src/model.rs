//! 观察窗口的“最新值”邮箱：有界、慢消费者可跳过旧展示帧。
//!
//! 对应 `docs/M1-RUST.md` §三与 M1-05 订阅协议：状态 / 帧 / 故障各自只保留
//! 最新一条；尚未被 UI 取走就被覆盖的旧条目计入 `skipped`，但不会阻塞或堆积。

use std::sync::Mutex;

use studio_protocol::{
    FrameEvent, SessionSnapshot, SubscribeFaultEvent, SubscriptionEvent, SubscriptionEventEnvelope,
};

#[derive(Debug, Clone)]
struct Slot<T> {
    value: Option<T>,
    rev: u64,
    delivered_rev: u64,
    unconsumed: bool,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self { value: None, rev: 0, delivered_rev: 0, unconsumed: false }
    }
}



impl<T: Clone> Slot<T> {
    fn publish(&mut self, value: T, skipped: &mut u64) {
        if self.unconsumed {
            *skipped += 1;
        }
        self.value = Some(value);
        self.rev += 1;
        self.unconsumed = true;
    }

    fn take(&mut self) -> Option<T> {
        if !self.unconsumed {
            return None;
        }
        self.unconsumed = false;
        self.delivered_rev = self.rev;
        self.value.clone()
    }
}

/// 一次 UI 取走的三类最新值（各自可能为 `None`）。
#[derive(Debug, Clone, Default)]
pub struct LatestUpdates {
    pub state: Option<SessionSnapshot>,
    pub frame: Option<FrameEvent>,
    pub fault: Option<SubscribeFaultEvent>,
}

#[derive(Debug)]
struct Inner {
    state: Slot<SessionSnapshot>,
    frame: Slot<FrameEvent>,
    fault: Slot<SubscribeFaultEvent>,
    received: u64,
    skipped: u64,
    state_events: u64,
    frame_events: u64,
    fault_events: u64,
    last_seq: u64,
    out_of_order: u64,
    closed: Option<String>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            state: Slot::default(),
            frame: Slot::default(),
            fault: Slot::default(),
            received: 0,
            skipped: 0,
            state_events: 0,
            frame_events: 0,
            fault_events: 0,
            last_seq: 0,
            out_of_order: 0,
            closed: None,
        }
    }
}

/// 线程安全的最新值邮箱。
#[derive(Debug, Default)]
pub struct LatestMailbox {
    inner: Mutex<Inner>,
}

/// 邮箱统计快照（metrics / UI 展示）。
#[derive(Debug, Clone, Default)]
pub struct MailboxStats {
    pub received: u64,
    pub skipped: u64,
    pub state_events: u64,
    pub frame_events: u64,
    pub fault_events: u64,
    pub last_seq: u64,
    pub out_of_order: u64,
    pub closed: Option<String>,
}

impl LatestMailbox {
    pub fn new() -> Self {
        Self::default()
    }

    /// 握手响应中 `subscribe.latest` 的初始快照。
    pub fn seed_state(&self, snapshot: SessionSnapshot) {
        let mut inner = self.inner.lock().unwrap();
        let mut skipped = inner.skipped;
        inner.state.publish(snapshot, &mut skipped);
        inner.skipped = skipped;
    }

    /// 发布一条订阅事件（由后台读线程调用）。不阻塞、不保留旧条目。
    pub fn publish(&self, envelope: SubscriptionEventEnvelope) {
        let mut inner = self.inner.lock().unwrap();
        inner.received += 1;
        if envelope.seq <= inner.last_seq {
            inner.out_of_order += 1;
        }
        inner.last_seq = inner.last_seq.max(envelope.seq);
        // 先释放借用，便于分别更新字段。
        let SubscriptionEventEnvelope { event, .. } = envelope;
        match event {
            SubscriptionEvent::State(s) => {
                inner.state_events += 1;
                let mut skipped = inner.skipped;
                inner.state.publish(s.snapshot, &mut skipped);
                inner.skipped = skipped;
            }
            SubscriptionEvent::Frame(f) => {
                inner.frame_events += 1;
                if let Some(snapshot) = f.snapshot.clone() {
                    let mut skipped = inner.skipped;
                    inner.state.publish(snapshot, &mut skipped);
                    inner.skipped = skipped;
                    inner.state_events += 1;
                }
                let mut skipped = inner.skipped;
                inner.frame.publish(f, &mut skipped);
                inner.skipped = skipped;
            }
            SubscriptionEvent::Fault(f) => {
                inner.fault_events += 1;
                let mut skipped = inner.skipped;
                inner.fault.publish(f, &mut skipped);
                inner.skipped = skipped;
            }
        }
    }

    /// UI 取走当前最新值；连续调用第二次在无新事件时返回全 `None`。
    pub fn take_latest(&self) -> LatestUpdates {
        let mut inner = self.inner.lock().unwrap();
        LatestUpdates {
            state: inner.state.take(),
            frame: inner.frame.take(),
            fault: inner.fault.take(),
        }
    }

    /// 最近一次已发布的状态（不消费未读标记；供断开重连时恢复展示）。
    pub fn peek_state(&self) -> Option<SessionSnapshot> {
        self.inner.lock().unwrap().state.value.clone()
    }

    /// 最近一次已发布的帧引用。
    pub fn peek_frame(&self) -> Option<FrameEvent> {
        self.inner.lock().unwrap().frame.value.clone()
    }

    /// 最近一次故障。
    pub fn peek_fault(&self) -> Option<SubscribeFaultEvent> {
        self.inner.lock().unwrap().fault.value.clone()
    }

    /// 标记读线程退出原因（仅首次写入生效）。
    pub fn close(&self, reason: impl Into<String>) {
        let mut inner = self.inner.lock().unwrap();
        if inner.closed.is_none() {
            inner.closed = Some(reason.into());
        }
    }

    pub fn is_closed(&self) -> bool {
        self.inner.lock().unwrap().closed.is_some()
    }

    pub fn stats(&self) -> MailboxStats {
        let inner = self.inner.lock().unwrap();
        MailboxStats {
            received: inner.received,
            skipped: inner.skipped,
            state_events: inner.state_events,
            frame_events: inner.frame_events,
            fault_events: inner.fault_events,
            last_seq: inner.last_seq,
            out_of_order: inner.out_of_order,
            closed: inner.closed.clone(),
        }
    }
}