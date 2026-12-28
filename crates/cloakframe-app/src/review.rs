//! A saved session under review: its items in review order, each one's draft, and the renders
//! the decisions start. The session stays locked while open. One worker renders the accepted
//! jobs in order, and the window saves the session as it receives their results.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use cloakframe_core::item::{ItemId, ItemState, ReviewMode};
use cloakframe_core::mask::Overlay;
use cloakframe_engine::cancel::CancelToken;
use cloakframe_engine::events::Event;
use cloakframe_engine::media_processor::MediaProcessor;
use cloakframe_engine::review::{
    Action, ItemDecision, Rejection, ReviewDecisions, apply_while_rendering, rebind_settings,
};
use cloakframe_engine::run::{
    Failure as ItemFailure, FailureKind, ItemOutcome, ItemProcessor, Job, JobItem, start_under,
};
use cloakframe_engine::session::{
    Session, SessionError, SessionId, SessionItem, SessionLock, StoredMedia,
};
use cloakframe_engine::startup;
use eframe::egui;

use crate::draft::Draft;
use crate::queue;
use crate::run::{Failure, Folders, RunOptions, processor};
use crate::settings::{Method, Settings};
use crate::tools::Tools;
use crate::wording::RunNote;

/// Where an item stands in this review.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Waiting,
    /// Its source changed or is gone since analysis, which no decision gets past.
    Changed,
    Rendering,
    Saved(PathBuf),
    Refused(Rejection),
    /// The render failed or was cancelled; the item stays in the session to decide again.
    Failed(ItemFailure),
    Cancelled,
}

enum Rendered {
    Outcome(Box<ItemOutcome>),
    Failed(ItemId, ItemFailure),
}

pub struct Review {
    pub id: SessionId,
    /// Taken when the last item is saved, so the session can be removed.
    lock: Option<SessionLock>,
    pub session: Session,
    /// The items in review order; saved ones stay listed, the session no longer holds them.
    pub order: Vec<SessionItem>,
    pub status: BTreeMap<ItemId, Status>,
    /// The action each item was last decided with, to decide again under another name.
    actions: BTreeMap<ItemId, Action>,
    pub drafts: BTreeMap<ItemId, Draft>,
    pub options: RunOptions,
    /// The session does not say what its run processed with (the CLI made it), so the main
    /// screen's settings are used and the engine refuses what they do not match.
    pub options_guessed: bool,
    tools: Tools,
    records_dir: PathBuf,
    overlay: Option<Arc<Overlay>>,
    processor: Arc<MediaProcessor>,
    jobs: Option<mpsc::Sender<(JobItem, Arc<MediaProcessor>)>>,
    worker: Option<JoinHandle<()>>,
    rendered: mpsc::Receiver<Rendered>,
    /// Only successful renders replace the pending entries in the results view.
    pub(crate) published: Vec<ItemOutcome>,
    cancel: CancelToken,
    pub problems: Vec<RunNote>,
}

#[derive(Debug)]
pub enum OpenError {
    Session(SessionError),
    Processor(Failure),
    Thread(std::io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Session(e) => e.fmt(f),
            Self::Processor(Failure::Other(e)) => f.write_str(e),
            Self::Processor(e) => write!(f, "{e:?}"),
            Self::Thread(e) => e.fmt(f),
        }
    }
}

