// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for the Outlook on the web roaming signatures wire client, hostile JSON parser,
//! fixed-host/redirect/header-injection guards, and strict loopback stand-in.
//! All fixtures are synthetic `example.org` data; nothing leaves loopback.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use mailcraft_model::{Account, AccountKind, Directory, OAuth, OAuthProvider};

use super::standin::{Fault, OWNER, SYNTHETIC_RTF_BYTES, StandIn, StoredSignature, TOKEN, synthetic_rtf};
use super::*;
use crate::http::Url;

fn m365_account(email: &str) -> Account {
    Account {
        id: 1,
        kind: AccountKind::Microsoft,
        email: email.to_string(),
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() }),
        ..Default::default()
    }
}

fn raw_http(port: u16, request: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).unwrap();
    let text = String::from_utf8_lossy(&buf).into_owned();
    let status = text.lines().next().and_then(|line| line.split_whitespace().nth(1)).and_then(|code| code.parse::<u16>().ok()).unwrap_or(0);
    (status, text)
}

#[test]
fn list_and_fetch_roundtrip_against_strict_standin_drops_rtf_and_ignores_name_base64_encoded() {
    let standin = StandIn::start().unwrap();
    {
        let mut st = standin.state();
        st.add_signature(StoredSignature::synthetic(
            "Work Main",
            "<table><tr><td><b>Ada Lovelace</b> &lt;ada@example.org&gt;</td></tr></table>",
            "Ada Lovelace <ada@example.org>",
        ));
        st.add_signature(StoredSignature::synthetic("Sales & Support / EU", "<p>Sales Team — Example Corp</p>", "Sales Team - Example Corp"));
        st.new_default = Some("Work Main".into());
        st.reply_default = Some("Sales & Support / EU".into());
    }

    let account = m365_account(OWNER);
    let _routed = standin.route();

    let list = list_signatures(&account, TOKEN).unwrap();
    assert_eq!(list.names, vec!["Work Main", "Sales & Support / EU"]);
    assert_eq!(list.new_default.as_deref(), Some("Work Main"));
    assert_eq!(list.reply_default.as_deref(), Some("Sales & Support / EU"));

    let work = fetch_signature(&account, TOKEN, "Work Main").unwrap();
    assert_eq!(work.name, "Work Main");
    assert_eq!(work.html.as_deref(), Some("<table><tr><td><b>Ada Lovelace</b> &lt;ada@example.org&gt;</td></tr></table>"));
    assert_eq!(work.text.as_deref(), Some("Ada Lovelace <ada@example.org>"));
    assert!(!work.html.as_deref().unwrap().contains("SYNTHETIC_RTF_CANARY"));
    assert!(!work.html.as_deref().unwrap().contains("MUST_BE_SKIPPED_UNKNOWN_TYPE"));

    let sales = fetch_signature(&account, TOKEN, "Sales & Support / EU").unwrap();
    assert_eq!(sales.name, "Sales & Support / EU");
    assert_eq!(sales.html.as_deref(), Some("<p>Sales Team — Example Corp</p>"));
    assert_eq!(sales.text.as_deref(), Some("Sales Team - Example Corp"));

    let requests = standin.requests();
    assert_eq!(requests.len(), 3);

    // 1. List request contract
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, SETTINGS_PATH);
    assert_eq!(requests[0].raw_query, "settingname=roaming_signature_list,roaming_new_signature,roaming_reply_signature");
    assert_eq!(requests[0].header("authorization"), format!("Bearer {TOKEN}"));
    assert_eq!(requests[0].header("x-anchormailbox"), OWNER);
    assert_eq!(requests[0].header("x-owa-explicitlogonuser"), OWNER);
    assert_eq!(requests[0].header("x-islargesetting"), "false");
    assert_eq!(requests[0].status, 200);

    // 2. Single-signature fetch contract (percent-encoding + x-islargesetting: true)
    assert_eq!(requests[1].method, "GET");
    assert_eq!(requests[1].path, SETTINGS_PATH);
    assert_eq!(requests[1].raw_query, "settingname=Work%20Main");
    assert_eq!(requests[1].header("x-islargesetting"), "true");
    assert_eq!(requests[1].status, 200);

    assert_eq!(requests[2].method, "GET");
    assert_eq!(requests[2].raw_query, "settingname=Sales%20%26%20Support%20%2F%20EU");
    assert_eq!(requests[2].header("x-islargesetting"), "true");
    assert_eq!(requests[2].status, 200);
}

