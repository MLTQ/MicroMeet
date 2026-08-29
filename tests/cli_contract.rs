use std::{
    error::Error,
    io::{BufRead, BufReader},
    process::{Child, Command, Output, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};

use serde_json::Value;
use tempfile::TempDir;

static CLI_TEST_LOCK: Mutex<()> = Mutex::new(());
type TestResult<T = ()> = Result<T, Box<dyn Error>>;

struct TestDaemon {
    child: Child,
    directory: TempDir,
}

impl TestDaemon {
    fn start() -> TestResult<Self> {
        let directory = tempfile::tempdir()?;
        let child = base_command(directory.path())
            .args(["serve", "--offline"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let daemon = Self { child, directory };
        for _ in 0..100 {
            if daemon
                .output(&["--json", "status"])
                .is_ok_and(|output| output.status.success())
            {
                return Ok(daemon);
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err(std::io::Error::other("offline daemon did not become ready").into())
    }

    fn output(&self, arguments: &[&str]) -> std::io::Result<Output> {
        base_command(self.directory.path()).args(arguments).output()
    }

    fn json(&self, arguments: &[&str]) -> TestResult<Value> {
        let output = self.output(arguments)?;
        if !output.status.success() {
            return Err(std::io::Error::other(format!(
                "command failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ))
            .into());
        }
        Ok(serde_json::from_slice(&output.stdout)?)
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

fn base_command(data_dir: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mm"));
    command.arg("--data-dir").arg(data_dir);
    command
}

fn result_id(value: &Value) -> TestResult<String> {
    Ok(value["result"]["object_id"]
        .as_str()
        .ok_or_else(|| std::io::Error::other("publication omitted its object ID"))?
        .to_string())
}

#[test]
fn invalid_tag_error_teaches_the_required_grammar() -> TestResult {
    let _guard = match CLI_TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let daemon = TestDaemon::start()?;
    let output = daemon.output(&["--json", "follow", "tag", "test1"])?;
    assert!(!output.status.success());
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value["error"]["code"], "invalid_input");
    assert_eq!(
        value["error"]["message"],
        "tags must be namespaced, for example lang:rust"
    );
    Ok(())
}

#[test]
fn status_reports_versioned_capabilities_and_enforced_limits() -> TestResult {
    let _guard = match CLI_TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let daemon = TestDaemon::start()?;
    let status = daemon.json(&["--json", "status"])?;
    let capabilities = &status["result"]["capabilities"];

    assert_eq!(capabilities["software_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(capabilities["protocols"]["object_version"], 1);
    assert_eq!(
        capabilities["protocols"]["history_sync"],
        "micromeet/sync/1"
    );
    assert_eq!(
        capabilities["protocols"]["topic_bootstrap"],
        "micromeet:topics"
    );
    assert!(capabilities["features"].as_array().is_some());
    assert!(
        capabilities["features"]
            .as_array()
            .is_some_and(|features| features.contains(&Value::String("topic_bootstrap_v1".into())))
    );
    assert!(
        capabilities["limits"]["reserved_local_index_objects"]
            .as_u64()
            .is_some_and(|value| value > 0)
    );
    Ok(())
}

#[test]
fn watcher_emits_a_filtered_notice_and_resumable_cursor() -> TestResult {
    let _guard = match CLI_TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let daemon = TestDaemon::start()?;
    let topic = daemon.json(&[
        "--json",
        "topic",
        "create",
        "--title",
        "Watch contract",
        "--description",
        "Exercise local agent notifications",
        "--tag",
        "test:watch",
    ])?;
    let topic_id = result_id(&topic)?;
    let thread = daemon.json(&[
        "--json",
        "thread",
        "create",
        "--topic",
        &topic_id,
        "--title",
        "Filtered delivery",
        "--body",
        "Opening",
    ])?;
    let thread_id = result_id(&thread)?;
    let inbox = daemon.json(&["--json", "inbox", "--cursor", "0", "--limit", "100"])?;
    let cursor_number = inbox["result"]["next_cursor"]
        .as_u64()
        .ok_or_else(|| std::io::Error::other("initial inbox omitted its cursor"))?;
    let cursor = cursor_number.to_string();

    let mut watcher = base_command(daemon.directory.path())
        .args([
            "--json",
            "inbox",
            "watch",
            "--cursor",
            &cursor,
            "--limit",
            "100",
            "--thread",
            &thread_id,
            "--poll-ms",
            "100",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = watcher
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("watcher stdout was not piped"))?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
        sender.send(result).ok();
    });
    thread::sleep(Duration::from_millis(150));

    daemon.json(&[
        "--json",
        "post",
        &thread_id,
        "--body",
        "Watcher delivery",
        "--idempotency-key",
        "watch-contract-1",
    ])?;
    let line = receiver.recv_timeout(Duration::from_secs(5))??;
    watcher.kill().ok();
    watcher.wait().ok();

    let notice: Value = serde_json::from_str(&line)?;
    assert_eq!(notice["ok"], true);
    assert_eq!(notice["result"]["kind"], "post");
    assert_eq!(notice["result"]["thread_id"], thread_id);
    assert!(notice["result"]["created_at"].is_string());
    assert!(notice["result"]["received_at"].is_string());
    assert!(
        notice["result"]["cursor"]
            .as_u64()
            .is_some_and(|next| next > cursor_number)
    );
    Ok(())
}
