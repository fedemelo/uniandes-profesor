//! Runs untrusted code inside throwaway, hardened Docker containers.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const IMAGE: &str = "uniandes-autograder";

const HARDENING: [&str; 14] = [
    "--network",
    "none",
    "--memory",
    "256m",
    "--cpus",
    "1",
    "--pids-limit",
    "128",
    // 64 MB per written file, so a runaway write loop can't fill the host's disk.
    "--ulimit",
    "fsize=67108864",
    "--cap-drop",
    "ALL",
    "--security-opt",
    "no-new-privileges",
];

/// How much of each output stream is kept, well above any legitimate output. The container's memory
/// limit doesn't cover what this process buffers, so a runaway print loop needs its own cap.
const MAX_OUTPUT_BYTES: usize = 10 * 1024 * 1024;
const READ_CHUNK_BYTES: usize = 64 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const WARM_UP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    TimedOut,
    /// Killed for printing more than the output cap.
    TooMuchOutput,
}

impl Exit {
    pub fn is_success(self) -> bool {
        self == Self::Code(0)
    }

    pub fn was_stopped(self) -> bool {
        matches!(self, Self::TimedOut | Self::TooMuchOutput)
    }

    pub fn code(self) -> Option<i32> {
        match self {
            Self::Code(code) => Some(code),
            Self::TimedOut | Self::TooMuchOutput => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub elapsed: Duration,
    pub exit: Exit,
}

pub trait Sandbox: Sync {
    /// Runs a command in `workdir`, stopping it at the timeout.
    fn run(
        &self,
        workdir: &Path,
        command: &[String],
        stdin: &[u8],
        timeout: Duration,
    ) -> io::Result<Outcome>;
}

#[derive(Debug, Clone, Copy)]
pub struct Docker;

impl Docker {
    /// Runs one throwaway container, so that Docker's cold start, which can take seconds, doesn't
    /// count against the first thing measured.
    pub fn warm_up(self) -> anyhow::Result<()> {
        let workdir = tempfile::tempdir()?;
        let outcome = self.run(workdir.path(), &["true".to_owned()], b"", WARM_UP_TIMEOUT)?;
        anyhow::ensure!(
            outcome.exit.is_success(),
            "Docker can't run the {IMAGE} image, is it running and did you `make autograder-image`?\n{}",
            String::from_utf8_lossy(&outcome.stderr).trim()
        );
        Ok(())
    }
}

impl Sandbox for Docker {
    fn run(
        &self,
        workdir: &Path,
        command: &[String],
        stdin: &[u8],
        timeout: Duration,
    ) -> io::Result<Outcome> {
        let container = unique_container_name();
        let start = Instant::now();
        let mut client = Command::new("docker")
            .args(["run", "--rm", "-i", "--name", &container])
            .args(HARDENING)
            .arg("-v")
            .arg(format!("{}:/work", workdir.display()))
            .arg(IMAGE)
            .args(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut input = client.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let output = client.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let errors = client.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let overflowed = AtomicBool::new(false);

        thread::scope(|scope| {
            // All three pipes move at once: a program that prints while it still reads would
            // otherwise block on a full stdout while we block on its stdin.
            scope.spawn(move || {
                // A program may exit without reading all its input.
                let _ = input.write_all(stdin);
            });
            let stdout = scope.spawn(|| read_capped(output, &overflowed));
            let stderr = scope.spawn(|| read_capped(errors, &overflowed));

            let stopped = loop {
                if client.try_wait()?.is_some() {
                    break None;
                }
                if overflowed.load(Ordering::Relaxed) {
                    break Some(Exit::TooMuchOutput);
                }
                if start.elapsed() >= timeout {
                    break Some(Exit::TimedOut);
                }
                thread::sleep(POLL_INTERVAL);
            };
            if stopped.is_some() {
                // Killing the client would leave the container running.
                Command::new("docker").args(["kill", &container]).output()?;
            }
            let status = client.wait()?;
            let elapsed = start.elapsed();
            let finished = if overflowed.load(Ordering::Relaxed) {
                Exit::TooMuchOutput
            } else {
                Exit::Code(status.code().unwrap_or(-1))
            };
            Ok(Outcome {
                stdout: stdout.join().expect("reading stdout doesn't panic")?,
                stderr: stderr.join().expect("reading stderr doesn't panic")?,
                elapsed,
                exit: stopped.unwrap_or(finished),
            })
        })
    }
}

/// Reads a stream to its end but keeps only the first bytes. Stopping at the cap would leave the
/// Docker client blocked on a full pipe forever.
fn read_capped(mut stream: impl Read, overflowed: &AtomicBool) -> io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut chunk = vec![0; READ_CHUNK_BYTES];
    loop {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Ok(kept);
        }
        if kept.len() < MAX_OUTPUT_BYTES {
            kept.extend_from_slice(&chunk[..read]);
        }
        if kept.len() >= MAX_OUTPUT_BYTES {
            overflowed.store(true, Ordering::Relaxed);
        }
    }
}

fn unique_container_name() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    format!("{IMAGE}-{}-{now}-{count}", process::id())
}

#[cfg(test)]
pub mod test_support {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;

