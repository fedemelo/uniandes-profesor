\NeedsTeXFormat{LaTeX2e}
\ProvidesClass{exam}[2026/07/03 Course exam template by fedemelo]

\LoadClass[11pt,letterpaper]{article}

\RequirePackage[utf8]{inputenc}
\RequirePackage[spanish]{babel}
\RequirePackage[top=1in,bottom=1in,left=1in,right=1in]{geometry}
\RequirePackage{xcolor}
\RequirePackage{graphicx}
\RequirePackage{enumitem}
\RequirePackage{array}
\RequirePackage{tabularx}
\RequirePackage{amsmath}
\RequirePackage{amsfonts}
\RequirePackage{fancyhdr}
\RequirePackage[scaled]{helvet}
\RequirePackage[T1]{fontenc}
\RequirePackage{setspace}
\RequirePackage{ragged2e}
\RequirePackage{tikz}
\RequirePackage{programming-grid}
\RequirePackage{attendance-sheet}
\RequirePackage{course-config}

\usepackage{minted}
\setminted[python]{
  fontsize=\small,
  tabsize=4,
  breaklines=true,
  autogobble,
  style=stata-light,  % Needed for no italics
}

% Override stata-light's red string color to black
% Macros are \PY@tok@XX (not \PYG@), loaded from the .pygstyle file
\AddToHook{begindocument/end}{%
  \makeatletter
  \@namedef{PY@tok@s}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@s1}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@s2}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sa}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sb}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sc}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@dl}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sd}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@se}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sh}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@si}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sx}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@sr}{\def\PY@tc##1{##1}}%
  \@namedef{PY@tok@ss}{\def\PY@tc##1{##1}}%
  \makeatother
}

\definecolor{examgray}{RGB}{128, 128, 128}
\newcommand{\examdate}[1]{\def\@examdate{#1}}
\newif\if@examrules
\@examrulestrue
\newcommand{\noexamrules}{\@examrulesfalse}

\renewcommand{\familydefault}{\sfdefault}

\newcommand{\makeexamheader}{
    \begin{minipage}[T]{0.25\textwidth}
        \includegraphics[width=0.84\textwidth]{inge-uniandes.pdf}
    \end{minipage}%
    \hfill
    \begin{minipage}[T]{0.45\textwidth}
        \centering
        \textbf{\department}\\[0.5em]
        \textcolor{examgray}{\@course}
    \end{minipage}%
    \hfill
    \begin{minipage}[T]{0.25\textwidth}
        \raggedleft
        \includegraphics[width=\textwidth]{abet.png}
    \end{minipage}
    
    \flushright
    \@examdate

    \vspace{0.2cm}
    \centering

    \textbf{\@title}
    \flushleft

    \if@examrules
    \vspace{0.2cm}

    \exampolicies

    \vspace{0.4cm}

    \noindent Nombre: \rule{\dimexpr\linewidth-4.5em\relax}{0.4pt}

    \vspace{0.2cm}
    \fi
    \pagestyle{plain}
}

\newcommand{\exampolicies}{
  \justifying
  Este examen se rige por las políticas de exámenes y quizzes publicadas en Bloque Neón.
}

\setlist[itemize]{
    leftmargin=20pt,
    itemsep=6pt,
    parsep=0pt,
    topsep=3pt,
    partopsep=0pt,
    label=\textbullet
}

\setlist[enumerate]{
    leftmargin=20pt,
    itemsep=6pt,
    parsep=0pt,
    topsep=3pt,
    partopsep=0pt
}

\setlength{\parindent}{0pt}
\setlength{\parskip}{6pt plus 2pt minus 1pt}
\parindent=0pt

\newcounter{questioncounter}
\setcounter{questioncounter}{0}

\newcommand{\question}[2]{%
    \justifying
    \setlength{\parindent}{0pt}%
    \stepcounter{questioncounter}%
    \vspace{1em}%
    \noindent\textbf{Pregunta \arabic{questioncounter}\if\relax\detokenize{#1}\relax\else{} (#1 décimas)\fi: }#2%
    \vspace{0.5em}%
    \par%
}

\newenvironment{halfpage}{%
    \noindent\begin{minipage}[t][0.45\textheight][t]{\textwidth}%
    \setlength{\parskip}{6pt plus 2pt minus 1pt}%
}{%
    \end{minipage}\par\medskip%
}

\newcommand{\cleartoeven}{%
  \clearpage
  \ifodd\c@page\else
    \null\thispagestyle{empty}\clearpage
  \fi
}

\endinput
