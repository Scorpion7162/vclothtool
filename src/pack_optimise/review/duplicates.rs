use super::{Report, Review, Studio, merges};
use crate::audit;
use crate::project::Project;
use gpui::{AppContext, Context};
use std::sync::Arc;

struct Resource {
    source: String,
    original: [u8; 32],
    copy: bool,
    proposed: [u8; 32],
}

pub(super) struct Projection {
    original: Arc<Project>,
    resources: Arc<Vec<Resource>>,
    result: Option<anyhow::Result<usize>>,
    request: Arc<()>,
}

#[derive(Clone)]
pub(super) struct Inputs {
    original: Arc<Project>,
    resources: Arc<Vec<Resource>>,
    protected: std::collections::BTreeSet<usize>,
}

impl Inputs {
    pub(super) fn compute(
        self,
        index: usize,
        texture: usize,
        pairs: &[[usize; 2]],
    ) -> anyhow::Result<(merges::Plan, super::super::choices::Choices)> {
        let digests = self
            .resources
            .iter()
            .map(|r| (r.source.as_str(), r.original))
            .collect();
        let plan = merges::select(
            &self.original,
            digests,
            self.protected,
            index,
            texture,
            pairs,
        )?;
        let choices = super::super::choices::Choices::build(
            &self.original.items,
            &plan,
            self.resources
                .iter()
                .map(|r| (&r.source, r.original, r.copy)),
        );
        Ok((plan, choices))
    }
}

impl Projection {
    pub(super) fn inputs(&self, plan: &merges::Plan) -> Inputs {
        Inputs {
            original: self.original.clone(),
            resources: self.resources.clone(),
            protected: plan.protected(),
        }
    }

    pub(super) fn new(project: &Project, plan: &merges::Plan, report: &Report) -> Self {
        let original = Arc::new(project.clone());
        let resources = report
            .files
            .iter()
            .map(|f| Resource {
                source: f.source.clone(),
                original: f.original_digest,
                copy: f.copy.is_some(),
                proposed: f.staged_digest.unwrap_or(f.original_digest),
            })
            .collect::<Vec<_>>();
        // The initial review is built on the optimisation worker.
        let result = if !plan.rows.is_empty() && report.duplicate_rows_before.is_some() {
            Some(
                audit::projected_duplicates(
                    &plan.items,
                    resources.iter().map(|f| (f.source.as_str(), f.proposed)),
                )
                .map(|rows| rows.len()),
            )
        } else {
            report
                .duplicate_rows_after
                .as_ref()
                .map(|rows| Ok(rows.len()))
        };
        Self {
            original,
            resources: Arc::new(resources),
            result,
            request: Arc::new(()),
        }
    }
    pub(super) fn label(&self, r: &Report) -> String {
        let Some(before) = &r.duplicate_rows_before else {
            return "Exact duplicates   Unavailable".into();
        };
        let after = match &self.result {
            Some(Ok(n)) => n.to_string(),
            Some(Err(_)) => "Unavailable".into(),
            None => "…".into(),
        };
        format!("Exact duplicates   {} → {after}", before.len())
    }
    pub(super) fn hint(&self, r: &Report) -> String {
        if let Some(e) = &r.duplicate_check_error {
            return e.clone();
        }
        if let Some(Err(e)) = &self.result {
            return format!("{e:#}");
        }
        format!(
            "{} resources, {} proposed copies. Counts redundant garment rows in the same gender before and after your choices. Matching output alone never authorises a merge.",
            r.files.len(),
            r.changed
        )
    }
}

impl Review {
    pub(super) fn update_duplicates(&mut self, cx: &mut Context<Studio>) {
        let d = &mut self.duplicates;
        d.request = Arc::new(());
        if self.report.duplicate_rows_before.is_none() {
            return;
        }
        let merged = self.merge && !self.plan.rows.is_empty();
        if !merged && self.choices.kept.is_empty() {
            d.result = self
                .report
                .duplicate_rows_after
                .as_ref()
                .map(|rows| Ok(rows.len()));
            return;
        }
        d.result = None;
        let ticket = Arc::downgrade(&d.request);
        let items = merged.then(|| self.plan.items.clone());
        let original = d.original.clone();
        let resources = d.resources.clone();
        cx.spawn(async move |this, cx| {
            // Coalesce rapid checkbox changes. Companion files can require disk access.
            cx.background_executor()
                .timer(std::time::Duration::from_millis(80))
                .await;
            if ticket.strong_count() == 0 {
                return;
            }
            // Snapshot only the surviving request. Both decisions and the
            // resource scan are in file order, so a single cursor suffices.
            let Ok(Some(kept)) = this.update(cx, |s, _| {
                s.pack_review.as_ref().map(|r| {
                    r.choices.kept.iter().copied().collect::<Vec<_>>()
                })
            }) else {
                return;
            };
            let result = cx
                .background_spawn(async move {
                    let mut kept = kept.into_iter().peekable();
                    audit::projected_duplicates(
                        items.as_deref().unwrap_or(&original.items),
                        resources.iter().enumerate().map(|(i, f)| {
                            (
                                f.source.as_str(),
                                if kept.next_if_eq(&i).is_some() {
                                    f.original
                                } else {
                                    f.proposed
                                },
                            )
                        }),
                    )
                    .map(|rows| rows.len())
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Some(r) = &mut s.pack_review
                    && ticket.ptr_eq(&Arc::downgrade(&r.duplicates.request))
                {
                    r.duplicates.result = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
