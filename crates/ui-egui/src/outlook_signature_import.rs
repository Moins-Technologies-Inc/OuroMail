// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `File › Signatures › Import from Outlook (experimental)…`: state, host job lifecycle,
//! stamped token handling, and atomic `signature.importOutlook` dispatch.

use egui::Ui;
use mailcraft_engine::cmd::outlook_signature::{ConflictPolicy, is_eligible_account};
#[cfg(test)]
use mailcraft_host::outlook_signatures::FetchedOutlookSignatures;
use mailcraft_host::outlook_signatures::OutlookSignaturesOutcome;
use mailcraft_host::outlook_signatures_job::OutlookSignaturesJobs;
use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::MailApp;
use crate::outlook_signature_errors::{
    no_sign_in_refusal, offline_refusal, sign_in_changed_notice, translate_cmd_error, translate_outcome, unavailable_refusal,
};
use crate::theme::Tokens;

#[path = "outlook_signature_panel.rs"]
mod panel;

/// Re-exported job types for desktop host wiring.
pub use mailcraft_host::outlook_signatures::{OutlookSignaturesJob as FetchJob, OutlookSignaturesResult as FetchResult};

/// One row shown in the Outlook roaming signature review list.
pub(crate) struct ReviewItem {
    pub(crate) name: String,
    pub(crate) html: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) include: bool,
    pub(crate) conflict: ConflictPolicy,
}

/// Active review state after a fetch job returned signatures.
pub(crate) struct ReviewState {
    pub(crate) account: Id,
    pub(crate) account_email: String,
    pub(crate) items: Vec<ReviewItem>,
    pub(crate) new_default: Option<String>,
    pub(crate) reply_default: Option<String>,
    pub(crate) apply_new_default: bool,
    pub(crate) apply_reply_default: bool,
    pub(crate) import_error: Option<String>,
}

/// Transient phase of the inline Outlook signature import panel.
#[derive(Default)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Preflight {
        account: Id,
    },
    Fetching {
        account: Id,
    },
    Review(ReviewState),
    Error {
        account: Option<Id>,
        message: String,
        can_retry: bool,
    },
}

/// Transient completion notice shown after an import succeeds.
pub(crate) struct Notice {
    pub(crate) text: String,
}

/// Window state for Outlook roaming signature import. Never written to disk.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) jobs: OutlookSignaturesJobs,
    pub(crate) phase: Phase,
    pub(crate) notice: Option<Notice>,
}

impl State {
    /// Whether a fetch job is currently in flight.
    pub(crate) fn busy(&self) -> bool {
        self.jobs.busy()
    }

    fn targets_account(&self, account: Id) -> bool {
        self.jobs.account() == Some(account)
            || match &self.phase {
                Phase::Preflight { account: a } | Phase::Fetching { account: a } => *a == account,
                Phase::Review(r) => r.account == account,
                Phase::Error { account: Some(a), .. } => *a == account,
                Phase::Idle | Phase::Error { account: None, .. } => false,
            }
    }
}

/// Eligible Microsoft 365 work/school accounts when this build can run Outlook signature jobs.
pub(crate) fn eligible_accounts(app: &MailApp) -> Vec<(Id, String)> {
    if cfg!(target_arch = "wasm32") || app.services.outlook_signatures.is_none() || app.data_removed {
        return Vec::new();
    }
    app.session.mailbox.accounts_in_order().into_iter().filter(|a| is_eligible_account(a)).map(|a| (a.id, a.email.clone())).collect()
}

/// Entry button beside `Import HTML…` in `File › Signatures`.
pub(crate) fn button(app: &mut MailApp, ui: &mut Ui) {
    panel::button(app, ui);
}

/// Full-width inline panel inside `File › Signatures`.
pub(crate) fn inline_panel(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    panel::inline_panel(app, ui, t);
}

impl MailApp {
    /// Current live refresh token for `account` (in-memory session token first, else credential store).
    fn outlook_signatures_current_refresh(&self, account: Id) -> Option<String> {
        self.tokens
            .get(&account)
            .map(|t| t.refresh.clone())
            .filter(|r| !r.is_empty())
            .or_else(|| self.remembered("refresh", account).filter(|r| !r.is_empty()))
    }

    /// Open the pre-flight disclosure for `account`. Refused during driven/agent frames.
    pub fn open_outlook_signatures_preflight(&mut self, account: Id) -> bool {
        if self.driven {
            return false;
        }
        self.outlook_signatures.notice = None;
        self.outlook_signatures.phase = Phase::Preflight { account };
        true
    }

