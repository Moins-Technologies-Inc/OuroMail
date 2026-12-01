// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! In-flight Outlook roaming signature fetch job tracker (single job, lifecycle & MFU-S2 guards).
//!
//! Mirrors [`crate::tasks_job::TasksJobs`] and [`crate::calendar_job::CalendarJobs`]:
//! - at most one job in flight at a time,
//! - mailbox-opening staleness guard (`AU3-08`),
//! - live account existence & [`same_sign_in_identity`] guard,
//! - defense-in-depth [`foreign_sign_in`] guard on poll,
//! - refresh-token fingerprint guard (`MFU-S2`) so a stale job can neither overwrite a newer
//!   refresh token nor wipe a fresh sign-in,
//! - WASM-compatible so the browser build compiles cleanly.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use mailcraft_engine::Session;
use mailcraft_engine::sync_driver::fingerprint;
use mailcraft_model::sync::Tokens;
use mailcraft_model::{Account, Id, OAuth, OAuthProvider};

use crate::job_sign_in::{foreign_sign_in, same_sign_in_identity};
use crate::outlook_signatures::{OutlookSignatureFailure, OutlookSignaturesJob, OutlookSignaturesOutcome, OutlookSignaturesResult};

/// The in-flight Outlook roaming signatures fetch job and its identity/token-stamp bindings.
struct Running {
    account: Id,
    given: u64,
    opening: u64,
    ran_for: Account,
    cancel: Arc<AtomicBool>,
    rx: Receiver<OutlookSignaturesResult>,
}

/// Single in-flight Outlook roaming signatures fetch job tracker.
#[derive(Default)]
pub struct OutlookSignaturesJobs {
    running: Option<Running>,
}

impl std::fmt::Debug for OutlookSignaturesJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutlookSignaturesJobs").field("running", &self.running.as_ref().map(|r| r.account)).finish()
    }
}

/// Polled answer of a completed Outlook roaming signatures fetch job after AU3-08 / MFU-S2 guards.
///
/// [`std::fmt::Debug`] never prints tokens, signature bodies, or user addresses.
pub struct OutlookSignaturesAnswer {
    /// The account id the job ran for.
    pub account: Id,
    /// Rotated/renewed tokens to persist, ONLY when the answer is not a foreign sign-in AND the
    /// live account's current refresh token still matches the one this job started with.
    pub tokens: Option<Tokens>,
    /// Typed outcome of the job (if `SignInRefused` arrived after the account's refresh token was
    /// replaced in flight, it is downgraded to `Cancelled` with `sign_in_refused: false` and
    /// `refresh_superseded: true` so callers never wipe a fresh sign-in).
    pub outcome: OutlookSignaturesOutcome,
    /// Whether the worker thread exited without sending a result.
    pub stopped_early: bool,
    /// Whether `SignInRefused` still applies to the live account's current sign-in (`false` when
    /// the refresh token was replaced or cleared while the job was in flight, MFU-S2).
    pub sign_in_refused: bool,
    /// Whether the account's live refresh token changed or disappeared while the job was in flight.
    pub refresh_superseded: bool,
}

impl std::fmt::Debug for OutlookSignaturesAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutlookSignaturesAnswer")
            .field("account", &self.account)
            .field("has_tokens", &self.tokens.is_some())
            .field("outcome", &self.outcome)
            .field("stopped_early", &self.stopped_early)
            .field("sign_in_refused", &self.sign_in_refused)
            .field("refresh_superseded", &self.refresh_superseded)
            .finish()
    }
}

fn is_eligible(account: &Account) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if !mailcraft_net::outlook_signatures::is_eligible(account) {
        return false;
    }
    mailcraft_engine::cmd::outlook_signature::is_eligible_account(account)
}

impl OutlookSignaturesJobs {
    /// Whether a fetch job is currently in flight.
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The account id of the in-flight job, if any.
    pub fn account(&self) -> Option<Id> {
        self.running.as_ref().map(|r| r.account)
    }

    /// Cooperatively cancel the in-flight job, if any.
    pub fn cancel(&self) {
        if let Some(running) = &self.running {
            running.cancel.store(true, Ordering::Release);
        }
    }

    /// Cancel and drop the in-flight job handle (for example on mailbox switch).
    pub fn forget(&mut self) {
        if let Some(running) = self.running.take() {
            running.cancel.store(true, Ordering::Release);
        }
    }

    /// Whether the in-flight job was started under another opening of the mailbox than `session`.
    pub fn stale(&self, session: &Session) -> bool {
        self.running.as_ref().is_some_and(|r| r.opening != session.openings())
    }

