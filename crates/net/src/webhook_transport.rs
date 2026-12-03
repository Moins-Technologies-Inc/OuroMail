// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Filtered TCP/TLS HTTP POST delivery and cancel-aware exponential backoff for watch webhooks.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mailcraft_model::watch::WatchEvent;
use mailcraft_proto::ProtoError;
use ring::rand::SecureRandom;
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use crate::NetError;
use crate::http;
use crate::tls::{self, Purpose};
use crate::webhook::{
    DeliveryError, MAX_ATTEMPTS, MAX_RESPONSE_BYTES, MAX_WEBHOOK_BODY_BYTES, REQUEST_PATIENCE, ValidatedWebhookUrl, WEBHOOK_EVENT_NAME,
    WebhookConfig, WebhookSecret, build_webhook_body, filter_dial_addrs, generate_delivery_id, is_valid_delivery_id, sign_payload,
};

const IO_POLL_SLICE: Duration = Duration::from_millis(100);
const SLEEP_POLL_SLICE: Duration = Duration::from_millis(10);
const MAX_INTERRUPTS: u32 = 1_000;

/// Retry and timeout policy for [`deliver_with_backoff`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackoffPolicy {
    pub max_attempts: usize,
    pub base_delays: [Duration; MAX_ATTEMPTS],
    pub max_jitter: Duration,
    pub request_patience: Duration,
}

impl Default for BackoffPolicy {
    fn default() -> Self {
        Self {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8)],
            max_jitter: Duration::from_millis(250),
            request_patience: REQUEST_PATIENCE,
        }
    }
}

pub(crate) struct CancellableStream<'a, S> {
    inner: S,
    cancel: &'a AtomicBool,
    deadline: Option<Instant>,
}

#[cfg(test)]
impl<'a, S> CancellableStream<'a, S> {
    pub(crate) fn new_for_test(inner: S, cancel: &'a AtomicBool, deadline: Option<Instant>) -> Self {
        Self { inner, cancel, deadline }
    }
}

impl<'a, S> CancellableStream<'a, S> {
    fn is_expired(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }

    fn check(&self) -> std::io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(std::io::Error::new(ErrorKind::ConnectionAborted, "cancelled"));
        }
        if self.is_expired() {
            return Err(std::io::Error::from(ErrorKind::TimedOut));
        }
        Ok(())
    }
}