    /// Start fetching Outlook roaming signatures for `account` after pre-flight consent.
    pub fn start_outlook_signatures_fetch(&mut self, account: Id) -> bool {
        if self.driven {
            return false;
        }
        if self.data_removed {
            self.outlook_signatures.phase = Phase::Error { account: None, message: Self::data_removed_sync_refused(), can_retry: false };
            return false;
        }
        if self.outlook_signatures.busy() {
            return false;
        }

        if self.offline() {
            self.outlook_signatures.phase = Phase::Error { account: Some(account), message: offline_refusal(), can_retry: true };
            return false;
        }
        if cfg!(target_arch = "wasm32") || self.services.outlook_signatures.is_none() {
            self.outlook_signatures.phase = Phase::Error { account: None, message: unavailable_refusal(), can_retry: false };
            return false;
        }
        let Some(owner) = self.session.mailbox.account(account).cloned() else {
            self.outlook_signatures.phase =
                Phase::Error { account: None, message: translate_outcome(&OutlookSignaturesOutcome::Ineligible, false), can_retry: false };
            return false;
        };
        if !is_eligible_account(&owner) {
            self.outlook_signatures.phase =
                Phase::Error { account: None, message: translate_outcome(&OutlookSignaturesOutcome::Ineligible, false), can_retry: false };
            return false;
        }
        let Some(refresh) = self.outlook_signatures_current_refresh(account) else {
            self.outlook_signatures.phase = Phase::Error { account: Some(account), message: no_sign_in_refusal(), can_retry: true };
            return false;
        };
        let ids = mailcraft_engine::sync_driver::ClientIds {
            microsoft_chosen: &self.ui.microsoft_client_id,
            microsoft_built_in: &self.services.microsoft_client_id,
            google_chosen: &self.ui.google_client_id,
            google_built_in: &self.services.google_client_id,
        };
        let oauth = mailcraft_engine::sync_driver::effective_oauth(owner.oauth.clone().unwrap_or_default(), &ids);
        let launcher = self.services.outlook_signatures.as_ref();
        let started = self.outlook_signatures.jobs.start(&self.session, account, oauth, refresh, |job| launcher.map(|f| f(job)));
        if started {
            self.outlook_signatures.notice = None;
            self.outlook_signatures.phase = Phase::Fetching { account };
        } else {
            self.outlook_signatures.phase =
                Phase::Error { account: Some(account), message: translate_outcome(&OutlookSignaturesOutcome::Ineligible, false), can_retry: false };
        }
        started
    }

    /// Cancel an in-flight Outlook roaming signature fetch and reset the panel cleanly.
    pub fn cancel_outlook_signatures(&mut self) {
        if self.driven {
            return;
        }
        self.outlook_signatures.jobs.cancel();
        self.outlook_signatures.jobs.forget();
        self.outlook_signatures.phase = Phase::Idle;
    }

    /// Cancel and drop any in-flight Outlook signature job and clear transient UI state.
    pub fn forget_outlook_signatures(&mut self) {
        self.outlook_signatures.jobs.forget();
        self.outlook_signatures.phase = Phase::Idle;
        self.outlook_signatures.notice = None;
    }

    /// Forget Outlook signature job/UI state when it targets `account`.
    pub fn forget_outlook_signatures_for(&mut self, account: Id) {
        if self.outlook_signatures.targets_account(account) {
            self.forget_outlook_signatures();
        }
    }

