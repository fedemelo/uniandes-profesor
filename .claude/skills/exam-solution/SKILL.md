---
name: exam-solution
description: Rules for writing or editing the LaTeX solution of an exam, supletorio or pre-parcial in this repo (exams/*/questions/solucion.tex and the qN/solucion-vM.tex files it inputs). Use when asked to write, fix, shorten or rebuild an exam solution.
---

# Exam solution

The solution shows the answer. It does not explain it.

## Layout

- When the solution covers several versions of the exam, open it, right after the header, with one paragraph saying that it includes the questions of every version, so it has more questions than any one exam and in a different order, and that the solutions come without explanation because grading and feedback were done in class.
- Section titles name the topic only, plus the points: `Programación dinámica (25 décimas)`. When two variants of a question share a topic, add the shortest thing that tells them apart: the algorithm when it differs (`Grafos, BFS (10 décimas)`, `Grafos, DFS (10 décimas)`), otherwise `versión N` (`Programación dinámica, versión 1 (25 décimas)`). Never describe the problem in the title.
- No prose around an answer: no "note that", no paragraph before or after a table, no restating the statement.
- Booleans are `\texttt{true}` and `\texttt{false}`, also inside math. Never "verdadero" or "falso".
- Yes/no questions get one line with the reason: `No, porque la matriz es simétrica.`
- Complexities get one line each: `Complejidad espacial: $\Theta(n)$.`

## Dynamic programming

- Recurrence: one sentence saying what the function means (and which call is the answer), then the equation. No list explaining each term.
- The equation is a `cases` block, one line per case, with mutually exclusive conditions joined by `\land` that together cover every input. Write divisibility and parity as `k \equiv 0 \pmod{3}`, `k \not\equiv 0 \pmod{3}`, `k \equiv 1 \pmod{2}`. A case with no valid move gets its own line with `\texttt{false}` (or the identity of the operation).
- Dependency graph: draw it with TikZ for a small concrete `n`, using one visual position or style per operation (e.g. ×3 arcs above, the other operation below). Then list its edges grouped by operation, phrased exactly `Ejes de <operación>, son de la forma <k \to subproblema>:` followed by the list (e.g. `Ejes de $\times 3$, son de la forma $k \to k/3$: …`). Every drawn edge is listed and every listed edge is drawn, so a grader sees at once if one operation's edges are missing. No other text besides the space complexity line.
- Code: Python standard library only. No `functools`, `lru_cache` or decorators. One `if`/`elif` branch per case of the recurrence, in the same order. Top-down uses an explicit memo list passed as an argument and a `resultado` variable. Run every snippet against the statement's examples before putting it in the PDF.

## Graph traversals

- Drawing: TikZ, no crossing edges when avoidable, keep the item label and the picture together (`\item\hfill` + `baseline=(current bounding box.north)`).
- Trace table: copy the statement's table exactly (same `tabularx`, headers, row count, struts) and fill it in. Follow the statement's conventions for when a row is recorded and for the order of the queue or stack (left to right in order of entry, unless the statement says otherwise). Verify the trace with a short script before writing it, and generate the rows from it.
- The predecessor array has n+1 positions (indices 0..n). Vertices are numbered from 1, so 0 means "no predecessor": position 0 is always 0 and the array starts as all zeros. Position i holds the predecessor of vertex i as a plain number (never `v4`). Every row shows the whole array at that moment, in math mode so commas are spaced properly, small enough to fit on one line of the cell: `{\footnotesize $[0, 0, 1, 2]$}` (`\scriptsize` if needed).
- A recursive DFS call stack holds calls, not vertices, written in math mode with only the function name in monospace and lowercase: `{\scriptsize $[\texttt{dfs}(1),\allowbreak \texttt{dfs}(2)]$}`. A BFS queue holds vertices.

## Project questions

Students answer these from their own project, which the solution cannot know. Give only the general idea of a correct answer, as short statements, a few lines per part, starting with "Depende de cómo haya hecho su proyecto, pero en general …". No derivations or full recurrences.

## Build and check

- `make solucionexam<N>` (e.g. `solucionexam1`, `solucionexamsupletorio-1`; `solucionpreparcial<N>` for pre-parciales) compiles `questions/solucion.tex` into `output/`, renamed to its `\title`.
- A solution file may be `\input` by another exam's solution (e.g. a supletorio reusing a question). Before editing one, grep for other `\input`s of it and rebuild those too.
- Render the pages to PNG and look at them. `pdftotext`, `pdftoppm` and `gs` may fail on this machine (freetype dyld error); wrap one page with `pdfpages` in a tiny `.tex`, compile it, and convert it with `sips -s format png`.