#[test]
fn case_insensitive_name_and_secondary_key_matching_with_name_base64_encoded_true() {
    let list_json = br#"[
        {"name":"ROAMING_SIGNATURE_LIST","nameBase64Encoded":true,"type":"blobarray","value":" Work , Personal "},
        {"name":"Roaming_New_Signature","nameBase64Encoded":true,"type":"STRING","value":" Work "},
        {"name":"ROAMING_REPLY_SIGNATURE","nameBase64Encoded":true,"type":"string","value":" Personal "}
    ]"#;
    let list = parse_list_response(list_json).unwrap();
    assert_eq!(list.names, vec!["Work", "Personal"]);
    assert_eq!(list.new_default.as_deref(), Some("Work"));
    assert_eq!(list.reply_default.as_deref(), Some("Personal"));

    let item_json = br#"[
        {"name":"work main","nameBase64Encoded":true,"type":"String","secondaryKey":"RTF","value":"{\\rtf1 huge}"},
        {"name":"WORK MAIN","nameBase64Encoded":true,"type":"String","secondaryKey":"HTM","value":"<p>Hello</p>"},
        {"name":"Work Main","nameBase64Encoded":true,"type":"String","secondaryKey":"TXT","value":"Hello"}
    ]"#;
    let body = parse_signature_response(item_json, "Work Main").unwrap();
    assert_eq!(body.html.as_deref(), Some("<p>Hello</p>"));
    assert_eq!(body.text.as_deref(), Some("Hello"));

    // Unknown `type` appearing BEFORE a valid `htm` item must be skipped, and an unknown-type-only
    // response must yield NotFound.
    let unknown_first = br#"[
        {"name":"Work Main","nameBase64Encoded":true,"type":"UnknownBinaryType","secondaryKey":"htm","value":"<p>MUST_BE_SKIPPED_BEFORE_VALID</p>"},
        {"name":"Work Main","nameBase64Encoded":true,"type":"String","secondaryKey":"htm","value":"<p>ValidAfterUnknown</p>"}
    ]"#;
    let body2 = parse_signature_response(unknown_first, "Work Main").unwrap();
    assert_eq!(body2.html.as_deref(), Some("<p>ValidAfterUnknown</p>"));

    let unknown_only = br#"[
        {"name":"Work Main","nameBase64Encoded":true,"type":"UnknownBinaryType","secondaryKey":"htm","value":"<p>Ignored</p>"}
    ]"#;
    assert_eq!(parse_signature_response(unknown_only, "Work Main"), Err(OutlookSignatureError::NotFound));
}

