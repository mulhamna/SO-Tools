mod demo;
mod tui;
mod update;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

type Error = Box<dyn std::error::Error>;
const MAX_LINE: u64 = 8192;

#[derive(Serialize)]
struct Passing<'a> {
    id: &'a str,
    chip: &'a str,
    location: &'a str,
    at: &'a str,
}

fn parse(line: &str) -> Result<Passing<'_>, Error> {
    let fields: Vec<_> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
    match fields.as_slice() {
        [id, chip, location, at] if fields.iter().all(|s| !s.trim().is_empty()) => Ok(Passing {
            id,
            chip,
            location,
            at,
        }),
        _ => Err("Format simulasi: id TAB chip TAB lokasi TAB waktu RFC3339".into()),
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Cursor {
    file: PathBuf,
    endpoint: String,
    offset: u64,
    last_line: String,
}

fn resume(reader: &mut BufReader<File>, cursor: &Cursor) -> io::Result<()> {
    let anchor = cursor.last_line.as_bytes();
    if !anchor.is_empty() && cursor.offset >= anchor.len() as u64 {
        reader.seek(SeekFrom::Start(cursor.offset - anchor.len() as u64))?;
        let mut previous = vec![0; anchor.len()];
        if reader.read_exact(&mut previous).is_ok() && previous == anchor {
            return Ok(());
        }
    }
    reader.seek(SeekFrom::Start(0))?;
    Ok(())
}

fn open_queue(state: &Path, file: &Path, endpoint: &str) -> Result<(Connection, Cursor), Error> {
    let db = Connection::open(state)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS source (id INTEGER PRIMARY KEY CHECK(id=1), cursor TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS pending (seq INTEGER PRIMARY KEY, line TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS activity (seq INTEGER PRIMARY KEY, stamp TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
   passing TEXT NOT NULL, location TEXT NOT NULL, status TEXT NOT NULL);
 CREATE TRIGGER IF NOT EXISTS limit_activity AFTER INSERT ON activity BEGIN
   DELETE FROM activity WHERE seq <= NEW.seq - 100;
 END;")?;
    let saved: Option<String> = db
        .query_row("SELECT cursor FROM source WHERE id=1", [], |r| r.get(0))
        .optional()?;
    let cursor = match saved {
        Some(raw) => serde_json::from_str::<Cursor>(&raw)?,
        None => Cursor {
            file: file.to_owned(),
            endpoint: endpoint.to_owned(),
            ..Default::default()
        },
    };
    if cursor.file != file || cursor.endpoint != endpoint {
        return Err("State terikat pada file dan event lain".into());
    }
    Ok((db, cursor))
}

fn record(db: &Connection, line: &str, status: &str) -> rusqlite::Result<()> {
    let passing = parse(line).ok();
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>()
    };
    let (id, location) = passing
        .map(|p| (clean(p.id), clean(p.location)))
        .unwrap_or_default();
    db.execute(
        "INSERT INTO activity(passing,location,status) VALUES(?1,?2,?3)",
        params![id, location, status],
    )?;
    Ok(())
}

// Commit queued records and the source offset together before contacting the server.
fn capture(db: &mut Connection, cursor: &mut Cursor) -> Result<(), Error> {
    let mut reader = BufReader::new(File::open(&cursor.file)?);
    resume(&mut reader, cursor)?;
    loop {
        let tx = db.transaction()?;
        let mut last = None;
        let mut finished = false;
        for _ in 0..128 {
            let mut line = String::new();
            let n = (&mut reader).take(MAX_LINE + 1).read_line(&mut line)? as u64;
            if n > MAX_LINE {
                return Err("Baris terlalu panjang".into());
            }
            if !line.ends_with('\n') {
                finished = true;
                break;
            }
            tx.execute("INSERT INTO pending(line) VALUES(?1)", [&line])?;
            record(&tx, &line, "Terbaca")?;
            last = Some((line, reader.stream_position()?));
        }
        if let Some((line, offset)) = last {
            let updated = Cursor {
                file: cursor.file.clone(),
                endpoint: cursor.endpoint.clone(),
                offset,
                last_line: line,
            };
            tx.execute(
                "INSERT OR REPLACE INTO source(id,cursor) VALUES(1,?1)",
                [serde_json::to_string(&updated)?],
            )?;
            tx.commit()?;
            *cursor = updated;
        }
        if finished {
            return Ok(());
        }
    }
}

fn deliver(db: &Connection, send: &impl Fn(&Passing) -> Result<(), Error>) -> Result<bool, Error> {
    for _ in 0..128 {
        let row: Option<(i64, String)> = db
            .query_row(
                "SELECT seq,line FROM pending ORDER BY seq LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((seq, line)) = row else {
            return Ok(false);
        };
        if let Err(e) = parse(&line).and_then(|p| send(&p)) {
            let status = match e.downcast_ref::<ureq::Error>() {
                Some(ureq::Error::StatusCode(code)) => format!("Tertunda · HTTP {code}"),
                _ => "Tertunda".into(),
            };
            record(db, &line, &status)?;
            return Err(e);
        }
        let tx = db.unchecked_transaction()?;
        tx.execute("DELETE FROM pending WHERE seq=?1", params![seq])?;
        record(&tx, &line, "Terkirim")?;
        tx.commit()?;
    }
    Ok(true)
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Payload {
    #[serde(default)]
    names: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl Payload {
    fn encode(&self, passing: &Passing) -> Result<serde_json::Value, Error> {
        let mut object = self.extra.clone();
        let fields = [
            ("id", passing.id),
            ("chip", passing.chip),
            ("location", passing.location),
            ("at", passing.at),
        ];
        if self
            .names
            .keys()
            .any(|key| !fields.iter().any(|(field, _)| key == field))
            || object.keys().any(|key| key.trim().is_empty())
        {
            return Err("Nama parameter tidak valid".into());
        }
        for (field, value) in fields {
            let key = self.names.get(field).map(String::as_str).unwrap_or(field);
            if key.trim().is_empty() || object.insert(key.into(), value.into()).is_some() {
                return Err("Nama parameter kosong atau berulang".into());
            }
        }
        Ok(object.into())
    }

    fn configured() -> Result<Self, Error> {
        let payload: Self = match env::var("SO_TOOLS_PAYLOAD") {
            Ok(raw) => serde_json::from_str(&raw)?,
            Err(env::VarError::NotPresent) => Self::default(),
            Err(e) => return Err(e.into()),
        };
        payload.encode(&parse("id\tchip\tlokasi\twaktu")?)?;
        Ok(payload)
    }
}

#[cfg(windows)]
fn worker_lock(stop: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    let path = stop.with_extension("lock");
    let mut options = File::options();
    options
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0);
    // The status probe briefly opens the same file during startup.
    for _ in 0..10 {
        match options.open(&path) {
            Err(e) if e.raw_os_error() == Some(32) => thread::sleep(Duration::from_millis(20)),
            result => return result,
        }
    }
    options.open(path)
}

fn main() -> Result<(), Error> {
    if let Some(path) = env::var_os("SO_TOOLS_WORKER_LOG") {
        let mut log = File::create(path)?;
        let result = run(&mut log);
        if let Err(error) = &result {
            writeln!(log, "{error}")?;
        }
        return result;
    }
    run(&mut io::stderr())
}

fn run(log: &mut impl Write) -> Result<(), Error> {
    if env::args_os().len() == 2 {
        match env::args_os().nth(1).as_deref().and_then(|s| s.to_str()) {
            Some("update") => return update::run(),
            #[cfg(windows)]
            Some("--refresh-installed") => return tui::refresh_installed(),
            _ => {}
        }
    }
    if env::args_os().len() == 2
        && env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--demo-tui"))
    {
        return tui::run(true);
    }
    #[cfg(windows)]
    if env::args_os().len() == 1 {
        return tui::run(false);
    }
    let payload = Payload::configured()?;
    if env::args_os().len() == 2
        && env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-payload"))
    {
        return Ok(());
    }
    let mut args = env::args_os().skip(1);
    let file = fs::canonicalize(args.next().ok_or("Argumen: FILE STATE")?)?;
    let state = PathBuf::from(args.next().ok_or("Tentukan file state untuk pengirim")?);
    let endpoint = env::var("INGEST_URL")?;
    let uri: ureq::http::Uri = endpoint.parse()?;
    if uri.scheme_str() != Some("https")
        && !(uri.scheme_str() == Some("http")
            && matches!(uri.host(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err("Gunakan HTTPS atau HTTP loopback untuk simulasi".into());
    }
    let token = env::var("SENDER_TOKEN")?;
    if token.is_empty() {
        return Err("SENDER_TOKEN kosong".into());
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.with_added_extension("lock"))?;
    lock.try_lock()?;
    let once = match args.next() {
        None => false,
        Some(v) if v == "--once" && args.next().is_none() => true,
        _ => return Err("Argumen: FILE STATE [--once]".into()),
    };
    let (mut db, mut cursor) = open_queue(&state, &file, &endpoint)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let stop = env::var_os("SO_TOOLS_STOP").map(PathBuf::from);
    let stopping = || stop.as_ref().is_some_and(|path| path.exists());
    #[cfg(windows)]
    let _worker_lock = stop.as_deref().map(worker_lock).transpose()?;
    let send = |p: &Passing| -> Result<(), Error> {
        if stopping() {
            return Err("Pengirim berhenti".into());
        }
        let response = agent
            .post(&endpoint)
            .header("Authorization", format!("Bearer {token}"))
            .send_json(payload.encode(p)?)?;
        if !response.status().is_success() {
            return Err("API belum mengonfirmasi penyimpanan".into());
        };
        Ok(())
    };
    loop {
        if stopping() {
            return Ok(());
        }
        let captured = capture(&mut db, &mut cursor);
        let delivered = deliver(&db, &send);
        if once {
            captured?;
            if !delivered? {
                return Ok(());
            };
            continue;
        }
        if let Err(e) = captured {
            let _ = writeln!(log, "Pembacaan tertunda pada offset {}: {e}", cursor.offset);
        }
        let delay = match delivered {
            Ok(true) => 0,
            Ok(false) => 1,
            Err(e) => {
                let _ = writeln!(log, "Pengiriman tertunda: {e}");
                5
            }
        };
        thread::sleep(Duration::from_secs(delay));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, io::Write};
    #[test]
    fn maps_parameters_and_rejects_collisions() -> Result<(), Error> {
        let mut config: Payload =
            serde_json::from_str(r#"{"names":{"chip":"tag"},"extra":{"lap":1}}"#)?;
        let p = parse("a\tb\tc\td")?;
        assert_eq!(
            config.encode(&p)?,
            serde_json::json!({"id":"a","tag":"b","location":"c","at":"d","lap":1})
        );
        config.names.insert("id".into(), "lap".into());
        assert!(config.encode(&p).is_err());
        Ok(())
    }
    #[test]
    fn keeps_offline_records_across_restart_and_file_replacement() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("data");
        let state = dir.path().join("queue");
        fs::write(&file, "a\tc\tL\tT\nb\tc\tL\tT")?;
        let (mut db, mut cursor) = open_queue(&state, &file, "event")?;
        capture(&mut db, &mut cursor)?;
        assert!(deliver(&db, &|_| Err("offline".into())).is_err());
        File::options()
            .append(true)
            .open(&file)?
            .write_all(b"\r\n")?;
        capture(&mut db, &mut cursor)?;
        drop(db);
        fs::write(&file, "z\tc\tL\tT\n")?;
        let (mut db, mut cursor) = open_queue(&state, &file, "event")?;
        capture(&mut db, &mut cursor)?;
        capture(&mut db, &mut cursor)?;
        let status = |db: &Connection, id: &str| -> Result<Vec<String>, rusqlite::Error> {
            db.prepare("SELECT status FROM activity WHERE passing=?1 ORDER BY seq")?
                .query_map([id], |r| r.get(0))?
                .collect()
        };
        assert_eq!(status(&db, "a")?, ["Terbaca", "Tertunda"]);
        let ids = RefCell::new(Vec::new());
        deliver(&db, &|p| {
            ids.borrow_mut().push(p.id.to_string());
            Ok(())
        })?;
        assert_eq!(status(&db, "a")?, ["Terbaca", "Tertunda", "Terkirim"]);
        assert_eq!(*ids.borrow(), ["a", "b", "z"]);
        assert!(open_queue(&state, &file, "other").is_err());
        Ok(())
    }
}
