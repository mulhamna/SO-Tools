use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    thread,
};

#[test]
fn posts_configured_fields_with_bearer_and_resumes_after_acceptance() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/passings", server.local_addr().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("data.tsv");
    let state = dir.path().join("sender.cursor");
    fs::write(&file, "1\tA\tFIN\t2026-12-18T00:00:00Z\n").unwrap();

    let receiver = thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert!(reader.read_line(&mut headers).unwrap() > 0);
        }
        let headers = headers.to_lowercase();
        assert!(headers.starts_with("post /passings http/1.1\r\n"));
        assert!(headers.contains("\r\nauthorization: bearer demo\r\n"));
        let length = headers
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap();
        let mut body = vec![0; length.parse().unwrap()];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"id":"1","tag":"A","location":"FIN","at":"2026-12-18T00:00:00Z","device":"demo"})
        );
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
    });

    let mut run = Command::new(env!("CARGO_BIN_EXE_so-tools"));
    run.arg(file)
        .arg(state)
        .arg("--once")
        .env("INGEST_URL", endpoint)
        .env("SENDER_TOKEN", "demo")
        .env_remove("SO_TOOLS_STOP")
        .env(
            "SO_TOOLS_PAYLOAD",
            r#"{"names":{"chip":"tag"},"extra":{"device":"demo"}}"#,
        );
    assert!(run.status().unwrap().success());
    receiver.join().unwrap();
    assert!(run.status().unwrap().success());
}