#[test]
fn list_parser_trims_deduplicates_caps_count_and_name_length_and_handles_empty() {
    let empty = parse_list_response(b"[]").unwrap();
    assert_eq!(empty, RoamingSignatureList::default());

    let blank = parse_list_response(br#"[{"name":"roaming_signature_list","type":"BlobArray","value":" , ,  "}]"#).unwrap();
    assert!(blank.names.is_empty());

    let dupes =
        parse_list_response(br#"[{"name":"roaming_signature_list","type":"BlobArray","value":"Work, work, Personal, WORK, personal"}]"#).unwrap();
    assert_eq!(dupes.names, vec!["Work", "Personal"]);

    let many_names: Vec<String> = (0..80).map(|i| format!("Sig-{i:02}")).collect();
    let many_json = serde_json::json!([{
        "name": "roaming_signature_list",
        "type": "BlobArray",
        "value": many_names.join(","),
    }])
    .to_string();
    let capped = parse_list_response(many_json.as_bytes()).unwrap();
    assert_eq!(capped.names.len(), MAX_SIGNATURES);
    assert_eq!(capped.names[0], "Sig-00");
    assert_eq!(capped.names[MAX_SIGNATURES - 1], "Sig-63");

    // Pin literal 256 / 257 bytes (not MAX_SIGNATURE_NAME_BYTES) so raising the cap fails here.
    let exact_max = "a".repeat(256);
    let over_max = "b".repeat(257);
    let lengths_json = serde_json::json!([
        {
            "name": "roaming_signature_list",
            "type": "BlobArray",
            "value": format!("{exact_max},{over_max},Bad\nName,Good"),
        },
        {
            "name": "roaming_new_signature",
            "type": "String",
            "value": over_max,
        },
        {
            "name": "roaming_reply_signature",
            "type": "String",
            "value": "Bad\r\nDefault",
        },
        {
            "name": "roaming_signature_list",
            "type": "UnknownType",
            "value": "Ignored",
        }
    ])
    .to_string();
    let parsed = parse_list_response(lengths_json.as_bytes()).unwrap();
    assert_eq!(parsed.names, vec![exact_max, "Good".to_string()]);
    assert_eq!(parsed.new_default, None);
    assert_eq!(parsed.reply_default, None);
}

#[test]
fn missing_htm_falls_back_to_txt_and_wrong_name_returns_not_found() {
    let standin = StandIn::start().unwrap();
    {
        let mut st = standin.state();
        st.add_signature(StoredSignature {
            name: "PlainOnly".into(),
            html: None,
            text: Some("Plain fallback text".into()),
            rtf: Some(synthetic_rtf(SYNTHETIC_RTF_BYTES)),
            returned_name: None,
            name_base64_encoded: true,
            include_unknown_items: true,
        });
        st.add_signature(StoredSignature {
            name: "Mismatched".into(),
            html: Some("<p>Spoofed</p>".into()),
            text: Some("Spoofed".into()),
            rtf: None,
            returned_name: Some("CompletelyDifferent".into()),
            name_base64_encoded: true,
            include_unknown_items: false,
        });
        st.add_signature(StoredSignature {
            name: "RtfOnly".into(),
            html: None,
            text: None,
            rtf: Some(synthetic_rtf(1024)),
            returned_name: None,
            name_base64_encoded: true,
            include_unknown_items: true,
        });
    }

    let account = m365_account(OWNER);
    let plain = fetch_signature_at(&standin.url(), &account, TOKEN, "PlainOnly").unwrap();
    assert_eq!(plain.html, None);
    assert_eq!(plain.text.as_deref(), Some("Plain fallback text"));

    assert_eq!(fetch_signature_at(&standin.url(), &account, TOKEN, "Mismatched"), Err(OutlookSignatureError::NotFound));
    assert_eq!(fetch_signature_at(&standin.url(), &account, TOKEN, "RtfOnly"), Err(OutlookSignatureError::NotFound));
}

#[test]
fn http_status_faults_401_403_404_429_and_retry_after() {
    let standin = StandIn::start().unwrap();
    let account = m365_account(OWNER);

    {
        let mut st = standin.state();
        st.faults.push_back(Fault::Status(401));
        st.faults.push_back(Fault::Status(403));
        st.faults.push_back(Fault::Status(404));
        st.faults.push_back(Fault::RateLimited(Some("45".into())));
        st.faults.push_back(Fault::RateLimited(None));
        st.faults.push_back(Fault::RateLimited(Some("9999999".into())));
        st.faults.push_back(Fault::RateLimited(Some("not-a-number-or-date".into())));
    }

    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::Unauthorized));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::ConsentNeeded));
    assert_eq!(fetch_signature_at(&standin.url(), &account, TOKEN, "Work"), Err(OutlookSignatureError::NotFound));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::RateLimited { retry_after_secs: Some(45) }));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::RateLimited { retry_after_secs: None }));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::RateLimited { retry_after_secs: Some(86_400) }));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::RateLimited { retry_after_secs: None }));
}

#[test]
fn redirect_302_is_refused_and_never_followed() {
    let standin = StandIn::start().unwrap();
    let account = m365_account(OWNER);

    // Separate loopback sink listener: must receive ZERO requests across 301/302/303/307/308.
    let sink = TcpListener::bind("127.0.0.1:0").unwrap();
    sink.set_nonblocking(true).unwrap();
    let sink_port = sink.local_addr().unwrap().port();
    let sink_target = format!("http://127.0.0.1:{sink_port}{SETTINGS_PATH}?settingname=Work");

    let mut expected_requests = 0usize;
    for status in [301_u16, 302, 303, 307, 308] {
        standin.state().faults.push_back(Fault::RedirectStatus(status, sink_target.clone()));
        assert_eq!(
            list_signatures_at(&standin.url(), &account, TOKEN),
            Err(OutlookSignatureError::UnexpectedShape),
            "list redirect {status} must be refused"
        );
        expected_requests += 1;

        standin.state().faults.push_back(Fault::RedirectStatus(status, sink_target.clone()));
        assert_eq!(
            fetch_signature_at(&standin.url(), &account, TOKEN, "Work"),
            Err(OutlookSignatureError::UnexpectedShape),
            "fetch redirect {status} must be refused"
        );
        expected_requests += 1;
    }

    // Also exercise the default 302 Fault::Redirect helper.
    standin.state().faults.push_back(Fault::Redirect(sink_target));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::UnexpectedShape));
    expected_requests += 1;

    assert_eq!(standin.requests().len(), expected_requests, "redirects must never trigger follow-up requests");
    assert_eq!(
        sink.accept().map(|_| ()).map_err(|e| e.kind()),
        Err(std::io::ErrorKind::WouldBlock),
        "redirect sink listener must receive 0 requests"
    );
}

