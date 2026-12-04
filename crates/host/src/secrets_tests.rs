// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_model::{Account, AccountKind, Server};

use crate::{SecretError, legacy_secret_key, microsoft_secret_key, secret_key};

#[test]
fn errors_say_nothing_of_the_secret() {
    let e = SecretError::Other("could not keep it");
    assert_eq!(e.to_string(), "could not keep it");
    assert_eq!(format!("{e:?}"), "Other(..)");
    assert_eq!(format!("{:?}", SecretError::Refused), "Refused");
    assert!(SecretError::TooLong.to_string().contains("too long"));
}

#[test]
fn a_microsoft_account_is_named_by_its_address_alone() {
    let account = Account { kind: AccountKind::Microsoft, email: " Ada@Lumen.Example ".to_string(), ..Default::default() };
    assert_eq!(secret_key("refresh", &account), "refresh:ada@lumen.example|graph");
    assert_eq!(secret_key("refresh", &account), microsoft_secret_key("refresh", "ada@lumen.example"));
}

#[test]
fn an_account_that_names_servers_is_named_by_them() {
    let server = |host: &str| Some(Server { host: host.to_string(), port: 993, ..Default::default() });
    let one = Account { email: "ada@lumen.example".to_string(), incoming: server("Imap.Lumen.Example"), ..Default::default() };
    let other = Account { incoming: server("imap.other.example"), ..one.clone() };
    assert!(secret_key("password", &one).contains("imap=imap.lumen.example:993"));
    assert_ne!(secret_key("password", &one), secret_key("password", &other));
    assert_eq!(legacy_secret_key("password", " Ada@Lumen.Example"), "password:ada@lumen.example");
}