impl Review {
    pub fn open(
        id: SessionId,
        folders: &Folders,
        tools: &Tools,
        settings: &Settings,
        ctx: &egui::Context,
    ) -> Result<Self, OpenError> {
        let store = folders.sessions().ok_or_else(|| {
            OpenError::Session(SessionError::Io(std::io::Error::other(
                "no app data folder",
            )))
        })?;
        let lock = store.lock(&id).map_err(OpenError::Session)?;
        let session = store.load(&id).map_err(OpenError::Session)?;
        let stored = session
            .options
            .clone()
            .and_then(|v| serde_json::from_value::<RunOptions>(v).ok());
        let options_guessed = stored.is_none();
        let options = stored.unwrap_or_else(|| RunOptions::of(settings));
        let records_dir = store.records_dir(&id);
        let processor = Arc::new(
            processor(&options, tools, records_dir.clone()).map_err(OpenError::Processor)?,
        );
        let overlay = processor.photo().settings().overlay.clone().map(Arc::new);
        let (jobs, incoming) = mpsc::channel::<(JobItem, Arc<MediaProcessor>)>();
        let (send, rendered) = mpsc::channel();
        let cancel = CancelToken::new();
        let (token, repaint) = (cancel.clone(), ctx.clone());
        let worker = std::thread::Builder::new()
            .name("cloakframe-app-review".into())
            .spawn(move || {
                for (job, renderer) in incoming {
                    let item = job.id;
                    let done = render(job, &renderer, &token).map_or_else(
                        |e| Rendered::Failed(item, e),
                        |o| Rendered::Outcome(Box::new(o)),
                    );
                    if send.send(done).is_err() {
                        return;
                    }
                    repaint.request_repaint();
                }
            })
            .map_err(OpenError::Thread)?;
        let order: Vec<SessionItem> = queue::order(&session.items)
            .into_iter()
            .map(|i| session.items[i].clone())
            .collect();
        let status = order
            .iter()
            .map(|i| {
                let status = if i.source_unchanged() {
                    Status::Waiting
                } else {
                    Status::Changed
                };
                (i.item, status)
            })
            .collect();
        let drafts = order.iter().map(|i| (i.item, Draft::new(i))).collect();
        Ok(Self {
            id,
            lock: Some(lock),
            session,
            order,
            status,
            actions: BTreeMap::new(),
            drafts,
            options,
            options_guessed,
            tools: tools.clone(),
            records_dir,
            overlay,
            processor,
            jobs: Some(jobs),
            worker: Some(worker),
            rendered,
            published: Vec::new(),
            cancel,
            problems: Vec::new(),
        })
    }

    pub fn overlay(&self) -> Option<Arc<Overlay>> {
        self.overlay.clone()
    }

    pub fn can_edit_style(&self) -> bool {
        !self.options_guessed && !self.is_rendering() && !self.session.items.is_empty()
    }

    /// Updates the session's rendering mask style without re-running detection, rebinding pending
    /// items' settings digests and saving the updated session options.
    pub fn update_style(&mut self, mut options: RunOptions) -> Result<bool, Failure> {
        if !self.can_edit_style() {
            return Ok(false);
        }
        // Keep detection and encoding settings locked to the analyzed session.
        options.faces = self.options.faces;
        options.plates = self.options.plates;
        options.advanced = self.options.advanced;
        // The image file can have changed behind the same path.
        if options == self.options && options.method != Method::Image {
            return Ok(false);
        }
        let next_processor = Arc::new(processor(&options, &self.tools, self.records_dir.clone())?);
        // A style change must not silently accept a different analysis or output policy.
        for item in &self.session.items {
            let key = item.revision.key();
            let current = self.processor.review_fingerprint(&item.input, key.settings);
            if current.settings != key.settings || current.models != key.models {
                return Err(Failure::Other(Rejection::SettingsChanged.to_string()));
            }
        }
        if !rebind_settings(&mut self.session, |input| next_processor.fingerprint(input)) {
            return Err(Failure::Other(
                "review settings cannot be updated because models differ".into(),
            ));
        }
        self.overlay = next_processor
            .photo()
            .settings()
            .overlay
            .clone()
            .map(Arc::new);
        self.processor = next_processor;
        self.options = options;
        self.session.options = serde_json::to_value(&self.options).ok();
        self.save();
        Ok(true)
    }

    /// The session's current record of the item; `None` once it is saved.
    pub fn item(&self, item: ItemId) -> Option<&SessionItem> {
        self.session.items.iter().find(|i| i.item == item)
    }

    pub fn status(&self, item: ItemId) -> &Status {
        self.status.get(&item).unwrap_or(&Status::Waiting)
    }