#[test]
fn json_item_cap_128_is_enforced_in_list_and_signature_parsers() {
    // 127 unrelated items + 1 valid item at index 127 (128th item) -> kept.
    let mut list_at_128: Vec<serde_json::Value> =
        (0..127).map(|i| serde_json::json!({"name": format!("other_{i}"), "type": "String", "value": "x"})).collect();
    list_at_128.push(serde_json::json!({"name": "roaming_signature_list", "type": "BlobArray", "value": "At128"}));
    let parsed_at_128 = parse_list_response(serde_json::Value::Array(list_at_128).to_string().as_bytes()).unwrap();
    assert_eq!(parsed_at_128.names, vec!["At128"]);

    // 128 unrelated items + 1 valid item at index 128 (129th item) -> ignored past MAX_JSON_ITEMS=128.
    let mut list_over_128: Vec<serde_json::Value> =
        (0..128).map(|i| serde_json::json!({"name": format!("other_{i}"), "type": "String", "value": "x"})).collect();
    list_over_128.push(serde_json::json!({"name": "roaming_signature_list", "type": "BlobArray", "value": "Past128"}));
    let parsed_over_128 = parse_list_response(serde_json::Value::Array(list_over_128).to_string().as_bytes()).unwrap();
    assert!(parsed_over_128.names.is_empty(), "item #129 must be ignored by MAX_JSON_ITEMS=128 cap");

    // Same 128 / 129 boundary for parse_signature_response.
    let mut sig_at_128: Vec<serde_json::Value> =
        (0..127).map(|i| serde_json::json!({"name": format!("other_{i}"), "type": "String", "secondaryKey": "htm", "value": "<p>x</p>"})).collect();
    sig_at_128.push(serde_json::json!({"name": "Work", "type": "String", "secondaryKey": "htm", "value": "<p>At128</p>"}));
    let body_at_128 = parse_signature_response(serde_json::Value::Array(sig_at_128).to_string().as_bytes(), "Work").unwrap();
    assert_eq!(body_at_128.html.as_deref(), Some("<p>At128</p>"));

    let mut sig_over_128: Vec<serde_json::Value> =
        (0..128).map(|i| serde_json::json!({"name": format!("other_{i}"), "type": "String", "secondaryKey": "htm", "value": "<p>x</p>"})).collect();
    sig_over_128.push(serde_json::json!({"name": "Work", "type": "String", "secondaryKey": "htm", "value": "<p>Past128</p>"}));
    assert_eq!(
        parse_signature_response(serde_json::Value::Array(sig_over_128).to_string().as_bytes(), "Work"),
        Err(OutlookSignatureError::NotFound),
        "item #129 must be ignored by MAX_JSON_ITEMS=128 cap"
    );
}

