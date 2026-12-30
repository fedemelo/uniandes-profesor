# Bloque Neón package

`make bloque-neon` builds a zip that creates the offering's course in Bloque Neón (Brightspace):
content, assignments, grade categories and surveys. It reads what to publish from the offering's
`bloque-neon/curso.toml` and writes to `.build/`.

## What to publish

```toml
surveys = ["bloque-neon/encuestas/encuesta horario.xml"]

[[modules]]
title = "Material de estudio"
description = "<p>Lecturas del curso.</p>"
items = [
    { title = "Semana 1", items = [
        { title = "Capítulo 3", file = "lecturas/capitulo 3.pdf" },
        { title = "El libro", link = "https://example.com/libro" },
    ] },
    { title = "Solución examen 1", file = "exams/exam-1/output/Solución examen 1.pdf", hidden = true },
]

[[grade_categories]]
name = "Tareas"
weight = 10.0
grades = [{ name = "Tarea 1", out_of = 5.0 }]

[[assignments]]
name = "Tarea 1"
grade = "Tarea 1"
out_of = 5.0
instructions = "<p>Véase el PDF adjunto.</p>"
attachments = ["homework/1-recursion/Tarea semana 1 - Recursión.pdf"]
opens = "2030-01-21T08:00"
closes = "2030-01-28T17:00"
```

- A path starts at the offering, its course or the repository. The first one that has the file wins.
- An item has exactly one of `file`, `link` or `items`.
- `grade` is the name of a grade in some category.
- `group = true` marks a group assignment. `out_of`, `opens` and `closes` are optional.
- Descriptions and instructions are HTML. Dates are Bogotá time.
- Surveys are the `survey_d2l_*.xml` files of a Brightspace export.
- `hidden = true` hides a module, an item or an assignment. At the top of the file, it hides all of
  them and switches the surveys off. Grades can't be hidden from a package.

PDFs are published as they are, so build them first.

## Student data

The command fails, and writes nothing, if:

- a file is inside a folder named `estudiantes/`, or links to one;
- `curso.toml`, a file's path or a text file has the name, username or code of a student in any
  semester's `estudiantes/estudiantes.csv` (columns `codigo`, `usuario` and `nombre`).

It doesn't look inside PDFs or images. What protects those is keeping student data in
`estudiantes/`. Those folders aren't in git, so run it on the computer that has them: without any
list of students it only warns.

## Importing

In the new course's administration page, open the tool that imports, exports and copies components,
choose to import, and give it the zip.

Import once: importing again doesn't replace anything, it adds a second copy of everything. If the
course already has students:

1. Build the package with `hidden = true`.
2. In the course's offering information, turn off "Course is active". Students can't open the course
   until it is turned on again, and the grade categories, which can't arrive hidden, stay unseen.
3. In the grade settings, check that the grading system is weighted. An import doesn't change it.
4. Import, and read the import log for errors and warnings.
5. Check as a student that everything is hidden, and hide the grades.
6. Turn the course on again and make things visible one by one.

A package can't carry groups. Create them in the course, then change each group assignment, which
the command lists, from individual to group. Announcements aren't included either: they are pasted
one at a time during the semester.