    /// Answers each run with the next of its prepared outcomes; the last one repeats.
    pub struct FakeSandbox {
        outcomes: Mutex<VecDeque<Outcome>>,
        pub runs: AtomicU64,
    }

    impl FakeSandbox {
        pub fn new(outcomes: impl IntoIterator<Item = Outcome>) -> Self {
            Self { outcomes: Mutex::new(outcomes.into_iter().collect()), runs: AtomicU64::new(0) }
        }
    }

    impl Sandbox for FakeSandbox {
        fn run(&self, _: &Path, _: &[String], _: &[u8], _: Duration) -> io::Result<Outcome> {
            self.runs.fetch_add(1, Ordering::Relaxed);
            let mut outcomes = self.outcomes.lock().unwrap();
            if outcomes.len() > 1 {
                Ok(outcomes.pop_front().unwrap())
            } else {
                Ok(outcomes[0].clone())
            }
        }
    }

    pub fn outcome(stdout: &str, exit: Exit) -> Outcome {
        Outcome {
            stdout: stdout.as_bytes().to_vec(),
            stderr: b"boom".to_vec(),
            elapsed: Duration::from_millis(100),
            exit,
        }
    }
}

/// Real containers running tiny synthetic programs. They pass without checking anything when Docker
/// isn't running or the image isn't built.
#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn run(
        files: &[(&str, &str)],
        command: &[&str],
        stdin: &[u8],
        seconds: u64,
    ) -> Option<Outcome> {
        let found = Command::new("docker").args(["image", "ls", "--quiet", IMAGE]).output();
        if !found.is_ok_and(|output| output.status.success() && !output.stdout.is_empty()) {
            eprintln!("skipped: Docker isn't running or {IMAGE} isn't built");
            return None;
        }
        let workdir = tempfile::tempdir().unwrap();
        for (name, content) in files {
            fs::write(workdir.path().join(name), content).unwrap();
        }
        let command: Vec<String> = command.iter().map(ToString::to_string).collect();
        let timeout = Duration::from_secs(seconds);
        Some(Docker.run(workdir.path(), &command, stdin, timeout).unwrap())
    }

    fn run_python(code: &str, stdin: &[u8], seconds: u64) -> Option<Outcome> {
        run(&[("main.py", code)], &["python3", "main.py"], stdin, seconds)
    }

    #[test]
    fn runs_python_and_captures_stdout() {
        let code = "print(sum(int(x) for x in input().split()))";
        let Some(outcome) = run_python(code, b"2 3 4", 20) else { return };

        assert_eq!(outcome.exit, Exit::Code(0));
        assert_eq!(outcome.stdout, b"9\n");
    }

    #[test]
    fn the_timeout_actually_kills_the_container() {
        let Some(outcome) = run_python("import time\ntime.sleep(30)", b"", 1) else { return };

        assert_eq!(outcome.exit, Exit::TimedOut);
        assert!(outcome.elapsed < Duration::from_secs(10), "{:?}", outcome.elapsed);
    }

    #[test]
    fn the_network_is_disabled() {
        let code = "import socket\ns = socket.socket()\ns.settimeout(3)\n\
                    try:\n    s.connect(('8.8.8.8', 53))\n    print('connected')\n\
                    except OSError:\n    print('blocked')\n";
        let Some(outcome) = run_python(code, b"", 20) else { return };

        assert_eq!(outcome.stdout, b"blocked\n");
    }

    #[test]
    fn runaway_output_is_cut_short() {
        let Some(outcome) = run_python("while True:\n    print('x' * 1000)", b"", 30) else {
            return;
        };

        assert_eq!(outcome.exit, Exit::TooMuchOutput);
        assert!(outcome.stdout.len() <= MAX_OUTPUT_BYTES + READ_CHUNK_BYTES);
        assert!(outcome.elapsed < Duration::from_secs(25), "{:?}", outcome.elapsed);
    }

    #[test]
    fn large_input_interleaved_with_output_does_not_deadlock() {
        let code = "import sys\nfor line in sys.stdin:\n    sys.stdout.write(line)\n";
        let lines: Vec<String> = (0..200_000).map(|i| format!("line {i}\n")).collect();
        let input = lines.concat();
        let Some(outcome) = run_python(code, input.as_bytes(), 30) else { return };

        assert_eq!(outcome.exit, Exit::Code(0));
        assert!(outcome.stdout == input.as_bytes());
    }

    #[test]
    fn compiles_and_runs_c() {
        let code = "#include <stdio.h>\n\
                    int main(){int a,b;scanf(\"%d %d\",&a,&b);printf(\"%d\\n\",a+b);return 0;}";
        let script = ["sh", "-c", "gcc -O2 -o main main.c && ./main"];
        let Some(outcome) = run(&[("main.c", code)], &script, b"2 3", 30) else { return };

        assert_eq!(outcome.stdout, b"5\n");
    }

    #[test]
    fn compiles_and_runs_java() {
        let code = "public class Solution { public static void main(String[] a) {\n\
                    var s = new java.util.Scanner(System.in);\n\
                    System.out.println(s.nextInt() + s.nextInt()); } }";
        let script = ["sh", "-c", "javac Solution.java && java Solution"];
        let Some(outcome) = run(&[("Solution.java", code)], &script, b"2 3", 40) else { return };

        assert_eq!(outcome.stdout, b"5\n");
    }
}
