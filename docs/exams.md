# Exam architecture

An exam is a question bank: each question slot holds one or more variants, and the generator renders
one exam per student, spreading variants and question order as far apart as possible. An exam with
a single variant per question works the same way.

```
exams/
  exam-N/
    config.toml           (name, title, date, num_students, seed, optional prerequisites, optional total_score)
    questions/
      preamble.tex          (optional: extra \usepackage lines for this exam)
      q1/
        v1.tex               (question content; v2.tex etc. for variants)
      q2/
        v1.tex
      ...
    output/
      N-exams.tex           (generated)
      N-exams.pdf           (generated)
    past-exam-N/           (reference material: the actual exam N from a prior semester)
  pre-parcial-N/           (see "Pre-parciales" below)
```

`profesor exam exams/exam-N/config.toml` scans `exams/exam-N/questions/q*/`,
reads each slot's variant(s), and renders `num_students` exams back-to-back
into one `.tex`/`.pdf` (one exam per student when shuffling variants/ordering;
with a single variant per question and `num_students = 1`, it just renders
that one exam). Each question file must end in `\question{décimas}{...}` (or
delegate via `\input` to a file that does) — `profesor exam` reads the score
from there and requires every exam's décimas to sum to exactly `total_score`
(50 when omitted; e.g. `total_score = 55` for an exam graded over 5.5).

Question files use the `exam` document class (`latex/exam.cls`): wrap each
question in `\begin{halfpage}...\end{halfpage}` (keeps two questions per page)
and write it as `\question{décimas}{enunciado}`.

The header doesn't repeat the exam rules: it says that the exam follows the section's exam policies,
published in Bloque Neón, and leaves a line for the name. The first question follows on the same page.
The rules live in the offering, in `course-docs/exam-policies/`.

## Building

`make examN` — e.g. `make exam1` runs `exams/exam-1/config.toml` through
`profesor exam --compile`, writing to `exams/exam-1/output/`.

Or run `profesor exam` directly for more control (`--dry-run` to preview
assignments without writing files, `--output-dir` to override the output
location).

## Pre-parciales

A pre-parcial is a mock exam handed out as practice material, not a graded
exam. It reuses the exam's look and feel (`latex/exam.cls`, same
header) but its generator (`profesor pre-parcial`)
is much simpler than the real exam's: no per-student shuffling, no
prerequisites, no score-sum requirement — because nothing here is randomized
or graded.

Each question slot carries exactly one variant per version letter (e.g. `A`
and `B`, configurable), and `profesor pre-parcial` renders one full,
static document per version: version A is every question's `vA.tex`
back-to-back, version B is every question's `vB.tex`. So question 1 shows up
as "1A" in one document and "1B" in the other — different problems on the
same topic, not shuffled variants of one problem like in the real exam.

```
exams/pre-parcial-N/
  config.toml            (name, title, date, versions = ["A", "B", ...])
  questions/
    preamble.tex           (optional: extra \usepackage lines for this pre-parcial)
    q1/
      vA.tex                 (question content, version A)
      vB.tex                 (question content, version B)
    q2/
      vA.tex
      vB.tex
    ...
  output/
    N-pre-parcial-A.tex               (generated)
    Ejemplo A de examen N -- YYYY-S.pdf
    N-pre-parcial-B.tex               (generated)
    Ejemplo B de examen N -- YYYY-S.pdf
```

The `.tex` files keep the plain `N-pre-parcial-<version>` name, but each
compiled PDF is renamed to its document title — `Ejemplo <version> de examen
N -- <semester>` (a pre-parcial is practice for the exam of the same number,
so its title names that exam, not itself) — the same way `title`/`\title`
drive the renamed output elsewhere in this repo (homework, quizzes). A
pre-parcial with a single version drops the letter from both: `N-pre-parcial.tex`
and `Ejemplo de examen N -- <semester>.pdf`.

The shared course config (`course.toml`, at the offering's root) is reused as-is rather
than duplicated per pre-parcial. Score consistency is still checked (a
question's A and B versions must carry the same décimas), but unlike exams
there's no requirement that the total add up to 50 — this document isn't
graded. A pre-parcial may also leave its questions unscored with
`\question{}{...}`, which prints "Pregunta N:" with no décimas.
`document_title` in `config.toml` replaces the default "Ejemplo de examen N"
title (and PDF name), and `exam_rules = false` drops the
reference to the exam policies and the name line.

`make preparcialN` — e.g. `make preparcial1` runs
`exams/pre-parcial-1/config.toml` through `profesor pre-parcial --compile`,
writing every version's document to `exams/pre-parcial-1/output/`. Versions
missing their question files simply aren't buildable yet — list only the
versions with content in `config.toml`'s `versions` key (e.g. `["A"]` while
version B is still being written), and add the rest once they exist.

Each question also gets a blank answer space after it, laid out per
`[pre_parcial.grid]` in `config.toml` (keyed by slot name, e.g. `q1 = "..."`),
using `latex/programming-grid.sty`'s auto-sizing grid (already pulled in by
`exam.cls`). Four directives, chosen per question by how much space its
answer needs and how much room its statement already takes on the page:
- `"own_page"`: break to a fresh page, fill that whole page with a grid, break
  again — for a statement that already nearly fills its own page, so the grid
  needs a dedicated page.
- `"blank"`: just break to a fresh page, no grid — for a short prose/trace
  answer that only needs whatever blank space is left, not a code grid.
- `"blank_plus_page"`: like `"blank"`, plus one more fully blank page — for a
  prose answer that needs more room than the rest of the page.
- `"inline"`: fill the rest of the *current* page with a grid, no forced
  break — for a short statement, so statement and grid share one page.

Omitting a slot from `[pre_parcial.grid]` leaves it with no forced break or
grid, flowing straight into the next question.

## Reusing a question

An `\input` path may start at the offering, at the repository that holds every course, or at this base
repository. So a variant can be one line that points to another exam of the same offering, or to
another course or semester:

```
\input{exams/exam-1/questions/q3/v2}
\input{ip/2026-10/exams/exam-n3/questions/q1/v1}
```

The generator reads the score through that one `\input`. If the original question relies on its exam's
`preamble.tex` (e.g. for `minted`), load the same packages in yours.

## Code

`src/exams/exam.rs` renders exams and `src/exams/pre_parcial.rs` renders pre-parciales. Which exam each
student gets is decided in `src/exams/assignment.rs`.

The generator was first written in Python. `src/exams/python_random.rs` draws the same first number
Python's `random` would, so the exams handed out back then can be regenerated from their seed.
