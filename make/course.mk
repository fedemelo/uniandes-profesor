# Every target a course offering has. An offering's Makefile just includes this file, and make runs
# from the offering's root, so paths in .tex files start there.
BASE := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))..)
PROFESOR := $(BASE)/target/release/profesor

# Needed before any rule runs, for the search paths below. Does nothing once it is up to date.
BUILD_STATUS := $(shell cargo build --release --quiet --manifest-path $(BASE)/Cargo.toml >&2; echo $$?)
ifneq ($(BUILD_STATUS),0)
$(error Could not build the tools in $(BASE); is Rust installed?)
endif

TEXINPUTS := $(shell $(PROFESOR) tex-path TEXINPUTS)
BIBINPUTS := $(shell $(PROFESOR) tex-path BIBINPUTS)
export TEXINPUTS BIBINPUTS

TEX := pdflatex -shell-escape -interaction=nonstopmode

# Compiles $(3).tex, found in source directory $(1), into output directory
# $(2), then renames the resulting PDF to match the document's \title, so
# no manual copy-and-rename is needed. $(1) and $(2) may be the same dir.
define compile
	$(TEX) -output-directory=$(2) $(1)/$(3).tex
	title=$$(sed -n 's/^\\title{\(.*\)}$$/\1/p' $(1)/$(3).tex | sed -e 's/\\LaTeX{}/LaTeX/g' -e 's/\\\\//g' -e 's/: / - /g'); \
	mv "$(2)/$(3).pdf" "$(2)/$$title.pdf"
endef

# Same as compile, but resolves a bibliography (biber) first.
define biber_compile
	$(TEX) -output-directory=$(2) $(1)/$(3).tex
	biber $(2)/$(3)
	$(TEX) -output-directory=$(2) $(1)/$(3).tex
	$(call compile,$(1),$(2),$(3))
endef