#[test]
fn oversized_body_exceeding_caps_returns_too_large_while_large_rtf_under_2mib_succeeds() {
    let standin = StandIn::start().unwrap();
    let account = m365_account(OWNER);

    // List body > 256 KiB -> TooLarge (literal byte limits so raising the constants fails here).
    standin.state().faults.push_back(Fault::RawBody(vec![b' '; 256 * 1024 + 1]));
    assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::TooLarge));

    // Single-signature body > 2 MiB -> TooLarge.
    standin.state().faults.push_back(Fault::RawBody(vec![b' '; 2 * 1024 * 1024 + 1]));
    assert_eq!(fetch_signature_at(&standin.url(), &account, TOKEN, "Work"), Err(OutlookSignatureError::TooLarge));

    // Single-signature body ~1.2 MiB (dominated by RTF, well above 256 KiB list cap, under 2 MiB cap) -> Ok
    standin.state().add_signature(StoredSignature {
        name: "BigRtf".into(),
        html: Some("<p>Compact HTML</p>".into()),
        text: Some("Compact text".into()),
        rtf: Some(synthetic_rtf(1_200_000)),
        returned_name: None,
        name_base64_encoded: true,
        include_unknown_items: false,
    });
    let got = fetch_signature_at(&standin.url(), &account, TOKEN, "BigRtf").unwrap();
    assert_eq!(got.html.as_deref(), Some("<p>Compact HTML</p>"));
    assert_eq!(got.text.as_deref(), Some("Compact text"));
}

#[test]
fn malformed_json_and_wrong_top_level_types_return_unexpected_shape() {
    let standin = StandIn::start().unwrap();
    let account = m365_account(OWNER);

    for bad in [b"{not valid json".as_slice(), b"{}", b"\"just a string\"", b"42", b"null"] {
        standin.state().faults.push_back(Fault::RawBody(bad.to_vec()));
        assert_eq!(list_signatures_at(&standin.url(), &account, TOKEN), Err(OutlookSignatureError::UnexpectedShape));

        standin.state().faults.push_back(Fault::RawBody(bad.to_vec()));
        assert_eq!(fetch_signature_at(&standin.url(), &account, TOKEN, "Work"), Err(OutlookSignatureError::UnexpectedShape));
    }
}

#[test]
fn fixed_host_guard_rejects_non_outlook_and_non_loopback_hosts() {
    let account = m365_account(OWNER);

    assert!(may_go_to(&Url::parse("https://outlook.office.com").unwrap()).is_ok());
    assert!(may_go_to(&Url::parse("https://OUTLOOK.OFFICE.COM/ows/v1/x").unwrap()).is_ok());
    assert!(may_go_to(&Url::parse("https://outlook.office.com:443").unwrap()).is_ok());

    for bad in [
        "https://evil.example.org",
        "https://outlook.office.com.evil.example",
        "https://graph.microsoft.com",
        "https://outlook.office.com:8443",
        "https://outlook.office.com..",
        "http://localhost:8080",
        "http://[::1]:8080",
        "https://127.0.0.1:8080",
        "http://127.0.0.1",
    ] {
        let parsed = Url::parse(bad).unwrap();
        assert_eq!(may_go_to(&parsed), Err(OutlookSignatureError::Transport), "may_go_to must refuse {bad}");
        assert_eq!(list_signatures_at(bad, &account, TOKEN), Err(OutlookSignatureError::Transport), "list must refuse {bad}");
        assert_eq!(fetch_signature_at(bad, &account, TOKEN, "Work"), Err(OutlookSignatureError::Transport), "fetch must refuse {bad}");
    }
    // Direct may_go_to guard checks (bypassing Url::parse so plain-HTTP outlook.office.com is directly pinned).
    for direct_bad in [
        Url { host: "outlook.office.com".into(), port: 0, secure: false, path: "/".into() },
        Url { host: "outlook.office.com".into(), port: 443, secure: false, path: "/".into() },
        Url { host: "outlook.office.com".into(), port: 8443, secure: true, path: "/".into() },
        Url { host: "outlook.office.com@evil.example".into(), port: 0, secure: true, path: "/".into() },
    ] {
        assert_eq!(may_go_to(&direct_bad), Err(OutlookSignatureError::Transport), "may_go_to must refuse {direct_bad:?}");
    }
    for unparseable_or_plain_remote in [
        "http://outlook.office.com",
        "https://outlook.office.com:8443",
        "https://outlook.office.com@evil.example",
        "http://192.0.2.1:8080",
        "not-a-url",
    ] {
        assert_eq!(
            list_signatures_at(unparseable_or_plain_remote, &account, TOKEN),
            Err(OutlookSignatureError::Transport),
            "list must refuse {unparseable_or_plain_remote}"
        );
        assert_eq!(
            fetch_signature_at(unparseable_or_plain_remote, &account, TOKEN, "Work"),
            Err(OutlookSignatureError::Transport),
            "fetch must refuse {unparseable_or_plain_remote}"
        );
    }

    // Prove refusal happens BEFORE any TCP connection is opened (live loopback listener on localhost).
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let localhost_url = format!("http://localhost:{port}");
    assert_eq!(list_signatures_at(&localhost_url, &account, TOKEN), Err(OutlookSignatureError::Transport));
    assert_eq!(fetch_signature_at(&localhost_url, &account, TOKEN, "Work"), Err(OutlookSignatureError::Transport));
    assert_eq!(listener.accept().map(|_| ()).map_err(|e| e.kind()), Err(std::io::ErrorKind::WouldBlock));
}