    /// Poll an in-flight Outlook roaming signature fetch job, persist stamp-verified rotated
    /// refresh tokens, handle live `SignInRefused`, and transition the panel to Review or Error.
    pub fn poll_outlook_signatures(&mut self) {
        if self.data_removed {
            self.forget_outlook_signatures();
            return;
        }
        if self.outlook_signatures.jobs.stale(&self.session) {
            self.forget_outlook_signatures();
            return;
        }
        let Some(account) = self.outlook_signatures.jobs.account() else { return };
        let current_refresh = self.outlook_signatures_current_refresh(account);
        let polled = self.outlook_signatures.jobs.poll(&self.session, current_refresh.as_deref());
        let Some(answer) = polled else {
            if !self.outlook_signatures.jobs.busy() && matches!(self.outlook_signatures.phase, Phase::Fetching { .. }) {
                self.outlook_signatures.phase = Phase::Idle;
            }
            return;
        };

        if let Some(tokens) = &answer.tokens
            && !tokens.refresh.is_empty()
            && !self.signed_in_as_other(answer.account, tokens)
        {
            self.remember("refresh", answer.account, &tokens.refresh);
            if let Some(mail) = self.tokens.get_mut(&answer.account) {
                mail.refresh = tokens.refresh.clone();
            }
        }

        if answer.sign_in_refused {
            self.graph_mail_needs_sign_in(answer.account, true, false, false);
            self.graph_tokens.remove(&answer.account);
            self.tokens.remove(&answer.account);
        }

        if answer.stopped_early {
            self.outlook_signatures.phase =
                Phase::Error { account: Some(answer.account), message: translate_outcome(&answer.outcome, true), can_retry: true };
            return;
        }

        match answer.outcome {
            OutlookSignaturesOutcome::Fetched(fetched) => {
                let account_email = self.session.mailbox.account(answer.account).map(|a| a.email.clone()).unwrap_or_default();
                let items = fetched
                    .signatures
                    .into_iter()
                    .map(|s| ReviewItem { name: s.name, html: s.html, text: s.text, include: true, conflict: ConflictPolicy::KeepBoth })
                    .collect();
                self.outlook_signatures.phase = Phase::Review(ReviewState {
                    account: answer.account,
                    account_email,
                    items,
                    new_default: fetched.new_default,
                    reply_default: fetched.reply_default,
                    apply_new_default: false,
                    apply_reply_default: false,
                    import_error: None,
                });
            }
            OutlookSignaturesOutcome::Cancelled => {
                if answer.refresh_superseded {
                    self.outlook_signatures.phase =
                        Phase::Error { account: Some(answer.account), message: sign_in_changed_notice(), can_retry: true };
                } else {
                    self.outlook_signatures.phase = Phase::Idle;
                }
            }
            OutlookSignaturesOutcome::Ineligible => {
                self.outlook_signatures.phase =
                    Phase::Error { account: None, message: translate_outcome(&OutlookSignaturesOutcome::Ineligible, false), can_retry: false };
            }
            other => {
                self.outlook_signatures.phase =
                    Phase::Error { account: Some(answer.account), message: translate_outcome(&other, false), can_retry: true };
            }
        }
    }

