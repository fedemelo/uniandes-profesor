# Autograder

Grades homework and project code submissions (Python, Java, or C) against the test cases under
`homework/N-nombre/tests/` or `proyectos/parte-N/tests/`, running untrusted student code inside sandboxed, network-disabled
Docker containers.

Not covered here: Brightspace API integration (submissions are downloaded by hand for now),
grading the PDF portion of each deliverable (stays manual), and converting a pass count into an
actual point value in the gradebook (also manual).

Each homework's `entrada-salida.tex` requires a single file, stdin/stdout only. A Java submission
using a `package` declaration or split across multiple `.java` files won't compile/run here as a
result (it's staged and compiled standalone) — that's the student not following the stated
contract, treated as an earned failure rather than something the autograder works around.

## Setup

Build the sandbox image once (and again whenever `docker/Dockerfile` changes):

```
make autograder-image
```

## Downloading submissions

In Brightspace, open the assignment's submissions and download all of them as a zip. The zip
contains a subfolder per student, each with the student's code file and PDF, sometimes zipped
again by the student themselves.

Drop that zip, unmodified, into:

```
homework/<homework-slug>/estudiantes/entregas/
```

e.g. `homework/2-dividir-y-conquistar/estudiantes/entregas/Tarea semana 2 ... .zip`. Exactly one zip
should live in that folder at a time.

### Late / off-Brightspace submissions

For students who send you their work another way instead of through Brightspace, drop each
student's zip (whatever they sent you, as-is) into:

```
homework/<homework-slug>/estudiantes/entregas/late-submissions/
```

one zip per student. These zips don't carry Brightspace's `id-course - Name - timestamp` folder
naming, so you also need a `mapping.csv` in that same folder mapping each zip's filename to the
student's name:

```
zip,name
Tarea 2.zip,Ana Pérez Gómez
```

Grading fails fast (before touching anything) if a zip in `late-submissions/` has no matching row
in `mapping.csv`. Late submissions are folded into the same run as the Brightspace group — they
show up in the same summary, CSV, and JSON output, tagged with a "late submission" note; there's
no separate timestamp or Brightspace ID for them (that ID is Brightspace's internal one anyway,
not the university ID, so it isn't meaningful even for on-time submissions). If a late submission's
name matches an on-time one, both are kept and a warning is printed so you can check for a
duplicate by hand.

## Grading

```
make grade A=2-dividir-y-conquistar
```

Run from the offering's root. This extracts the zip into the homework's `estudiantes/calificacion/work/`
(scratch, wiped on every run), locates each student's code file, detects its language, compiles it if needed, and runs
it against every `homework/2-dividir-y-conquistar/tests/case_*.in` fixture inside a fresh
container per run (`--rm`, `--network none`, memory/CPU/PID limits, no new privileges, dropped
capabilities). Submissions are graded concurrently (`--workers`, default 8); test cases within one
submission run sequentially. Afterwards, every case a submission lost to a timeout or an
out-of-memory kill is run again with nothing else running, and that second result counts: under
the concurrent load, a stall on the host can push even a 0.3s case past the deadline.

The per-test-case timeout is auto-calibrated from the reference solution's own slowest case
(20x margin) unless `--timeout` is passed explicitly. A pass/fail summary prints to stdout;
in the homework's `estudiantes/calificacion/autograder/`, `<timestamp>.csv` (gradebook-friendly summary),
`<timestamp>.json` (per-case pass/fail, elapsed time, return code), and `<timestamp>-meta.json`
(run provenance, see below) are all saved together.

Useful flags: `--timeout`, `--submissions` (a zip or folder to grade instead of auto-discovering the
zip in `estudiantes/entregas/`), `--workers`.

### Complexity check

A correctness-only grading pass can't tell a genuinely `O(n log n)` solution from an `O(n^2)` one
that's just fast enough to sneak under the timeout at the stated max `n` (verified: a
deliberately-quadratic Python submission was flagged cleanly by this check even in a case where it
happened to also fail two correctness cases on timeout — the complexity check's diagnosis was
unambiguous where the raw pass count alone would have looked like "two wrong answers"). It times
both the reference solution and every submission across a doubling size schedule and flags anyone
whose time at the largest size is far above the reference's.

This runs **automatically** after every grading run, for any assignment whose `grading.toml`
has a `[complexity]` table (see "Notes for extending" below), sharing that run's timestamp. Pass
`--skip-complexity` to skip it. It saves
`<timestamp>-complexity.csv` and `<timestamp>-complexity-meta.json` alongside the grading output.

To re-run just the complexity check on its own (e.g. with a different `--sizes` schedule, without
re-grading correctness):

```
make complexity A=2-dividir-y-conquistar
```

## Projects

Project parts are graded the same way, under the slug `parte-N`. The slug points the autograder at
`proyectos/parte-N/`, whose reference solution is `solucion/ProblemaPN.py` and whose fixtures live
in `tests/`, just like a homework's.

Two things usually differ from a homework:

- **The submissions are already unpacked**, one folder per group. Pass that folder instead of a zip;
  each subfolder is one submission, named after the folder:

  ```
  make grade A=parte-1 ARGS="--submissions proyectos/parte-1/estudiantes/entregas"
  ```

  The folders are copied into `work/` before anything else happens, so the originals stay
  untouched. A late group is just one more folder, so `late-submissions/` doesn't apply here.

- **The agreed test cases come as one multi-case file** with one expected line per case (the shape
  another professor's `P1_cases.in` / `P1_expected.out` have). Split them into single-case fixtures first, so
  each case passes or fails on its own instead of one crash costing all of them:

  ```
  make split-cases A=parte-1 ARGS="P1_cases.in P1_expected.out --prefix colega"
  ```

  This writes `case_colega_0001.in/.out` onward next to our own `case_NN` fixtures, and both sets
  are graded together. It needs a `[cases]` table in the part's
  `grading.toml` (see below).

## Run provenance

Every grading or complexity run also saves a `*-meta.json`: which zip or folder was graded (name +
SHA-256),
which autograder git commit ran it (and whether the working tree was dirty), which Docker image ID
was used, and the grading parameters (timeout/threshold/sizes). If a student disputes a grade
later, this is what lets you reconstruct exactly what happened — the CSV/JSON results and their
meta file share the same timestamp.

## Testing

```
cargo test
```

Most tests need no Docker. Those in `src/autograder/sandbox.rs` run real containers against tiny
synthetic snippets (never real student data) to check the sandboxing guarantees that matter: the
timeout kills the container, the network is disabled, and each language compiles and runs. They skip
themselves if Docker isn't running or the image isn't built.

## Notes for extending

- `src/autograder/language.rs` is where Python/Java/C support lives. Add a `Language` variant to support
  another one.
- An assignment describes its input in an optional `grading.toml` next to its `tests/`:

  ```toml
  # Turns on the complexity check.
  [complexity]
  seed_case = "case_17.in"     # a large test case, scaled down to every size
  scaler = "truncate-array"    # or "restrict-permutation"

  # Lets split-cases tell one case from the next.
  [cases]
  lines = 2                    # lines every case has
  extra_lines_field = 2        # optional: which number of the first line, from 0, says how many more follow
  ```

  An input with another shape needs a new `Scaler` variant in `src/autograder/assignment.rs`.
- `Assignment::find` maps a slug to its folder and reference solution.
- Every `estudiantes/` folder must be gitignored: it holds real student names and code.