# course-docs/<name>/<name>.tex, in this offering or in its course's folder when every semester shares
# it. The offering's version wins. One that loads biblatex also needs a biber pass.
COURSE_DOC_ROOTS := course-docs ../course-docs
COURSE_DOCS := $(sort $(foreach d,$(wildcard $(addsuffix /*/,$(COURSE_DOC_ROOTS))),$(if $(wildcard $(d)$(notdir $(d:/=)).tex),$(notdir $(d:/=)))))
course_doc_src = $(patsubst %/,%,$(dir $(firstword $(wildcard $(foreach r,$(COURSE_DOC_ROOTS),$(r)/$(1)/$(1).tex)))))
GUIDES := $(notdir $(wildcard $(BASE)/guides/*))
doc_compile = $(if $(shell grep -l biblatex $(1)/$(3).tex),$(call biber_compile,$(1),$(2),$(3)),$(call compile,$(1),$(2),$(3)))

# homework/N-slug/ -> N, derived from each directory's numeric prefix
HOMEWORK_DIRS := $(sort $(shell find homework -mindepth 1 -maxdepth 1 -type d -name '[0-9]*' 2>/dev/null))
HOMEWORK_NUMS := $(foreach d,$(HOMEWORK_DIRS),$(word 1,$(subst -, ,$(notdir $(d)))))
$(foreach d,$(HOMEWORK_DIRS),$(eval HOMEWORK_DIR_$(word 1,$(subst -, ,$(notdir $(d)))) := $(d)))

# quizzes/N-slug/ -> N, derived from each directory's numeric prefix. Some quizzes have no source here.
QUIZ_DIRS := $(patsubst %/tex/quiz,%,$(sort $(wildcard quizzes/[0-9]*/tex/quiz)))
QUIZ_NUMS := $(foreach d,$(QUIZ_DIRS),$(word 1,$(subst -, ,$(notdir $(d)))))
$(foreach d,$(QUIZ_DIRS),$(eval QUIZ_DIR_$(word 1,$(subst -, ,$(notdir $(d)))) := $(d)))

# proyectos/parte-N/ -> N
PROJECT_DIRS := $(sort $(shell find proyectos -mindepth 1 -maxdepth 1 -type d -name 'parte-*' 2>/dev/null))
PROJECT_NUMS := $(foreach d,$(PROJECT_DIRS),$(word 2,$(subst -, ,$(notdir $(d)))))
$(foreach d,$(PROJECT_DIRS),$(eval PROJECT_DIR_$(word 2,$(subst -, ,$(notdir $(d)))) := $(d)))

# hw1..hwN, qz1..qzN and py1..pyN are deliberately left out: listing them
# here would give each an empty explicit rule that shadows the hw%/qz%/py%
# pattern rules below, since they'd never gain a recipe of their own.
.PHONY: course-docs guides hws qzs pys clean grade complexity split-cases autograder-image bloque-neon $(COURSE_DOCS) $(GUIDES)

$(COURSE_DOCS):
	mkdir -p course-docs/$@
	$(call doc_compile,$(call course_doc_src,$@),course-docs/$@,$@)

course-docs: $(COURSE_DOCS)

# Any other document, compiled next to its source: make resources/N2/labs/l3/n2-l3.pdf
%.pdf: %.tex
	cd $(dir $<) && $(TEX) $(notdir $<)

# Guides shared by every course, built with this offering's header.
$(GUIDES):
	mkdir -p course-docs/guides
	$(call doc_compile,$(BASE)/guides/$@,course-docs/guides,$@)

guides: $(GUIDES)

# Homeworks migrated to the tex/tarea + tex/solucion layout keep their
# driver there; PDFs still land at the homework's root regardless. Those
# not yet migrated fall back to the flat layout (driver at the root too).
homework_tarea_src   = $(if $(wildcard $(1)/tex/tarea),$(1)/tex/tarea,$(1))
homework_solucion_src = $(if $(wildcard $(1)/tex/solucion),$(1)/tex/solucion,$(1))

hw%:
	$(call compile,$(call homework_tarea_src,$(HOMEWORK_DIR_$*)),$(HOMEWORK_DIR_$*),$(notdir $(HOMEWORK_DIR_$*)))
	$(if $(wildcard $(call homework_solucion_src,$(HOMEWORK_DIR_$*))/$(notdir $(HOMEWORK_DIR_$*))-solucion.tex),$(call compile,$(call homework_solucion_src,$(HOMEWORK_DIR_$*)),$(HOMEWORK_DIR_$*),$(notdir $(HOMEWORK_DIR_$*))-solucion))

hws:
	$(foreach n,$(HOMEWORK_NUMS),$(MAKE) hw$(n);)

qz%:
	$(call compile,$(QUIZ_DIR_$*)/tex/quiz,$(QUIZ_DIR_$*),$(notdir $(QUIZ_DIR_$*)))
	$(call compile,$(QUIZ_DIR_$*)/tex/solucion,$(QUIZ_DIR_$*),$(notdir $(QUIZ_DIR_$*))-solucion)

qzs:
	$(foreach n,$(QUIZ_NUMS),$(MAKE) qz$(n);)

# Exams draw from exams/exam-<name>/questions/qN/vM.tex per docs/exams.md, with
# per-exam settings in exams/exam-<name>/config.toml (shared course settings in
# course.toml). `profesor exam` renders and compiles.
exam%:
	$(PROFESOR) exam exams/exam-$*/config.toml --compile

# Combined answer key for all of an exam's questions, one per exams/exam-<name>/questions/qN/solucion*.tex.
# Named "solucionexam%" (not "examsol%") so it doesn't collide with the exam% pattern rule above.
solucionexam%:
	$(call compile,exams/exam-$*/questions,exams/exam-$*/output,solucion)

# Pre-parciales (mock exams) draw from exams/pre-parcial-<name>/questions/qN/v{A,B,...}.tex per
# docs/exams.md, with per-pre-parcial settings in exams/pre-parcial-<name>/config.toml
# (course settings shared with course.toml). `profesor pre-parcial` renders one
# static document per version (no shuffling, unlike exam%) and compiles all of them.
preparcial%:
	$(PROFESOR) pre-parcial exams/pre-parcial-$*/config.toml --compile

# Combined answer key for all versions of a pre-parcial's questions, one per
# exams/pre-parcial-<name>/questions/qN/solucion*.tex. Named "solucionpreparcial%"
# for the same reason as "solucionexam%" above.
solucionpreparcial%:
	$(call compile,exams/pre-parcial-$*/questions,exams/pre-parcial-$*/output,solucion)

# Projects only have a solution driver: the statement is the coordinator's
# own proposal document (docx/pdf), not authored here as a tex problema.
py%:
	$(call compile,$(PROJECT_DIR_$*)/solucion,$(PROJECT_DIR_$*),proyecto-parte-$*-solucion)

pys:
	$(foreach n,$(PROJECT_NUMS),$(MAKE) py$(n);)

# Announcements: plain markdown, anywhere, one file per announcement.
# make path/to/file.md`  
# Renders it to HTML and pushes that onto the clipboard
# as rich text), so pasting into Brightspace's editor works

# Feedback (any .md under an estudiantes/ directory) are written as plain text:
# every newline is meant as a line break and lists follow their heading line
# directly. Announcements are real markdown, where those would change output.
FEEDBACK_MARKDOWN := markdown+hard_line_breaks+lists_without_preceding_blankline

# VS Code's terminal drag sometimes drops the '&' from filenames, so if the
# exact path doesn't exist, fall back to matching a .md file in the same
# directory whose name is identical once all '&' are stripped from both.
.PHONY: FORCE
FORCE:

%.md: FORCE
	@target="$@"; \
	if [ ! -f "$$target" ]; then \
		dir="$$(dirname "$$target")"; \
		wanted="$$(basename "$$target" | tr -d '&')"; \
		match=""; \
		for f in "$$dir"/*.md; do \
			[ -f "$$f" ] || continue; \
			if [ "$$(basename "$$f" | tr -d '&')" = "$$wanted" ]; then match="$$f"; break; fi; \
		done; \
		if [ -z "$$match" ]; then echo "No markdown file matches $$target (even ignoring '&')" >&2; exit 1; fi; \
		target="$$match"; \
	fi; \
	html="/tmp/$$(basename "$${target%.md}").html"; \
	case "$$target" in */estudiantes/*) from="$(FEEDBACK_MARKDOWN)";; *) from=markdown;; esac; \
	pandoc "$$target" -f "$$from" --mathml -o "$$html" --standalone; \
	osascript -e "set the clipboard to (read (POSIX file \"$$html\") as «class HTML»)"; \
	echo "Copied '$$target' as rich text to clipboard"

new-homework-%:
	$(PROFESOR) new homework "$*" "$(NAME)"

new-quiz-%:
	$(PROFESOR) new quiz "$*" "$(NAME)"

# Autograder (docs/autograder.md): make grade A=2-dividir-y-conquistar ARGS="--workers 4"
grade:
	$(PROFESOR) grade $(A) $(ARGS)

complexity:
	$(PROFESOR) complexity $(A) $(ARGS)

split-cases:
	$(PROFESOR) split-cases $(A) $(ARGS)

autograder-image:
	docker build -t uniandes-autograder $(BASE)/docker

# The zip that creates this offering's course in Brightspace (docs/bloque-neon.md).
bloque-neon:
	$(PROFESOR) brightspace

clean:
	$(PROFESOR) clean