#[test]
fn eligibility_and_address_header_injection_rejected_before_sending() {
    let standin = StandIn::start().unwrap();

    // Non-M365 accounts: rejected with NotEligible before sending.
    let google = Account {
        kind: AccountKind::Imap,
        email: OWNER.into(),
        oauth: Some(OAuth { provider: OAuthProvider::Google, ..Default::default() }),
        ..Default::default()
    };
    let microsoft_with_google_oauth = Account {
        kind: AccountKind::Microsoft,
        email: OWNER.into(),
        oauth: Some(OAuth { provider: OAuthProvider::Google, ..Default::default() }),
        ..Default::default()
    };
    let plain_imap = Account { kind: AccountKind::Imap, email: OWNER.into(), oauth: None, ..Default::default() };
    let jmap = Account { kind: AccountKind::Jmap, email: OWNER.into(), ..Default::default() };
    let ews = Account { kind: AccountKind::Exchange, email: OWNER.into(), ..Default::default() };
    let local = Account { kind: AccountKind::Local, email: OWNER.into(), ..Default::default() };
    let shared = Account { shared_of: Some(99), ..m365_account("shared@example.org") };
    let personal = Account {
        email: "person@outlook.com".into(),
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Personal, ..Default::default() }),
        ..m365_account("person@outlook.com")
    };
    for ineligible in [&google, &microsoft_with_google_oauth, &plain_imap, &jmap, &ews, &local, &shared, &personal] {
        assert!(!is_eligible(ineligible));
        assert_eq!(list_signatures_at(&standin.url(), ineligible, TOKEN), Err(OutlookSignatureError::NotEligible));
        assert_eq!(fetch_signature_at(&standin.url(), ineligible, TOKEN, "Work"), Err(OutlookSignatureError::NotEligible));
    }

    // Eligible IMAP account with Microsoft OAuth.
    let imap_m365 = Account {
        kind: AccountKind::Imap,
        email: OWNER.into(),
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() }),
        ..Default::default()
    };
    assert!(is_eligible(&imap_m365));

    // Header injection and malformed addresses: rejected with InvalidAddress before sending.
    for bad_addr in [
        "ada@example.org\r\nX-Injected: evil",
        "ada@example.org\nX-Injected: evil",
        "ada@example.org\r",
        "ada\0@example.org",
        "ada @example.org",
        " ada@example.org",
        "",
        "not-an-address",
        "a@b@example.org",
        "@example.org",
        "ada@",
    ] {
        let injected = m365_account(bad_addr);
        assert_eq!(list_signatures_at(&standin.url(), &injected, TOKEN), Err(OutlookSignatureError::InvalidAddress), "bad address {bad_addr:?}");
        assert_eq!(
            fetch_signature_at(&standin.url(), &injected, TOKEN, "Work"),
            Err(OutlookSignatureError::InvalidAddress),
            "bad address {bad_addr:?}"
        );
    }

    // Unusable bearer tokens rejected before sending.
    let ok_account = m365_account(OWNER);
    for bad_tok in ["", "tok\r\nX-Evil: 1", "tok with space", &"a".repeat(20_000)] {
        assert_eq!(list_signatures_at(&standin.url(), &ok_account, bad_tok), Err(OutlookSignatureError::Unauthorized));
    }

    // Invalid signature names rejected before sending.
    for bad_name in ["", "   ", "bad\r\nname", &"n".repeat(257)] {
        assert_eq!(fetch_signature_at(&standin.url(), &ok_account, TOKEN, bad_name), Err(OutlookSignatureError::NotFound), "bad name {bad_name:?}");
    }

    // Personal Outlook.com account with oauth: None is still ineligible.
    let personal_no_oauth = Account { kind: AccountKind::Microsoft, email: "person@outlook.com".into(), oauth: None, ..Default::default() };
    assert!(!is_eligible(&personal_no_oauth));
    assert_eq!(list_signatures_at(&standin.url(), &personal_no_oauth, TOKEN), Err(OutlookSignatureError::NotEligible));

    assert!(standin.requests().is_empty(), "no request may be sent for rejected inputs");
}

