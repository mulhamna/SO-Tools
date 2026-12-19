use crate::Error;
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Method, Response, Server};

pub struct Demo {
    dir: tempfile::TempDir,
    pub file: PathBuf,
    pub endpoint: String,
    server: Arc<Server>,
    child: Option<Child>,
    next: Instant,
    sequence: u64,
}

impl Demo {
    pub fn new() -> Result<Self, Error> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("demo.tsv");
        fs::write(&file, "")?;
        let server = Arc::new(Server::http("127.0.0.1:0").map_err(|e| e.to_string())?);
        let endpoint = format!("http://{}/demo", server.server_addr());
        let receiver = server.clone();
        thread::spawn(move || {
            while let Ok(mut request) = receiver.recv() {
                if request.method() == &Method::Get && request.url() == "/health" {
                    let _ = request.respond(Response::empty(200));
                    continue;
                }
                let mut body = Vec::new();
                let accepted = request.method() == &Method::Post
                    && request.url() == "/demo"
                    && request.body_length().is_some_and(|n| n <= 65536)
                    && request
                        .as_reader()
                        .take(65537)
                        .read_to_end(&mut body)
                        .is_ok()
                    && serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&body)
                        .is_ok();
                let _ = request.respond(Response::empty(if accepted { 204 } else { 400 }));
            }
        });
        Ok(Self {
            dir,
            file,
            endpoint,
            server,
            child: None,
            next: Instant::now(),
            sequence: 0,
        })
    }

    pub fn state(&self) -> PathBuf {
        self.dir.path().join("demo.cursor")
    }

    pub fn start(&mut self, file: &str, endpoint: &str, payload: &str) -> Result<(), Error> {
        if std::path::Path::new(file) != self.file || endpoint != self.endpoint {
            return Err("Pengiriman demo memerlukan file TSV dan URL lokal bawaan.".into());
        }
        let stop = self.dir.path().join("worker.stop");
        if stop.exists() {
            fs::remove_file(&stop)?;
        }
        self.child = Some(
            Command::new(std::env::current_exe()?)
                .arg(&self.file)
                .arg(self.state())
                .env("INGEST_URL", endpoint)
                .env("SENDER_TOKEN", "demo")
                .env("SO_TOOLS_PAYLOAD", payload)
                .env("SO_TOOLS_STOP", stop)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?,
        );
        self.next = Instant::now();
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), Error> {
        fs::write(self.dir.path().join("worker.stop"), "")?;
        Ok(())
    }

    pub fn tick(&mut self) -> Result<bool, Error> {
        let Some(child) = self.child.as_mut() else {
            return Ok(false);
        };
        if let Some(status) = child.try_wait()? {
            self.child = None;
            if !status.success() {
                return Err(format!("Proses demo berhenti ({status}).").into());
            }
            return Ok(false);
        }
        if Instant::now() >= self.next && !self.dir.path().join("worker.stop").exists() {
            self.sequence += 1;
            let n = self.sequence;
            writeln!(
                fs::OpenOptions::new().append(true).open(&self.file)?,
                "demo-{n}\tchip-{n}\tFIN\t2026-01-01T00:{:02}:{:02}Z",
                n / 60 % 60,
                n % 60
            )?;
            self.next = Instant::now() + Duration::from_secs(2);
        }
        Ok(true)
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.server.unblock();
    }
}