    /// Start a new Outlook roaming signatures fetch job for `account`.
    ///
    /// Refuses (`false`) when another job is already in flight, `account` is missing or ineligible,
    /// `oauth` is not a work/school Microsoft OAuth configuration, `refresh` is empty, or `launch`
    /// returns `None`.
    pub fn start(
        &mut self,
        session: &Session,
        account: Id,
        oauth: OAuth,
        refresh: String,
        launch: impl FnOnce(OutlookSignaturesJob) -> Option<Receiver<OutlookSignaturesResult>>,
    ) -> bool {
        if self.running.is_some() || refresh.is_empty() {
            return false;
        }
        let Some(owner) = session.mailbox.account(account).cloned() else {
            return false;
        };
        if !is_eligible(&owner) || oauth.provider != OAuthProvider::Microsoft || oauth.is_personal(&owner.email) {
            return false;
        }
        let given = fingerprint(&refresh);
        let opening = session.openings();
        let cancel = Arc::new(AtomicBool::new(false));
        let job = OutlookSignaturesJob { account: owner.clone(), oauth, refresh, cancel: cancel.clone() };
        let Some(rx) = launch(job) else {
            return false;
        };
        self.running = Some(Running { account, given, opening, ran_for: owner, cancel, rx });
        true
    }

    /// Non-blocking poll of the in-flight job, enforcing AU3-08 mailbox/identity guards and MFU-S2
    /// refresh-token-stamp guards.
    ///
    /// Returns `None` while the job is still running, or when the mailbox switched, the account was
    /// removed, or the account's sign-in identity changed in flight (dropping the answer whole).
    pub fn poll(&mut self, session: &Session, current_refresh: Option<&str>) -> Option<OutlookSignaturesAnswer> {
        let running = self.running.as_ref()?;

        // AU3-08 mailbox switch guard: never leak tokens or signatures across mailboxes.
        if running.opening != session.openings() {
            log::info!("outlook_signatures: the answer is for a mailbox that is no longer open; let go of");
            self.forget();
            return None;
        }

        // AU3-08 account-removed / sign-in-identity-changed guard.
        let Some(live) = session.mailbox.account(running.account) else {
            log::info!("outlook_signatures: the account was removed while the job ran; let go of");
            self.forget();
            return None;
        };
        if !same_sign_in_identity(&running.ran_for, live) || !is_eligible(live) {
            log::info!("outlook_signatures: the account's sign-in identity or eligibility changed while the job ran; let go of");
            self.forget();
            return None;
        }

        let refresh_unchanged = current_refresh.filter(|r| !r.is_empty()).is_some_and(|r| fingerprint(r) == running.given);

        let result = match running.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                let running = self.running.take()?;
                log::warn!("outlook_signatures: the job ended without an answer (its thread ended early)");
                return Some(OutlookSignaturesAnswer {
                    account: running.account,
                    tokens: None,
                    outcome: OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::EndpointUnavailable),
                    stopped_early: true,
                    sign_in_refused: false,
                    refresh_superseded: !refresh_unchanged,
                });
            }
        };

        let running = self.running.take()?;
        if result.account != running.account {
            log::warn!("outlook_signatures: answer account id did not match running job; dropped");
            return None;
        }

        // Defense-in-depth foreign_sign_in check on poll: refuse whole and drop tokens.
        if let Some(foreign) = foreign_sign_in(&running.ran_for, result.tokens.as_ref()) {
            log::warn!("outlook_signatures: the answer came with another account's sign-in; refused whole");
            return Some(OutlookSignaturesAnswer {
                account: running.account,
                tokens: None,
                outcome: OutlookSignaturesOutcome::ForeignSignIn(foreign),
                stopped_early: false,
                sign_in_refused: false,
                refresh_superseded: !refresh_unchanged,
            });
        }
        if matches!(result.outcome, OutlookSignaturesOutcome::ForeignSignIn(_)) {
            return Some(OutlookSignaturesAnswer {
                account: running.account,
                tokens: None,
                outcome: result.outcome,
                stopped_early: false,
                sign_in_refused: false,
                refresh_superseded: !refresh_unchanged,
            });
        }

        // MFU-S2 token-stamp guard: only persist rotated tokens and only honor SignInRefused when
        // the live account's refresh token still matches the one this job started with.
        let tokens = if refresh_unchanged { result.tokens } else { None };
        let (outcome, sign_in_refused) = match result.outcome {
            OutlookSignaturesOutcome::SignInRefused if !refresh_unchanged => (OutlookSignaturesOutcome::Cancelled, false),
            OutlookSignaturesOutcome::SignInRefused => (OutlookSignaturesOutcome::SignInRefused, true),
            other => (other, false),
        };

        Some(OutlookSignaturesAnswer {
            account: running.account,
            tokens,
            outcome,
            stopped_early: false,
            sign_in_refused,
            refresh_superseded: !refresh_unchanged,
        })
    }
}
