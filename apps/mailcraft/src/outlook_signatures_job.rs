// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Desktop host job runner for Outlook roaming signature import (`Services::outlook_signatures`).
//!
//! Launches [`mailcraft_host::outlook_signatures::run`] through [`mailcraft_host::Host::run_job`]
//! (`"outlook-signatures"`) and wakes the egui window when the answer arrives.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use mailcraft_host::Host;
use mailcraft_host::outlook_signatures::{OutlookSignaturesJob, OutlookSignaturesResult};

/// Run the Outlook roaming signature fetch job against Microsoft's services.
pub(crate) fn run(job: OutlookSignaturesJob) -> OutlookSignaturesResult {
    mailcraft_host::outlook_signatures::run(job)
}

/// Build the desktop `Services::outlook_signatures` launcher backed by [`Host::run_job`].
pub(crate) fn service(host: Option<Arc<Host>>, ctx: egui::Context) -> Box<dyn Fn(OutlookSignaturesJob) -> Receiver<OutlookSignaturesResult>> {
    Box::new(move |job| match &host {
        Some(host) => {
            let wake = ctx.clone();
            host.run_job("outlook-signatures", move |_platform| run(job), move || wake.request_repaint())
        }
        None => crate::background(&ctx, "outlook-signatures", move || run(job)),
    })
}

#[cfg(test)]
#[path = "outlook_signatures_job_tests.rs"]
mod tests;
