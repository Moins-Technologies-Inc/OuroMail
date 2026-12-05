// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The platform's credential store. Secrets never appear in an error's text or in `Debug` output.

use std::fmt;

/// The platform's credential store. Keys are `password:<address>` and `refresh:<address>`.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError>;
    fn delete(&self, key: &str);
    /// `get`, telling a store that couldn't be read from one that holds nothing under `key`. The
    /// default can't tell them apart (`Ok(None)` for both); a store that can, says so.
    fn read(&self, key: &str) -> Result<Option<String>, SecretError> {
        Ok(self.get(key))
    }
    /// `delete`, saying whether the store removed the entry. The default can't tell (`Ok` always);
    /// a store that can, says so.
    fn remove(&self, key: &str) -> Result<(), SecretError> {
        self.delete(key);
        Ok(())
    }
    /// Why the store itself couldn't be used the last time something was asked of it (none is
    /// running, or it is locked), as opposed to there being nothing kept under a key. Taking it
    /// clears it. (`get` may wait for the owner to unlock the store: the window never calls it
    /// itself, only a background thread does.)
    fn take_trouble(&self) -> Option<StoreTrouble> {
        None
    }
}

/// Why a secret could not be kept. The text is ours and never carries the secret, a key or
/// anything a platform said (platform errors may echo what was being stored).
#[derive(Clone, PartialEq, Eq)]
pub enum SecretError {
    /// The store refused or failed to keep it.
    Refused,
    /// The secret is longer than the store can keep.
    TooLong,
    /// Some other reason, in our own words (a fixed phrase written here, never text the system
    /// returned, which may echo a secret); shown as it is.
    Other(&'static str),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::Refused => f.write_str("the system's credential store could not keep this sign-in"),
            SecretError::TooLong => f.write_str("it is too long for the system's credential store"),
            SecretError::Other(why) => f.write_str(why),
        }
    }
}

impl fmt::Debug for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::Refused => f.write_str("Refused"),
            SecretError::TooLong => f.write_str("TooLong"),
            SecretError::Other(_) => f.write_str("Other(..)"),
        }
    }
}

impl std::error::Error for SecretError {}

/// Why the system's credential store couldn't keep or give back a sign-in
/// ([`SecretStore::take_trouble`]). Then nothing is remembered between runs: the owner is asked
/// at each start, as on a system without a store, and is told why once a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreTrouble {
    /// No store answered: on Linux, no Secret Service (GNOME Keyring, KWallet) is running.
    Unavailable,
    /// The store is locked, or unlocking it was refused.
    Locked,
}

/// The name of a Microsoft account's secret of this kind (`password` or `refresh`): such an
/// account is kept in step through Graph, which goes to Microsoft alone, so its name holds the
/// address and nothing about servers.
pub fn microsoft_secret_key(kind: &str, address: &str) -> String {
    format!("{kind}:{}|graph", address.trim().to_ascii_lowercase())
}

/// What a DAV server's password is kept under in the credential store (`kind`: `dav-password`).
pub const DAV_PASSWORD: &str = "dav-password";

/// The name an account's DAV password for one origin is kept under in the credential store (#209):
/// bound to the account's address, to the origin it is sent to (scheme, host and port,
/// [`mailcraft_model::origin_of`]; the password for one origin is never borrowed for another, nor
/// is the account's mail password named here), to the user name it signs in with (the account's
/// address when none is given) and to the certificate it trusts besides the system's, when it does
/// (a password remembered for the server the system vouches for is never handed to a connection a
/// pin lets through). `None` when the account has no DAV settings or `origin` is none.
pub fn dav_secret_key(a: &mailcraft_model::Account, origin: &str) -> Option<String> {
    let dav = a.dav.as_ref()?;
    let origin = mailcraft_model::origin_of(origin)?;
    let address = a.email.trim().to_ascii_lowercase();
    // (The name keeps its case: a server may take "Ada" and "ada" for two users. The address,
    // which is the name when none is given, is not case-sensitive.)
    let user = match dav.username.trim() {
        "" => address.clone(),
        name => name.to_string(),
    };
    let pin = dav.trusted.trim().to_ascii_lowercase();
    Some(format!("{DAV_PASSWORD}:{address}|dav={origin}|user={user}|pin={pin}"))
}

/// Every name the account's DAV passwords may be kept under, one per origin its settings name:
/// for forgetting, never for reading.
pub fn dav_secret_keys(a: &mailcraft_model::Account) -> Vec<String> {
    a.dav.as_ref().into_iter().flat_map(|dav| dav.origins()).filter_map(|origin| dav_secret_key(a, &origin)).collect()
}

/// The name secrets were kept under before they were bound to servers.
pub fn legacy_secret_key(kind: &str, address: &str) -> String {
    format!("{kind}:{}", address.trim().to_ascii_lowercase())
}

pub fn legacy_secret_key_for(kind: &str, account: &mailcraft_model::Account) -> Option<String> {
    (!matches!(account.kind, mailcraft_model::AccountKind::Exchange | mailcraft_model::AccountKind::Zimbra))
        .then(|| legacy_secret_key(kind, &account.email))
}

