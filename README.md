# Uniandes profesor

Herramientas que uso para dictar cursos en la Universidad de los Andes: exámenes aleatorizados, cuadrículas para escribir código a mano, plantillas de LaTeX y un calificador automático. Están escritas en Rust y no dependen de ningún curso en particular.

El material de cada curso (preguntas, soluciones, anuncios) vive en otro repositorio, que incluye este como submódulo.

## Qué hay

| | |
|---|---|
| `src/exams/` | Genera un examen distinto por estudiante a partir de un banco de preguntas: varía las preguntas y su orden, y respeta dependencias entre ellas ([docs](docs/exams.md)) |
| `src/autograder/` | Califica tareas y proyectos en Python, Java o C dentro de contenedores de Docker sin red ([docs](docs/autograder.md)) |
| `src/brightspace/` | Construye el paquete que crea el curso en Bloque Neón ([docs](docs/bloque-neon.md)) |
| `src/scaffold.rs` | Crea la estructura de una [tarea](docs/homework.md) o un [quiz](docs/quizzes.md) |
| `latex/` | Clases para exámenes y documentos, cuadrículas, lista de asistencia |
| `guides/` | Guías para estudiantes: LaTeX y documentos con contenido matemático |
| `.claude/skills/` | Skills de Claude Code para crear tareas, casos de prueba y soluciones |

## Probarlo

Requiere Rust 1.85+ y una instalación de LaTeX con `pdflatex`. Las guías usan además `biber`, los anuncios `pandoc` (solo en macOS) y el calificador Docker.

```
cd example/2030-10
make exam1
```

La primera vez también compila las herramientas. El PDF queda en `exams/exam-1/output/`, con los ocho exámenes y la lista de asistencia.

## Usarlo en un curso

Cada semestre de un curso es una carpeta `<curso>/<semestre>/` con dos archivos:

- `course.toml`: código, nombre, sección y semestre, como en [el ejemplo](example/2030-10/course.toml).
- `Makefile`: una línea, `include ../../base/make/course.mk`, si este repositorio es el submódulo `base/`.

Desde esa carpeta:

| | Uno | Todos |
|---|---|---|
| Exámenes | `make exam1`, `make solucionexam1` | |
| Pre-parciales | `make preparcial1`, `make solucionpreparcial1` | |
| Tareas | `make hw1` | `make hws` |
| Quizzes | `make qz1` | `make qzs` |
| Proyectos | `make py1` | `make pys` |
| Documentos del curso | `make <carpeta en course-docs/>` | `make course-docs` |
| Guías | `make latex-intro` | `make guides` |
| Anuncio en Markdown, al portapapeles como texto enriquecido | `make ruta/al/anuncio.md` | |
| Calificar | `make grade A=2-dividir-y-conquistar` | |
| Paquete para Bloque Neón | | `make bloque-neon` |

Los estilos propios de un curso van en `<curso>/latex/`.

Lo que no cambia entre semestres va en la carpeta del curso, por ejemplo `<curso>/course-docs/`, y se compila desde cualquier semestre. Para cambiarlo sin alterar los semestres pasados, se copia a la misma ruta dentro del semestre nuevo y se edita ahí: esa versión tiene prioridad.

Todo lo que sea de estudiantes (entregas, notas, listas) va en carpetas llamadas `estudiantes/`, a cualquier nivel, que git debe ignorar. Las herramientas nunca publican nada que esté en una.

`make clean` borra solo los residuos de LaTeX.

## Tests

```
cargo test
```

Los del sandbox usan contenedores reales, y se saltan si Docker no está corriendo o falta la imagen (`make autograder-image`).
