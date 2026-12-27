//! A client of `confu serve` and `confu mcp`: a child process spoken to one
//! line at a time.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};

use confu_json::Value;

pub struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Client {
    pub fn start(args: &[&str], folder: &Path) -> Self {
        Self::spawn(args, folder, Stdio::inherit())
    }

    #[allow(dead_code)] // Only the CLI suite inspects stderr.
    pub fn capture_errors(args: &[&str], folder: &Path) -> (Self, ChildStderr) {
        let mut client = Self::spawn(args, folder, Stdio::piped());
        let stderr = client.child.stderr.take().unwrap();
        (client, stderr)
    }

    fn spawn(args: &[&str], folder: &Path, stderr: Stdio) -> Self {
        // The suites speak to the tools that work with IDs.
        let full = args.first() == Some(&"mcp") && !args.contains(&"--tools");
        let mut child = Command::new(env!("CARGO_BIN_EXE_confu"))
            .args(args)
            .args(if full { &["--tools", "full"][..] } else { &[] })
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }

    /// Its input, for a client that sends from a thread of its own.
    #[allow(dead_code)] // Only the CLI suite sends ahead.
    pub fn input(&mut self) -> ChildStdin {
        self.input.take().unwrap()
    }

    pub fn send(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    pub fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "no reply");
        confu_json::parse(&line).unwrap()
    }

    pub fn ask(&mut self, line: &str) -> Value {
        self.send(line);
        self.read()
    }

    /// Closes the input; the lines still to come, and whether it exited 0.
    pub fn close(mut self) -> (Vec<Value>, bool) {
        drop(self.input.take());
        let rest = self
            .output
            .lines()
            .map(|l| confu_json::parse(&l.unwrap()).unwrap())
            .collect();
        (rest, self.child.wait().unwrap().success())
    }
}

/// An empty folder of the test's own.
pub fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("confu-stdio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

pub fn at<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(value, |v, key| match v {
        Value::Array(items) => &items[key.parse::<usize>().unwrap()],
        _ => v
            .get(key)
            .unwrap_or_else(|| panic!("no `{path}` in {value}")),
    })
}

pub fn text(value: &Value, path: &str) -> String {
    at(value, path).as_str().unwrap().to_owned()
}

/// Asks `job` until it ends; how far it said it was on the way, and its end.
#[allow(dead_code)]
pub fn until_done(c: &mut Client, job: &str) -> (Vec<f64>, Value) {
    let mut told = Vec::new();
    loop {
        let got = c.ask(&format!(
            r#"{{"id":90,"method":"jobs.get","params":{{"job":"{job}"}}}}"#
        ));
        told.push(at(&got, "result.progress").as_f64().unwrap());
        if !matches!(text(&got, "result.state").as_str(), "queued" | "running") {
            return (told, got);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}