impl<S: Read> Read for CancellableStream<'_, S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut interrupts = 0u32;
        loop {
            self.check()?;
            match self.inner.read(buf) {
                Ok(n) => return Ok(n),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    if self.cancel.load(Ordering::Acquire) {
                        return Err(std::io::Error::new(ErrorKind::ConnectionAborted, "cancelled"));
                    }
                    if self.is_expired() {
                        return Err(std::io::Error::from(ErrorKind::TimedOut));
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {
                    interrupts = interrupts.saturating_add(1);
                    if interrupts >= MAX_INTERRUPTS {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl<S: Write> Write for CancellableStream<'_, S> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut interrupts = 0u32;
        loop {
            self.check()?;
            match self.inner.write(buf) {
                Ok(n) => return Ok(n),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    if self.cancel.load(Ordering::Acquire) {
                        return Err(std::io::Error::new(ErrorKind::ConnectionAborted, "cancelled"));
                    }
                    if self.is_expired() {
                        return Err(std::io::Error::from(ErrorKind::TimedOut));
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {
                    interrupts = interrupts.saturating_add(1);
                    if interrupts >= MAX_INTERRUPTS {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut interrupts = 0u32;
        loop {
            self.check()?;
            match self.inner.flush() {
                Ok(()) => return Ok(()),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    if self.cancel.load(Ordering::Acquire) {
                        return Err(std::io::Error::new(ErrorKind::ConnectionAborted, "cancelled"));
                    }
                    if self.is_expired() {
                        return Err(std::io::Error::from(ErrorKind::TimedOut));
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {
                    interrupts = interrupts.saturating_add(1);
                    if interrupts >= MAX_INTERRUPTS {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

enum WebhookConn {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for WebhookConn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            WebhookConn::Plain(tcp) => tcp.read(buf),
            WebhookConn::Tls(tls) => tls.read(buf),
        }
    }
}

impl Write for WebhookConn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            WebhookConn::Plain(tcp) => tcp.write(buf),
            WebhookConn::Tls(tls) => tls.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            WebhookConn::Plain(tcp) => tcp.flush(),
            WebhookConn::Tls(tls) => tls.flush(),
        }
    }
}

fn dial_filtered(target: &ValidatedWebhookUrl, patience: Duration, cancel: &AtomicBool) -> Result<WebhookConn, DeliveryError> {
    if cancel.load(Ordering::Acquire) {
        return Err(DeliveryError::Cancelled);
    }
    let resolved: Vec<SocketAddr> = (target.host(), target.port()).to_socket_addrs().map_err(|_| DeliveryError::DnsLookup)?.collect();
    let filtered = filter_dial_addrs(&resolved, target)?;

    let started = Instant::now();
    let count = filtered.len();
    let mut connected = None;
    let mut last_timeout = false;

    for (index, addr) in filtered.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err(DeliveryError::Cancelled);
        }
        let left = patience.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(DeliveryError::Timeout);
        }
        let remaining = u32::try_from(count.saturating_sub(index)).unwrap_or(1).max(1);
        let attempt = (left / remaining).max(Duration::from_millis(1));
        match TcpStream::connect_timeout(addr, attempt) {
            Ok(tcp) => {
                connected = Some(tcp);
                break;
            }
            Err(e) => {
                last_timeout = matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock);
            }
        }
    }

    let mut tcp = match connected {
        Some(tcp) => tcp,
        None if last_timeout => return Err(DeliveryError::Timeout),
        None => return Err(DeliveryError::Connect),
    };

    let slice = patience.min(IO_POLL_SLICE).max(Duration::from_millis(1));
    if tcp.set_read_timeout(Some(slice)).is_err() || tcp.set_write_timeout(Some(slice)).is_err() {
        return Err(DeliveryError::Connect);
    }
    let _ = tcp.set_nodelay(true);

    if !target.is_secure() {
        return Ok(WebhookConn::Plain(tcp));
    }

    let tls_cfg = tls::client_config(Purpose::Mail).map_err(|_| DeliveryError::Tls)?;
    let server_name = ServerName::try_from(target.host().to_string()).map_err(|_| DeliveryError::Tls)?;
    let mut conn = ClientConnection::new(tls_cfg, server_name).map_err(|_| DeliveryError::Tls)?;
    let handshake_deadline = Instant::now().checked_add(patience);
    while conn.is_handshaking() {
        if cancel.load(Ordering::Acquire) {
            return Err(DeliveryError::Cancelled);
        }
        if handshake_deadline.is_some_and(|d| Instant::now() >= d) {
            return Err(DeliveryError::Timeout);
        }
        match conn.complete_io(&mut tcp) {
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
            Err(_) => return Err(DeliveryError::Tls),
        }
    }
    Ok(WebhookConn::Tls(Box::new(StreamOwned::new(conn, tcp))))
}

fn sanitize_header_value(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}

fn format_post_head(target: &ValidatedWebhookUrl, delivery_id: &str, timestamp: i64, signature: &str, body_len: usize) -> String {
    let clean_delivery = sanitize_header_value(delivery_id);
    let clean_sig = sanitize_header_value(signature);
    let version = env!("CARGO_PKG_VERSION");
    format!(
        "POST {} HTTP/1.1\r\n\
         Host: {}\r\n\
         User-Agent: OuroMail/{version}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         X-OuroMail-Event: {WEBHOOK_EVENT_NAME}\r\n\
         X-OuroMail-Delivery: {clean_delivery}\r\n\
         X-OuroMail-Timestamp: {timestamp}\r\n\
         X-OuroMail-Signature-256: {clean_sig}\r\n\
         Content-Length: {body_len}\r\n\
         Connection: close\r\n\r\n",
        target.path_and_query(),
        target.host_header(),
    )
}

/// Perform a single signed HTTP(S) POST webhook delivery attempt.
///
/// Follows zero HTTP redirects (`3xx` returns [`DeliveryError::HttpStatus`]), enforces resolved-IP
/// filtering before TCP connect, and caps response reads at [`MAX_RESPONSE_BYTES`].
pub fn deliver_once(
    target: &ValidatedWebhookUrl,
    secret: &WebhookSecret,
    delivery_id: &str,
    timestamp: i64,
    body: &[u8],
    patience: Duration,
    cancel: &AtomicBool,
) -> Result<(), DeliveryError> {
    if cancel.load(Ordering::Acquire) {
        return Err(DeliveryError::Cancelled);
    }
    if !is_valid_delivery_id(delivery_id) {
        return Err(DeliveryError::InvalidDeliveryId);
    }
    if body.len() > MAX_WEBHOOK_BODY_BYTES {
        return Err(DeliveryError::PayloadTooLarge);
    }
    let signature = sign_payload(secret, timestamp, delivery_id, body);
    let head = format_post_head(target, delivery_id, timestamp, &signature, body.len());

    let conn = dial_filtered(target, patience, cancel)?;
    let started = Instant::now();
    let deadline = started.checked_add(patience);
    let mut stream = CancellableStream { inner: conn, cancel, deadline };

    let mut wire = head.into_bytes();
    wire.extend_from_slice(body);
    if let Err(e) = stream.write_all(&wire).and_then(|()| stream.flush()) {
        if cancel.load(Ordering::Acquire) {
            return Err(DeliveryError::Cancelled);
        }
        return Err(if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) { DeliveryError::Timeout } else { DeliveryError::Io });
    }

    let reply = match http::read_reply(&mut stream, started, patience, MAX_RESPONSE_BYTES) {
        Ok(reply) => reply,
        Err(err) => {
            if cancel.load(Ordering::Acquire) {
                return Err(DeliveryError::Cancelled);
            }
            if http::is_too_slow(&err) {
                return Err(DeliveryError::Timeout);
            }
            return Err(match err {
                NetError::Proto(ProtoError::Protocol(_)) => DeliveryError::InvalidResponse,
                _ => DeliveryError::Io,
            });
        }
    };

    if (200..=299).contains(&reply.status) { Ok(()) } else { Err(DeliveryError::HttpStatus(reply.status)) }
}

fn jitter_duration(max_jitter: Duration) -> Duration {
    let max_ms = u64::try_from(max_jitter.as_millis()).unwrap_or(0);
    if max_ms == 0 {
        return Duration::ZERO;
    }
    let mut raw = [0u8; 8];
    if ring::rand::SystemRandom::new().fill(&mut raw).is_err() {
        return Duration::ZERO;
    }
    let sample = u64::from_le_bytes(raw);
    Duration::from_millis(sample % (max_ms.saturating_add(1)))
}

fn sleep_cancellable(delay: Duration, cancel: &AtomicBool) -> bool {
    let deadline = Instant::now().checked_add(delay);
    loop {
        if cancel.load(Ordering::Acquire) {
            return false;
        }
        let sleep_for = match deadline {
            Some(d) => {
                let left = d.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return !cancel.load(Ordering::Acquire);
                }
                left.min(SLEEP_POLL_SLICE)
            }
            None => SLEEP_POLL_SLICE,
        };
        std::thread::sleep(sleep_for);
    }
}

/// Deliver a signed watch webhook with bounded cancel-aware exponential backoff.
pub fn deliver_with_backoff(
    config: &WebhookConfig,
    secret: &WebhookSecret,
    event: &WatchEvent,
    policy: &BackoffPolicy,
    cancel: &AtomicBool,
) -> Result<(), DeliveryError> {
    deliver_with_backoff_wait(config, secret, event, policy, cancel, |delay| sleep_cancellable(delay, cancel))
}

/// Deliver a signed watch webhook with bounded backoff using a caller-provided cancel-aware waiter.
pub fn deliver_with_backoff_wait<F>(
    config: &WebhookConfig,
    secret: &WebhookSecret,
    event: &WatchEvent,
    policy: &BackoffPolicy,
    cancel: &AtomicBool,
    mut wait_fn: F,
) -> Result<(), DeliveryError>
where
    F: FnMut(Duration) -> bool,
{
    if cancel.load(Ordering::Acquire) {
        return Err(DeliveryError::Cancelled);
    }
    let target = config.validate()?;
    let delivery_id = generate_delivery_id()?;
    let timestamp = mailcraft_time::now();
    let body = build_webhook_body(event, &delivery_id, timestamp)?;
    let attempts = policy.max_attempts.clamp(1, MAX_ATTEMPTS);

    for attempt in 0..attempts {
        if attempt > 0 {
            let base = policy.base_delays.get(attempt).copied().unwrap_or(Duration::from_secs(8));
            let delay = base.saturating_add(jitter_duration(policy.max_jitter));
            if !wait_fn(delay) {
                return Err(DeliveryError::Cancelled);
            }
        }
        if cancel.load(Ordering::Acquire) {
            return Err(DeliveryError::Cancelled);
        }
        match deliver_once(&target, secret, &delivery_id, timestamp, &body, policy.request_patience, cancel) {
            Ok(()) => return Ok(()),
            Err(err) => {
                if !err.is_retryable() || attempt + 1 >= attempts {
                    return Err(err);
                }
            }
        }
    }
    Err(DeliveryError::Io)
}