    pub fn last_action(&self, item: ItemId) -> Option<Action> {
        self.actions.get(&item).copied()
    }

    pub fn is_rendering(&self) -> bool {
        self.status.values().any(|s| *s == Status::Rendering)
    }

    /// Whether any still-open item in this session has unapproved edits in memory.
    pub fn has_unsaved_edits(&self) -> bool {
        self.drafts
            .iter()
            .any(|(&item, draft)| self.is_open(item) && draft.is_dirty())
    }

    /// Whether the item can be decided now.
    pub fn is_open(&self, item: ItemId) -> bool {
        self.item(item).is_some()
            && matches!(
                self.status(item),
                Status::Waiting | Status::Refused(_) | Status::Failed(_) | Status::Cancelled
            )
    }

    /// A failed, cancelled or refused decision needs an individual retry, even when
    /// the detector reported no problems.
    pub(crate) fn is_ready(&self, item: &SessionItem) -> bool {
        matches!(self.status(item.item), Status::Waiting)
            && item.conflict.is_none()
            && self
                .drafts
                .get(&item.item)
                .is_some_and(|d| d.unresolved() == 0)
    }

    pub(crate) fn ready_count(&self) -> usize {
        self.session
            .items
            .iter()
            .filter(|item| self.is_ready(item))
            .count()
    }

    pub(crate) fn approve_ready(&mut self) {
        let decisions = self
            .session
            .items
            .iter()
            .filter(|item| self.is_ready(item))
            .map(|item| self.drafts[&item.item].decision(item, Action::Approve, None))
            .collect();
        self.submit(decisions);
    }

    /// Applies the item's draft as `action` and, if the engine accepts it, renders the item.
    pub fn decide(&mut self, item: ItemId, action: Action, rename_to: Option<String>) {
        if !self.is_open(item) {
            return;
        }
        let (Some(stored), Some(draft)) = (self.item(item), self.drafts.get(&item)) else {
            return;
        };
        let decision = draft.decision(stored, action, rename_to);
        self.submit(vec![decision]);
    }

    fn submit(&mut self, items: Vec<ItemDecision>) {
        for decision in &items {
            self.actions.insert(decision.item, decision.action);
        }
        let applied = apply_while_rendering(
            &mut self.session,
            &ReviewDecisions { items },
            self.processor.as_ref(),
            |item| matches!(self.status.get(&item), Some(Status::Rendering)),
        );
        for (item, rejection) in applied.rejected {
            self.status.insert(item, Status::Refused(rejection));
        }
        for job in applied.jobs {
            let item = job.id;
            self.status.insert(item, Status::Rendering);
            if !self
                .jobs
                .as_ref()
                .is_some_and(|jobs| jobs.send((job, Arc::clone(&self.processor))).is_ok())
            {
                self.status
                    .insert(item, Status::Failed(internal("the render thread ended")));
            }
        }
    }

    /// Takes the renders that ended since the last frame and saves the session after them.
    pub fn take(&mut self) -> bool {
        let mut any = false;
        loop {
            match self.rendered.try_recv() {
                Ok(rendered) => {
                    self.rendered_now(rendered);
                    any = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    for status in self
                        .status
                        .values_mut()
                        .filter(|s| **s == Status::Rendering)
                    {
                        *status = Status::Failed(internal("the render thread ended"));
                        any = true;
                    }
                    break;
                }
            }
        }
        if any {
            self.save();
        }
        any
    }

    /// Waits for every render in progress, for tests.
    pub fn wait(&mut self) {
        while self.is_rendering() {
            match self.rendered.recv() {
                Ok(rendered) => self.rendered_now(rendered),
                Err(_) => break,
            }
        }
        self.save();
    }