fn dav_account() -> Account {
    use mailcraft_model::{DavCollectionState, DavServer};
    Account {
        email: " Ada@Lumen.Example ".to_string(),
        dav: Some(DavServer {
            calendar_homes: vec!["https://dav.lumen.example/cal/".into()],
            contact_homes: vec!["https://cards.lumen.example:8443/c/".into()],
            collections: vec![DavCollectionState { href: "https://p1.lumen.example/x/".into(), ..Default::default() }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn a_dav_password_is_named_by_its_origin_user_and_pin() {
    use crate::{dav_secret_key, dav_secret_keys};
    let a = dav_account();
    let key = dav_secret_key(&a, "https://dav.lumen.example/anything").unwrap();
    assert_eq!(key, "dav-password:ada@lumen.example|dav=https://dav.lumen.example|user=ada@lumen.example|pin=");
    // One key per origin the settings name, never the account's mail password's name.
    let keys = dav_secret_keys(&a);
    assert_eq!(keys.len(), 3);
    assert!(keys.iter().all(|k| k.starts_with("dav-password:") && k != &secret_key("password", &a)));
    assert!(keys.iter().collect::<std::collections::HashSet<_>>().len() == 3);
    // The same origin by another spelling is the same key; another origin, user or pin is not.
    assert_eq!(dav_secret_key(&a, "HTTPS://Dav.Lumen.Example:443/x"), Some(key.clone()));
    assert_ne!(dav_secret_key(&a, "https://dav.lumen.example:444/"), Some(key.clone()));
    let named = |f: &dyn Fn(&mut mailcraft_model::DavServer)| {
        let mut b = a.clone();
        f(b.dav.as_mut().unwrap());
        dav_secret_key(&b, "https://dav.lumen.example/")
    };
    assert_ne!(named(&|d| d.username = "grace".into()), Some(key.clone()));
    assert_ne!(named(&|d| d.trusted = "AB".repeat(32)), Some(key.clone()));
    assert_eq!(named(&|d| d.trusted = "AB".repeat(32)), named(&|d| d.trusted = "ab".repeat(32)));
    // No settings, or an origin that is none, names nothing.
    assert_eq!(dav_secret_key(&Account::default(), "https://dav.lumen.example/"), None);
    assert_eq!(dav_secret_key(&a, "https://user:pw@dav.lumen.example/"), None);
    assert!(dav_secret_keys(&Account::default()).is_empty());
}

#[test]
fn a_dav_user_name_keeps_its_case_in_the_key_and_the_host_and_origin_do_not() {
    use crate::dav_secret_key;
    let a = dav_account();
    let with = |name: &str| {
        let mut b = a.clone();
        b.dav.as_mut().unwrap().username = name.into();
        dav_secret_key(&b, "https://DAV.lumen.example/").unwrap()
    };
    assert_ne!(with("Ada"), with("ada"));
    assert!(with("Ada").contains("|user=Ada|"));
    assert_eq!(dav_secret_key(&a, "https://dav.lumen.example/"), dav_secret_key(&a, "https://DAV.Lumen.Example/"));
    // No key for a host nobody's password goes to.
    let mut g = a.clone();
    g.dav.as_mut().unwrap().calendar_homes = vec!["https://www.googleapis.com/x/".into()];
    assert_eq!(dav_secret_key(&g, "https://www.googleapis.com/x/"), None);
    assert_eq!(dav_secret_key(&g, "https://outlook.office365.com/"), None);
    assert!(crate::dav_secret_keys(&g).iter().all(|k| !k.contains("googleapis")));
}

#[test]
fn webhook_secret_key_normalizes_and_isolates_origins() {
    use crate::{WEBHOOK_SECRET_PREFIX, webhook_secret_key};

    assert_eq!(WEBHOOK_SECRET_PREFIX, "watch-webhook-hmac:");

    let k1 = webhook_secret_key("http://127.0.0.1:8080/hook/a?x=1").unwrap();
    assert_eq!(k1, "watch-webhook-hmac:http://127.0.0.1:8080");
    assert_eq!(webhook_secret_key("http://127.0.0.1:8080/other"), Some(k1.clone()));
    assert_eq!(webhook_secret_key("http://127.0.0.1:8080"), Some(k1.clone()));

    let k_default_http = webhook_secret_key("http://127.0.0.1/a").unwrap();
    assert_eq!(k_default_http, "watch-webhook-hmac:http://127.0.0.1:80");
    assert_eq!(webhook_secret_key("http://127.0.0.1:80/b"), Some(k_default_http.clone()));

    let k_https = webhook_secret_key("HTTPS://Hooks.Example.Org/watch").unwrap();
    assert_eq!(k_https, "watch-webhook-hmac:https://hooks.example.org:443");
    assert_eq!(webhook_secret_key("https://hooks.example.org:443/other"), Some(k_https.clone()));

    let k_v6 = webhook_secret_key("http://[::1]:9000/hook").unwrap();
    assert_eq!(k_v6, "watch-webhook-hmac:http://[::1]:9000");

    assert_ne!(webhook_secret_key("http://127.0.0.1:8080/a"), webhook_secret_key("https://127.0.0.1:8080/a"));
    assert_ne!(webhook_secret_key("http://127.0.0.1:8080/a"), webhook_secret_key("http://127.0.0.1:8081/a"));
    assert_ne!(webhook_secret_key("http://127.0.0.1:8080/a"), webhook_secret_key("http://localhost:8080/a"));
    assert_ne!(webhook_secret_key("https://hooks.example.org/a"), webhook_secret_key("https://hooks.example.org:8443/a"));
    assert_ne!(webhook_secret_key("https://hooks.example.org/a"), webhook_secret_key("https://hooks.example.org.evil.example/a"));

    for bad in [
        "",
        " ",
        " http://127.0.0.1:8080",
        "http://127.0.0.1:8080/a\r\n",
        "http://user:pass@127.0.0.1:8080/a",
        "https://user@hooks.example.org/a",
        "https://hooks.example.org/a#frag",
        "http://127.0.0.1:0/a",
        "http://hooks.example.org/a",
        "http://[::ffff:127.0.0.1]:8080/a",
        "ftp://127.0.0.1:8080/a",
        "not-a-url",
    ] {
        assert_eq!(webhook_secret_key(bad), None, "expected None for {bad:?}");
    }
}
