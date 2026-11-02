//! Scheduling between the MCP pipe and the editor window.
//!
//! Calls that only read state or stop work (`status`, `list_folders`, `cancel_export`) go straight to the
//! window, so they answer even while a long job runs. Everything else takes a turn, one at a time and in
//! arrival order: the editor is one window with one selected photo, so two edits must never overlap.
//!
//! A turn is only given back when the window has answered (or was reloaded), even if the caller already
//! stopped waiting. Otherwise the next call would start on top of work that is still running. A caller that
//! left before its turn came is skipped, so nobody's abandoned request runs later.
//!
//! The window is behind a trait so the scheduling can be tested without the editor.
use super::{bridge_log, wire};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    io::{Error, Result},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex as AsyncMutex, oneshot},
    time::timeout,
};

/// Where requests go. The app implements it with a Tauri event to the main window.
pub trait Window: Send + Sync + 'static {
    /// Hand one request to the editor window. Err when there is no window to receive it.
    fn deliver(&self, request: Value) -> Result<()>;
}

#[derive(Clone, Copy)]
pub struct Limits {
    /// How long `status` and the other immediate calls may wait for the window.
    pub immediate: Duration,
    /// How long a call may wait for its turn behind other work.
    pub turn: Duration,
    /// How long to wait for the window to register itself after the editor starts.
    pub startup: Duration,
    /// How long the window may take for one operation.
    pub budget: fn(&str) -> Duration,
}

impl Limits {
    pub fn production() -> Self {
        Self {
            immediate: Duration::from_secs(8),
            turn: Duration::from_secs(120),
            startup: Duration::from_secs(90),
            budget: |op| Duration::from_secs(wire::op_timeout(op)),
        }
    }
}

struct Running {
    call: String,
    op: String,
    since: Instant,
    budget: Duration,
}

pub struct Core<W: Window> {
    window: W,
    limits: Limits,
    ready: AtomicBool,
    session: Mutex<Option<String>>,
    pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    queue: AsyncMutex<()>,
    running: Mutex<Option<Running>>,
    waiting: AtomicUsize,
}

fn code(name: &str, text: impl std::fmt::Display) -> Error {
    Error::other(format!("[{name}] {text}"))
}

fn reloaded() -> Value {
    json!({"error": "[ui_reloaded] The editor window was reloaded while this was running. Check the state and retry."})
}