    fn rendered_now(&mut self, rendered: Rendered) {
        match rendered {
            Rendered::Outcome(outcome) => {
                let status = match outcome.state {
                    ItemState::Published(_) => {
                        self.session.items.retain(|i| i.item != outcome.item);
                        Status::Saved(outcome.destination.clone())
                    }
                    ItemState::Cancelled => Status::Cancelled,
                    _ => Status::Failed(
                        outcome
                            .failure
                            .clone()
                            .unwrap_or_else(|| internal("the item was not saved")),
                    ),
                };
                self.status.insert(outcome.item, status);
                if matches!(outcome.state, ItemState::Published(_)) {
                    self.published.push(*outcome);
                }
            }
            Rendered::Failed(item, e) => {
                self.status.insert(item, Status::Failed(e));
            }
        }
    }

    /// Stores what the session still holds; once it holds nothing, removes it.
    fn save(&mut self) {
        let result = if self.session.items.is_empty() {
            self.join_worker();
            self.lock.take().map_or(Ok(()), SessionLock::remove)
        } else {
            let lock = self.lock.as_mut().expect("a session with items is held");
            lock.save(&self.session)
                .and_then(|()| lock.prune(&self.session))
        };
        if let Err(e) = result {
            self.problems.push(RunNote::SessionNotSaved(e.to_string()));
        }
    }

    /// Stops the renders in progress; they end as failed and the items stay in the session.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    fn join_worker(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn is_done(&self) -> bool {
        self.session.items.is_empty()
    }

    pub fn position(&self, item: ItemId) -> Option<usize> {
        self.order.iter().position(|i| i.item == item)
    }

    /// The next item after `item`, in review order, that can still be decided.
    pub fn next_open(&self, item: ItemId) -> Option<ItemId> {
        let at = self.position(item)?;
        self.order[at + 1..]
            .iter()
            .chain(&self.order[..at])
            .map(|i| i.item)
            .find(|&i| self.is_open(i))
    }

    /// The processor the session's items render with, which also opens a video's preview.
    pub fn processor(&self) -> Arc<MediaProcessor> {
        Arc::clone(&self.processor)
    }

    pub fn is_video(&self, item: ItemId) -> bool {
        self.order
            .iter()
            .any(|i| i.item == item && matches!(i.media, StoredMedia::Video { .. }))
    }

    #[cfg(test)]
    pub(crate) fn hold_published_render(
        &mut self,
        outcome: ItemOutcome,
    ) -> (CancelToken, mpsc::Sender<()>, mpsc::Receiver<()>) {
        self.join_worker();
        let (release, gate) = mpsc::channel();
        let (send, rendered) = mpsc::channel();
        let (finished, done) = mpsc::channel();
        self.status.insert(outcome.item, Status::Rendering);
        self.rendered = rendered;
        self.worker = Some(std::thread::spawn(move || {
            if gate.recv_timeout(std::time::Duration::from_secs(5)).is_ok() {
                let _ = send.send(Rendered::Outcome(Box::new(outcome)));
                let _ = finished.send(());
            }
        }));
        (self.cancel.clone(), release, done)
    }
}

impl Drop for Review {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.join_worker();
        self.take();
    }
}

/// A failure of the review's own machinery rather than of the item.
fn internal(reason: impl Into<String>) -> ItemFailure {
    ItemFailure {
        kind: FailureKind::Other,
        reason: reason.into(),
    }
}

/// Renders one decided item as a run of its own. Reviewed items are not analyzed again, so no
/// model is loaded.
fn render(
    job: JobItem,
    processor: &Arc<MediaProcessor>,
    cancel: &CancelToken,
) -> Result<ItemOutcome, ItemFailure> {
    let started = startup::without_models().map_err(|e| internal(e.to_string()))?;
    let handle = start_under(
        Job {
            items: vec![job],
            review: ReviewMode::Required,
            workers: 1,
        },
        Arc::clone(processor),
        started.handle,
        cancel,
    )
    .map_err(|e| internal(e.to_string()))?;
    let mut report = None;
    for event in handle.events().iter() {
        if let Event::RunFinished(r) = event {
            report = Some(r);
        }
    }
    handle
        .finish()
        .or(report)
        .and_then(|r| r.items.into_iter().next())
        .ok_or_else(|| internal("the render ended without a report"))
}
