use freepinpaste::translation::{Input, Output, Provider, TranslationConfig, models, run};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

#[test]
fn config_and_key_scope() {
    let c: freepinpaste::config::Config = toml::from_str("pin_shortcut = 'F4'").unwrap();
    assert_eq!(c.translation.target_language, "简体中文");
    let mut custom = TranslationConfig {
        provider: Provider::Custom,
        custom_base_url: "https://example.org/v1/".into(),
        ..Default::default()
    };
    let first = custom.credential_id().unwrap();
    custom.custom_base_url = "https://example.org/v1".into();
    assert_eq!(first, custom.credential_id().unwrap());
    custom.custom_base_url = "https://another.example/v1".into();
    assert_ne!(first, custom.credential_id().unwrap());
    for bad in [
        "http://example.org/v1",
        "https://name:password@example.org/v1",
        "https://example.org/v1?key=abc",
    ] {
        custom.custom_base_url = bad.into();
        assert!(custom.base_url().is_err());
    }
}

#[test]
fn translation_uses_selection_or_unmodified_full_text() {
    let text = "😀\n译文";
    for (range, expected) in [(0..0, text), (5..text.len(), "译文")] {
        assert!(
            matches!(Input::from_selection(text,range,false).unwrap(), Input::Translate(s) if s == expected)
        );
    }
    assert!(Input::from_selection(text, 0..0, true).is_err());
}

#[test]
fn compatible_channel_lists_models_and_returns_contextual_dictionary() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = TranslationConfig {
        provider: Provider::Custom,
        custom_base_url: format!("http://{}/v1/", listener.local_addr().unwrap()),
        model: "mock-chat".into(),
        ..Default::default()
    };
    let server = thread::spawn(move || {
        for method in [
            "GET /v1/models",
            "POST /v1/chat/completions",
            "POST /v1/chat/completions",
        ] {
            let (mut sock, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&sock);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            assert!(headers.starts_with(method));
            let lower = headers.to_ascii_lowercase();
            assert!(lower.contains("authorization: bearer mock-key\r\n"));
            let reply = if method.starts_with("GET") {
                json!({"data":[{"id":"mock-chat"}]})
            } else {
                let len = lower
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .unwrap()
                    .trim()
                    .parse::<usize>()
                    .unwrap();
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(body["model"], "mock-chat");
                assert!(
                    body["messages"][0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("简体中文")
                );
                let user = body["messages"][1]["content"].as_str().unwrap();
                let content = if user == "Good morning!" {
                    "早上好！".to_owned()
                } else {
                    assert_eq!(
                        serde_json::from_str::<Value>(user).unwrap(),
                        json!({"Selection":"ruft","Paragraphs":"Er ruft seine Mutter an."})
                    );
                    json!({"词条":"anrufen", "音标":"/ˈanˌʁuːfn̩/", "词性":"verb", "释义":"打电话",
                        "句子":"Er ruft seine Mutter an.", "句中词形":"[{\"text\":\"ruft\"},{\"text\":\"an\"}]",
                        "句子翻译":"他给母亲打电话。", "记忆技巧":"", "难度":"A1"}).to_string()
                };
                json!({"choices":[{"message":{"content":content}}]})
            };
            let reply = reply.to_string();
            write!(sock,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(), reply).unwrap();
        }
    });
    assert_eq!(models(&config, "mock-key").unwrap(), ["mock-chat"]);
    let text = "前段 ruft\r\n \r\nEr ruft seine Mutter an.\n\n后段";
    let start = text.rfind("ruft").unwrap();
    let input = Input::from_selection(text, start..start + 4, true).unwrap();
    let Output::Dictionary(entry) = run(&config, "mock-key", input).unwrap() else {
        panic!("expected dictionary")
    };
    assert_eq!(entry.phonetic, "/ˈanˌʁuːfn̩/");
    assert_eq!(
        entry
            .highlights()
            .iter()
            .map(|r| &entry.sentence[r.clone()])
            .collect::<Vec<_>>(),
        ["ruft", "an"]
    );
    let input = Input::from_selection("Good morning!", 0..0, false).unwrap();
    assert!(
        matches!(run(&config, "mock-key", input).unwrap(), Output::Translation(t) if t == "早上好！")
    );
    server.join().unwrap();
}
