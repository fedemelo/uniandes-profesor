//! Derives the per-case timeout from the reference solution.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};

use super::sandbox::{Exit, Sandbox};
use super::test_case::TestCase;

pub const SAFETY_FACTOR: u32 = 20;
const MIN_TIMEOUT: Duration = Duration::from_secs(2);
/// A generous ceiling while timing the reference itself, which is trusted.
const CALIBRATION_TIMEOUT: Duration = Duration::from_secs(60);

/// Times the (Python) reference on every case. A timeout based on what the right algorithm takes
/// catches submissions with the wrong complexity, which a flat one would let through.
pub fn calibrate_timeout(
    reference_solution: &Path,
    cases: &[TestCase],
    sandbox: &dyn Sandbox,
) -> Result<Duration> {
    let workdir = tempfile::tempdir()?;
    fs::copy(reference_solution, workdir.path().join("main.py"))?;
    let command = ["python3", "main.py"].map(str::to_owned);

    let mut slowest = Duration::ZERO;
    for case in cases {
        let outcome = sandbox.run(workdir.path(), &command, &case.input, CALIBRATION_TIMEOUT)?;
        match outcome.exit {
            Exit::Code(_) => slowest = slowest.max(outcome.elapsed),
            Exit::TimedOut => bail!("the reference solution timed out on {}", case.name),
            Exit::TooMuchOutput => {
                bail!("the reference solution printed too much output on {}", case.name)
            }
        }
    }
    Ok((slowest * SAFETY_FACTOR).max(MIN_TIMEOUT))
}