/// The name an account's secret of `kind` (`password` or `refresh`) is kept under in the credential
/// store: bound to the address and to the server it is for, so that a secret remembered for one
/// server is never handed to another.
pub fn secret_key(kind: &str, a: &mailcraft_model::Account) -> String {
    let address = a.email.trim().to_ascii_lowercase();
    let server = |s: &Option<mailcraft_model::Server>| match s {
        Some(s) => format!("{}:{}", s.host.trim().to_ascii_lowercase(), s.port),
        None => "none".to_string(),
    };
    if a.kind == mailcraft_model::AccountKind::Microsoft {
        microsoft_secret_key(kind, &address)
    } else if a.kind == mailcraft_model::AccountKind::Jmap {
        // (Its whole session address: another one, on the same server or not, is another server;
        // and a bearer token is no password.)
        let (session, bearer) = a.jmap.as_ref().map_or(("none", false), |j| (j.session.trim(), j.bearer));
        format!("{kind}:{address}|jmap={session}|bearer={bearer}")
    } else if a.kind == mailcraft_model::AccountKind::Exchange {
        // (Its whole EWS address: another one, on the same server or not, is another server;
        // the user name it signs in with: a password is for one name; and the certificate it
        // trusts besides the system's, when it does: a password remembered for the server the
        // system vouches for is never handed to a connection that a pin lets through, AU3-02.)
        let url = a.ews.as_ref().map_or("none", |e| e.url.trim());
        let user = a.ews.as_ref().map_or_else(String::new, |e| e.username.trim().to_ascii_lowercase());
        match a.ews.as_ref().map(|e| e.trusted.trim().to_ascii_lowercase()).filter(|pin| !pin.is_empty()) {
            Some(pin) => format!("{kind}:{address}|ews={url}|user={user}|pin={pin}"),
            None => format!("{kind}:{address}|ews={url}|user={user}"),
        }
    } else if a.kind == mailcraft_model::AccountKind::Zimbra {
        // (As an Exchange server account's: its whole address, the user name it signs in with,
        // and the certificate it trusts besides the system's, when it does. A user name may carry
        // `|` itself: quoted, so that a name of `a|pin=x` never reads as the key of another's.)
        let esc = |s: &str| s.replace('%', "%25").replace('|', "%7C");
        let url = a.zimbra.as_ref().map_or("none".to_string(), |z| esc(z.base()));
        let user = a.zimbra.as_ref().map_or_else(String::new, |z| esc(&z.username.trim().to_ascii_lowercase()));
        match a.zimbra.as_ref().map(|z| z.trusted.trim().to_ascii_lowercase()).filter(|pin| !pin.is_empty()) {
            Some(pin) => format!("{kind}:{address}|zimbra-v2={url}|user={user}|pin={pin}"),
            None => format!("{kind}:{address}|zimbra-v2={url}|user={user}"),
        }
    } else {
        format!("{kind}:{address}|imap={}|smtp={}", server(&a.incoming), server(&a.outgoing))
    }
}

/// Keyring key prefix for watch webhook HMAC secrets (`watch-webhook-hmac:<origin>`).
pub const WEBHOOK_SECRET_PREFIX: &str = "watch-webhook-hmac:";

/// Origin-bound keyring key for a watch webhook HMAC secret (`watch-webhook-hmac:<scheme>://<host>:<port>`).
///
/// Validates and normalizes `origin` (accepting either a normalized origin or full webhook URL) so
/// two endpoints with different schemes, hosts, or ports can never silently share an HMAC secret.
/// Plain `http://` is permitted only for literal loopback (`127.0.0.1`, `[::1]`, or `localhost`).
pub fn webhook_secret_key(origin: &str) -> Option<String> {
    if origin.is_empty() || origin.len() > 2_000 || !origin.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    if origin.contains('\\') || origin.contains('#') {
        return None;
    }
    let (scheme, default_port, rest) = match origin.split_once("://") {
        Some((s, r)) if s.eq_ignore_ascii_case("https") => ("https", 443u16, r),
        Some((s, r)) if s.eq_ignore_ascii_case("http") => ("http", 80u16, r),
        _ => return None,
    };
    let authority = match rest.find(['/', '?']) {
        Some(at) => rest.get(..at)?,
        None => rest,
    };
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (raw_host, bracketed_v6, port_str) = if let Some(after_open) = authority.strip_prefix('[') {
        let (host, after_close) = after_open.split_once(']')?;
        if host.is_empty() {
            return None;
        }
        let port = if after_close.is_empty() { None } else { Some(after_close.strip_prefix(':')?) };
        (host, true, port)
    } else if let Some((host, port)) = authority.split_once(':') {
        if host.is_empty() || port.contains(':') {
            return None;
        }
        (host, false, Some(port))
    } else {
        (authority, false, None)
    };

    let port = match port_str {
        None => default_port,
        Some(p) => {
            if p.is_empty() || p.starts_with('0') || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse::<u16>().ok().filter(|n| *n != 0)?
        }
    };

    let (host_display, is_loopback) = if bracketed_v6 {
        let ip = raw_host.parse::<std::net::Ipv6Addr>().ok()?;
        let loopback = ip.to_ipv4_mapped().is_none() && ip.is_loopback();
        (format!("[{ip}]"), loopback)
    } else if raw_host == "127.0.0.1" {
        ("127.0.0.1".to_string(), true)
    } else if raw_host.eq_ignore_ascii_case("localhost") {
        ("localhost".to_string(), true)
    } else if let Ok(ip) = raw_host.parse::<std::net::Ipv4Addr>() {
        (ip.to_string(), false)
    } else {
        if raw_host.len() > 253
            || raw_host.starts_with('.')
            || raw_host.ends_with('.')
            || raw_host.split('.').next_back().is_none_or(|tld| tld.bytes().all(|b| b.is_ascii_digit()))
            || raw_host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        (raw_host.to_ascii_lowercase(), false)
    };

    if scheme == "http" && !is_loopback {
        return None;
    }

    Some(format!("{WEBHOOK_SECRET_PREFIX}{scheme}://{host_display}:{port}"))
}
