// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A single proofreading route per editor instance; availability failures never select another.
use crate::{MailApp, proof::Body};
use std::collections::HashMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Workflow {
    Rich,
    Native,
    Unavailable,
}
pub(crate) fn select(has_rich: bool, has_native: bool) -> Workflow {
    if has_rich {
        Workflow::Rich
    } else if has_native {
        Workflow::Native
    } else {
        Workflow::Unavailable
    }
}
#[derive(Default)]
pub(crate) struct Workflows {
    opening: Option<u64>,
    editors: HashMap<Body, Workflow>,
}
pub(crate) fn for_body(app: &mut MailApp, body: Body) -> Workflow {
    let opening = app.session.openings();
    if app.proof_workflows.opening != Some(opening) {
        app.proof_workflows.editors.clear();
        app.proof_workflows.opening = Some(opening);
    }
    app.proof_workflows.editors.retain(|body, _| match body {
        Body::Message(id) => app.session.composing_by_id(*id).is_some(),
        Body::Signature(id) => app.session.signature_id() == Some(*id),
    });
    let native = matches!(body, Body::Message(_)) && app.services.spelling.is_some();
    *app.proof_workflows.editors.entry(body).or_insert_with(|| select(app.services.proof_native.is_some(), native))
}

pub(crate) fn selected(app: &MailApp, body: Body) -> Option<Workflow> {
    (app.proof_workflows.opening == Some(app.session.openings())).then(|| app.proof_workflows.editors.get(&body).copied()).flatten()
}