    /// Build the atomic `signature.importOutlook` JSON payload from the active review state and
    /// run it through `Session`. Returns `true` on success.
    pub fn commit_outlook_signatures_import(&mut self) -> bool {
        if self.driven {
            return false;
        }
        let payload = {
            let Phase::Review(review) = &self.outlook_signatures.phase else { return false };
            let items: Vec<Value> = review
                .items
                .iter()
                .filter(|it| it.include)
                .map(|it| {
                    let mut obj = serde_json::Map::new();
                    obj.insert("name".into(), json!(it.name));
                    if let Some(html) = &it.html {
                        obj.insert("html".into(), json!(html));
                    }
                    if let Some(text) = &it.text {
                        obj.insert("text".into(), json!(text));
                    }
                    obj.insert("conflict".into(), json!(it.conflict.as_str()));
                    Value::Object(obj)
                })
                .collect();
            if items.is_empty() {
                return false;
            }
            let mut root = serde_json::Map::new();
            root.insert("account".into(), json!(review.account));
            root.insert("items".into(), Value::Array(items));
            if review.apply_new_default
                && let Some(def) = &review.new_default
            {
                root.insert("applyNewDefault".into(), json!(def));
            }
            if review.apply_reply_default
                && let Some(def) = &review.reply_default
            {
                root.insert("applyReplyDefault".into(), json!(def));
            }
            Value::Object(root)
        };

        self.last_error = None;
        match self.execute("signature.importOutlook", payload) {
            Ok(val) => {
                let imported_count = val
                    .get("imported")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter(|e| e.get("action").and_then(Value::as_str) != Some("skipped")).count())
                    .unwrap_or(0);
                let summary = if imported_count == 0 {
                    tl!("No signatures were imported from Outlook.").to_string()
                } else {
                    let tmpl = tln!(imported_count, "Imported {n} signature from Outlook.", "Imported {n} signatures from Outlook.");
                    crate::i18n::fmt(&tmpl, &[("n", &imported_count.to_string())])
                };
                self.outlook_signatures.phase = Phase::Idle;
                self.outlook_signatures.notice = Some(Notice { text: summary.clone() });
                self.status(summary);
                true
            }
            Err(_) => {
                let cmd_err = self.last_error.take();
                let translated = translate_cmd_error(cmd_err.as_ref());
                if let Phase::Review(review) = &mut self.outlook_signatures.phase {
                    review.import_error = Some(translated.clone());
                }
                self.status(translated);
                false
            }
        }
    }

    /// Whether an Outlook roaming signature fetch job is currently in flight.
    pub fn outlook_signatures_busy(&self) -> bool {
        self.outlook_signatures.busy()
    }

    /// Whether the Outlook signature import panel is currently showing the review list.
    pub fn outlook_signatures_phase_is_review(&self) -> bool {
        matches!(self.outlook_signatures.phase, Phase::Review(_))
    }

    /// Current translated error message shown in the Outlook signature import panel, if any.
    pub fn outlook_signatures_error_message(&self) -> Option<&str> {
        match &self.outlook_signatures.phase {
            Phase::Error { message, .. } => Some(message.as_str()),
            Phase::Review(r) => r.import_error.as_deref(),
            _ => None,
        }
    }

    /// Host-test inspection helper: current in-memory refresh token for `account`.
    #[doc(hidden)]
    pub fn session_refresh_token(&self, account: Id) -> Option<&str> {
        self.tokens.get(&account).map(|t| t.refresh.as_str())
    }

    /// Host-test inspection helper: whether `account` holds an in-memory Graph token.
    #[doc(hidden)]
    pub fn has_graph_token(&self, account: Id) -> bool {
        self.graph_tokens.contains_key(&account)
    }

    #[cfg(test)]
    pub(crate) fn outlook_signatures_phase_name(&self) -> &'static str {
        match &self.outlook_signatures.phase {
            Phase::Idle => "idle",
            Phase::Preflight { .. } => "preflight",
            Phase::Fetching { .. } => "fetching",
            Phase::Review(_) => "review",
            Phase::Error { .. } => "error",
        }
    }

    #[cfg(test)]
    pub(crate) fn outlook_signatures_error_text(&self) -> Option<&str> {
        self.outlook_signatures_error_message()
    }

    #[cfg(test)]
    pub(crate) fn outlook_signatures_review_items(&self) -> Vec<(String, bool, ConflictPolicy)> {
        match &self.outlook_signatures.phase {
            Phase::Review(r) => r.items.iter().map(|it| (it.name.clone(), it.include, it.conflict)).collect(),
            _ => Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn outlook_signatures_review_defaults(&self) -> Option<(bool, bool)> {
        match &self.outlook_signatures.phase {
            Phase::Review(r) => Some((r.apply_new_default, r.apply_reply_default)),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_outlook_signature_conflict(&mut self, idx: usize, policy: ConflictPolicy) {
        if let Phase::Review(r) = &mut self.outlook_signatures.phase
            && let Some(item) = r.items.get_mut(idx)
        {
            item.conflict = policy;
        }
    }

    #[cfg(test)]
    pub(crate) fn set_outlook_signature_defaults(&mut self, apply_new: bool, apply_reply: bool) {
        if let Phase::Review(r) = &mut self.outlook_signatures.phase {
            r.apply_new_default = apply_new;
            r.apply_reply_default = apply_reply;
        }
    }

    #[cfg(test)]
    pub(crate) fn open_outlook_signatures_review_for_test(&mut self, account: Id, fetched: FetchedOutlookSignatures) {
        let account_email = self.session.mailbox.account(account).map(|a| a.email.clone()).unwrap_or_default();
        let items = fetched
            .signatures
            .into_iter()
            .map(|s| ReviewItem { name: s.name, html: s.html, text: s.text, include: true, conflict: ConflictPolicy::KeepBoth })
            .collect();
        self.outlook_signatures.phase = Phase::Review(ReviewState {
            account,
            account_email,
            items,
            new_default: fetched.new_default,
            reply_default: fetched.reply_default,
            apply_new_default: false,
            apply_reply_default: false,
            import_error: None,
        });
    }

    #[cfg(test)]
    pub(crate) fn open_outlook_signatures_preflight_for_test(&mut self, account: Id) {
        self.outlook_signatures.phase = Phase::Preflight { account };
    }
}

#[cfg(test)]
#[path = "outlook_signature_import_tests.rs"]
mod tests;