#[test]
fn standin_strict_contract_rejects_wrong_headers_method_path_and_islargesetting() {
    let standin = StandIn::start().unwrap();
    standin.state().add_signature(StoredSignature::synthetic("Work", "<p>Hi</p>", "Hi"));

    let port = standin.port;

    // POST -> 405
    let (status, _) = raw_http(
        port,
        &format!(
            "POST {SETTINGS_PATH}?settingname=Work HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nx-islargesetting: true\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 405);

    // Wrong path -> 404
    let (status, _) = raw_http(
        port,
        &format!(
            "GET /ows/v1/wrong?settingname=Work HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nx-islargesetting: true\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 404);

    // Wrong token -> 401
    let (status, _) = raw_http(
        port,
        &format!(
            "GET {SETTINGS_PATH}?settingname=Work HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer wrong\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nx-islargesetting: true\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 401);

    // Missing mailbox headers -> 400
    let (status, _) = raw_http(
        port,
        &format!(
            "GET {SETTINGS_PATH}?settingname=Work HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-islargesetting: true\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 400);

    // Spike B contract: item fetch with x-islargesetting: false -> 404
    let (status, _) = raw_http(
        port,
        &format!(
            "GET {SETTINGS_PATH}?settingname=Work HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nx-islargesetting: false\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 404);

    // Spike B contract: item fetch without x-islargesetting -> 404
    let (status, _) = raw_http(
        port,
        &format!(
            "GET {SETTINGS_PATH}?settingname=Work HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 404);

    // List fetch with x-islargesetting: true -> 400
    let (status, _) = raw_http(
        port,
        &format!(
            "GET {SETTINGS_PATH}?settingname=roaming_signature_list,roaming_new_signature,roaming_reply_signature HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nx-islargesetting: true\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 400);

    // CORR F4: percent-encoded commas (%2C) must NOT be accepted as the raw comma-separated list query.
    let (status, _) = raw_http(
        port,
        &format!(
            "GET {SETTINGS_PATH}?settingname=roaming_signature_list%2Croaming_new_signature%2Croaming_reply_signature HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nx-anchormailbox: {OWNER}\r\nx-owa-explicitlogonuser: {OWNER}\r\nx-islargesetting: false\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(status, 404, "StandIn must match LIST_SETTING against raw unencoded query value, not decoded %2C");
}

#[test]
fn error_debug_and_display_and_body_debug_never_leak_secrets_addresses_or_bodies() {
    let variants = [
        OutlookSignatureError::NotEligible,
        OutlookSignatureError::InvalidAddress,
        OutlookSignatureError::Unauthorized,
        OutlookSignatureError::ConsentNeeded,
        OutlookSignatureError::NotFound,
        OutlookSignatureError::RateLimited { retry_after_secs: Some(30) },
        OutlookSignatureError::RateLimited { retry_after_secs: None },
        OutlookSignatureError::TooLarge,
        OutlookSignatureError::UnexpectedShape,
        OutlookSignatureError::Transport,
    ];
    for err in variants {
        let dbg = format!("{err:?}");
        let disp = format!("{err}");
        for text in [&dbg, &disp] {
            assert!(!text.contains(TOKEN), "{text}");
            assert!(!text.contains(OWNER), "{text}");
            assert!(!text.contains("SYNTHETIC_RTF_CANARY"), "{text}");
            assert!(!text.contains("<table"), "{text}");
        }
    }

    let body = RoamingSignatureBody { name: "Work".into(), html: Some("<p>SECRET_HTML_MARKER</p>".into()), text: Some("SECRET_TEXT_MARKER".into()) };
    let dbg = format!("{body:?}");
    assert!(!dbg.contains("SECRET_HTML_MARKER"), "{dbg}");
    assert!(!dbg.contains("SECRET_TEXT_MARKER"), "{dbg}");
    assert!(dbg.contains("html_bytes: Some(25)"), "{dbg}");
    assert!(dbg.contains("text_bytes: Some(18)"), "{dbg}");
}