impl<W: Window> Core<W> {
    pub fn new(window: W, limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            window,
            limits,
            ready: AtomicBool::new(false),
            session: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            queue: AsyncMutex::new(()),
            running: Mutex::new(None),
            waiting: AtomicUsize::new(0),
        })
    }

    /// The editor window announces itself. A new session id means the page was reloaded: whatever it was
    /// asked before is gone, so those callers get an answer now instead of waiting for a timeout.
    pub fn register(&self, session: &str) {
        let changed = {
            let mut current = self.session.lock().unwrap();
            let changed = current.as_deref().is_some_and(|old| old != session);
            *current = Some(session.to_string());
            changed
        };
        self.ready.store(true, Ordering::SeqCst);
        if changed {
            let dropped: Vec<_> = self.pending.lock().unwrap().drain().collect();
            bridge_log::editor(&format!("editor window reloaded; {} request(s) in flight were lost", dropped.len()));
            for (_, tx) in dropped {
                let _ = tx.send(reloaded());
            }
        }
    }

    /// The window's answer to a request.
    pub fn reply(&self, id: &str, result: Value) {
        let waiting = self.pending.lock().unwrap().remove(id);
        match waiting {
            Some(tx) => {
                let _ = tx.send(result);
            }
            None => bridge_log::editor(&format!("reply {id} ignored: nobody is waiting for it any more")),
        }
    }

    /// What the bridge is doing, for `status`.
    pub fn snapshot(&self) -> Value {
        let running = self.running.lock().unwrap().as_ref().map(|r| {
            json!({
                "op": r.op,
                "call": r.call,
                "for_s": r.since.elapsed().as_secs(),
                "overdue": r.since.elapsed() > r.budget,
            })
        });
        json!({
            "protocol": wire::PROTOCOL,
            "running": running,
            "queued": self.waiting.load(Ordering::SeqCst),
        })
    }

    fn describe_running(&self) -> String {
        match self.running.lock().unwrap().as_ref() {
            Some(r) => format!("{} (call {}) for {} s{}", r.op, r.call, r.since.elapsed().as_secs(),
                if r.since.elapsed() > r.budget { ", past its time limit and still not answered" } else { "" }),
            None => "nothing visible".to_string(),
        }
    }

    pub async fn run(self: &Arc<Self>, op: &str, call: &str, args: Map<String, Value>) -> Result<Value> {
        self.wait_ready(call, op).await?;
        if wire::is_immediate(op) {
            let mut reply = self.exchange(op, call, args, self.limits.immediate).await?;
            if op == "status" && reply.is_object() {
                reply["bridge"] = self.snapshot();
            }
            return Ok(reply);
        }
        let (tx, rx) = oneshot::channel();
        let me = Arc::clone(self);
        let (op_owned, call_owned) = (op.to_string(), call.to_string());
        tokio::spawn(async move { me.take_turn(op_owned, call_owned, args, tx).await });
        let patience = self.limits.turn + (self.limits.budget)(op);
        match timeout(patience, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(code("internal", "the bridge dropped this call")),
            Err(_) => {
                let doing = self.describe_running();
                bridge_log::editor(&format!("{call} {op} gave up waiting for its turn; editor is busy with {doing}"));
                Err(code("busy", format!("The editor is still busy with {doing}. Retry when it finishes (status shows it).")))
            }
        }
    }

    async fn wait_ready(&self, call: &str, op: &str) -> Result<()> {
        if self.ready.load(Ordering::SeqCst) {
            return Ok(());
        }
        bridge_log::editor(&format!("{call} {op} waiting for the editor window to register"));
        let started = Instant::now();
        while !self.ready.load(Ordering::SeqCst) {
            if started.elapsed() > self.limits.startup {
                return Err(code(
                    "ui_not_ready",
                    format!("The editor window did not register with the bridge in {} s; it may still be starting or failed to load.", self.limits.startup.as_secs()),
                ));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    fn send(&self, op: &str, call: &str, args: Map<String, Value>) -> Result<(String, oneshot::Receiver<Value>)> {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), tx);
        if let Err(e) = self.window.deliver(json!({"id": id, "op": op, "call": call, "args": args})) {
            self.pending.lock().unwrap().remove(&id);
            return Err(code("ui_not_responding", format!("cannot reach the editor window: {e}")));
        }
        Ok((id, rx))
    }

    async fn exchange(&self, op: &str, call: &str, args: Map<String, Value>, limit: Duration) -> Result<Value> {
        let (id, rx) = self.send(op, call, args)?;
        match timeout(limit, rx).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Ok(reloaded()),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                bridge_log::editor(&format!("{call} {op} no answer from the window in {} s", limit.as_secs()));
                Err(code(
                    "ui_not_responding",
                    format!("The editor window did not answer in {} s. It may be frozen or still loading.", limit.as_secs()),
                ))
            }
        }
    }

    async fn take_turn(self: Arc<Self>, op: String, call: String, args: Map<String, Value>, tx: oneshot::Sender<Result<Value>>) {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let turn = self.queue.lock().await;
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        if tx.is_closed() {
            bridge_log::editor(&format!("{call} {op} skipped: the caller stopped waiting before its turn"));
            return;
        }
        let budget = (self.limits.budget)(&op);
        *self.running.lock().unwrap() = Some(Running {
            call: call.clone(),
            op: op.clone(),
            since: Instant::now(),
            budget,
        });
        match self.send(&op, &call, args) {
            Err(e) => {
                let _ = tx.send(Err(e));
            }
            Ok((_, mut reply)) => match timeout(budget, &mut reply).await {
                Ok(Ok(value)) => {
                    let _ = tx.send(Ok(value));
                }
                Ok(Err(_)) => {
                    let _ = tx.send(Ok(reloaded()));
                }
                Err(_) => {
                    bridge_log::editor(&format!(
                        "{call} {op} TIMEOUT after {} s; the turn stays closed until the window answers or reloads",
                        budget.as_secs()
                    ));
                    let _ = tx.send(Err(code(
                        "ui_not_responding",
                        format!("The editor did not finish {op} in {} s. Its work may still be running: check status before retrying.", budget.as_secs()),
                    )));
                    // The window may still be working: nobody else touches the editor until it says so.
                    match reply.await {
                        Ok(_) => bridge_log::editor(&format!("{call} {op} answered late; the editor is free again")),
                        Err(_) => bridge_log::editor(&format!("{call} {op} abandoned because the window reloaded")),
                    }
                }
            },
        }
        *self.running.lock().unwrap() = None;
        drop(turn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::mpsc;

    struct Fake(mpsc::UnboundedSender<Value>);
    impl Window for Fake {
        fn deliver(&self, request: Value) -> Result<()> {
            self.0.send(request).map_err(|_| Error::other("no window"))
        }
    }

    /// How long the fake editor takes per operation, in ms. `hang` never answers.
    fn delay(op: &str) -> Option<u64> {
        match op {
            "status" | "list_folders" | "cancel_export" => Some(5),
            "slow" => Some(400),
            "quick" => Some(60),
            "hang" => None,
            _ => Some(30),
        }
    }

    fn tiny(op: &str) -> Duration {
        match op {
            "overrun" => Duration::from_millis(100),
            _ => Duration::from_secs(5),
        }
    }

    struct Rig {
        core: Arc<Core<Fake>>,
        started: Arc<Mutex<Vec<(String, Instant)>>>,
        finished: Arc<Mutex<Vec<(String, Instant)>>>,
        peak: Arc<AtomicUsize>,
    }

    /// A core wired to a fake editor that answers after `delay`, and records what it saw.
    fn rig(limits: Limits) -> Rig {
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
        let core = Core::new(Fake(tx), limits);
        core.register("window-1");
        let started = Arc::new(Mutex::new(Vec::new()));
        let finished = Arc::new(Mutex::new(Vec::new()));
        let peak = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let (c, s, f, p) = (core.clone(), started.clone(), finished.clone(), peak.clone());
        tokio::spawn(async move {
            while let Some(request) = rx.recv().await {
                let (c, s, f, p, active) = (c.clone(), s.clone(), f.clone(), p.clone(), active.clone());
                tokio::spawn(async move {
                    let op = request["op"].as_str().unwrap().to_string();
                    let id = request["id"].as_str().unwrap().to_string();
                    let queued = !wire::is_immediate(&op);
                    if queued {
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        p.fetch_max(now, Ordering::SeqCst);
                    }
                    s.lock().unwrap().push((op.clone(), Instant::now()));
                    let Some(ms) = delay(&op) else { return };
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    f.lock().unwrap().push((op.clone(), Instant::now()));
                    if queued {
                        active.fetch_sub(1, Ordering::SeqCst);
                    }
                    c.reply(&id, json!({"ok": true, "op": op}));
                });
            }
        });
        Rig { core, started, finished, peak }
    }

    fn limits() -> Limits {
        Limits {
            immediate: Duration::from_millis(300),
            turn: Duration::from_millis(500),
            startup: Duration::from_millis(150),
            budget: tiny,
        }
    }

    fn no_args() -> Map<String, Value> {
        Map::new()
    }

    #[tokio::test]
    async fn status_answers_while_a_long_job_runs() {
        let rig = rig(limits());
        let core = rig.core.clone();
        let long = tokio::spawn(async move { core.run("slow", "c1", no_args()).await });
        tokio::time::sleep(Duration::from_millis(60)).await;
        let began = Instant::now();
        let status = rig.core.run("status", "c2", no_args()).await.unwrap();
        assert!(began.elapsed() < Duration::from_millis(150), "status waited {:?}", began.elapsed());
        assert_eq!(status["bridge"]["running"]["op"], "slow");
        assert!(long.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn queued_calls_never_overlap_and_keep_their_order() {
        let rig = rig(limits());
        let mut jobs = Vec::new();
        for n in 0..5 {
            let core = rig.core.clone();
            jobs.push(tokio::spawn(async move { core.run("quick", &format!("c{n}"), no_args()).await }));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        for job in jobs {
            assert!(job.await.unwrap().is_ok());
        }
        assert_eq!(rig.peak.load(Ordering::SeqCst), 1, "two operations reached the editor at once");
        assert_eq!(rig.finished.lock().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn work_that_overran_keeps_the_turn_until_the_window_answers() {
        // "overrun" has a 100 ms budget but the editor needs 400 ms.
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
        let core = Core::new(Fake(tx), limits());
        core.register("window-1");
        let log: Arc<Mutex<Vec<(String, Instant)>>> = Arc::new(Mutex::new(Vec::new()));
        let (c, l) = (core.clone(), log.clone());
        tokio::spawn(async move {
            while let Some(request) = rx.recv().await {
                let (c, l) = (c.clone(), l.clone());
                tokio::spawn(async move {
                    let op = request["op"].as_str().unwrap().to_string();
                    l.lock().unwrap().push((format!("start {op}"), Instant::now()));
                    tokio::time::sleep(Duration::from_millis(if op == "overrun" { 400 } else { 20 })).await;
                    l.lock().unwrap().push((format!("end {op}"), Instant::now()));
                    c.reply(request["id"].as_str().unwrap(), json!({"ok": true}));
                });
            }
        });
        let first = core.run("overrun", "a", no_args()).await;
        let message = first.unwrap_err().to_string();
        assert!(message.contains("[ui_not_responding]"), "{message}");
        // The caller was told, but the editor is still busy: the next call must wait for it.
        let second = core.run("quick", "b", no_args()).await;
        assert!(second.is_ok());
        let log = log.lock().unwrap();
        let end_a = log.iter().find(|(n, _)| n == "end overrun").unwrap().1;
        let start_b = log.iter().find(|(n, _)| n == "start quick").unwrap().1;
        assert!(start_b >= end_a, "the next call started while the first was still running");
    }

    #[tokio::test]
    async fn a_caller_that_left_is_skipped() {
        let rig = rig(limits());
        let core = rig.core.clone();
        let blocker = tokio::spawn(async move { core.run("slow", "a", no_args()).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        // The second caller gives up (its future is dropped) while the long job still holds the editor.
        let core = rig.core.clone();
        let waiter = tokio::time::timeout(Duration::from_millis(80), core.run("quick", "b", no_args())).await;
        assert!(waiter.is_err(), "the second call should still be waiting behind the long job");
        blocker.await.unwrap().unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let seen: Vec<String> = rig.started.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(seen, vec!["slow".to_string()], "an abandoned call reached the editor: {seen:?}");
    }

    #[tokio::test]
    async fn a_reloaded_window_answers_what_was_in_flight() {
        let rig = rig(limits());
        let core = rig.core.clone();
        let stuck = tokio::spawn(async move { core.run("hang", "a", no_args()).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        rig.core.register("window-2");
        let result = stuck.await.unwrap().unwrap();
        assert!(result["error"].as_str().unwrap().contains("[ui_reloaded]"), "{result}");
        // And the editor is usable again.
        assert!(rig.core.run("quick", "b", no_args()).await.is_ok());
    }

    #[tokio::test]
    async fn no_window_gives_a_clear_error() {
        let (tx, _rx) = mpsc::unbounded_channel::<Value>();
        let core = Core::new(Fake(tx), limits());
        let message = core.run("quick", "a", no_args()).await.unwrap_err().to_string();
        assert!(message.contains("[ui_not_ready]"), "{message}");
    }

    #[tokio::test]
    async fn a_silent_window_fails_immediate_calls_quickly() {
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
        let core = Core::new(Fake(tx), limits());
        core.register("window-1");
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let began = Instant::now();
        let message = core.run("status", "a", no_args()).await.unwrap_err().to_string();
        assert!(message.contains("[ui_not_responding]"), "{message}");
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn a_window_that_cannot_be_reached_is_reported() {
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        let core = Core::new(Fake(tx), limits());
        core.register("window-1");
        drop(rx);
        let message = core.run("quick", "a", no_args()).await.unwrap_err().to_string();
        assert!(message.contains("[ui_not_responding]"), "{message}");
    }
}
