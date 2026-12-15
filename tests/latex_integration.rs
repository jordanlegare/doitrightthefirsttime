//! Run with cargo test --test latex_integration -- --ignored --nocapture
//! Requires TeX Live LuaLaTeX/fontspec, latexmk, Poppler and qpdf.
use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}
fn project() -> Project {
    let path = std::env::temp_dir().join(format!("sansai-latex-{}", sans_ai_rust::new_variation_code().unwrap()));
    fs::create_dir(&path).unwrap();
    Project(path)
}
fn cli(project: &Project, source: &str, output: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sans-ai-rust"))
        .current_dir(&project.0)
        .args(["regular", source, ".", "--pdf", output, "--verify"])
        .output().unwrap()
}
fn success(result: &std::process::Output) {
    assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
}

#[test]
#[ignore = "requires installed LaTeX and PDF tools; run explicitly in integration CI"]
fn structured_latex_embeds_fresh_fonts_and_preserves_text() {
    let p = project();
    fs::write(p.0.join("child.tex"), "Included paragraph.\n").unwrap();
    fs::write(p.0.join("main document.tex"), r"\documentclass{article}
\usepackage{amsmath}
\usepackage{hyperref}
\begin{document}
\tableofcontents
\section{Bonjour Québec}\label{sec:test}
Hello \textbf{Bold}, \textit{Italic}, \textsf{Sans}.
\input{child.tex}
See section \ref{sec:test}.
\begin{tabular}{ll} One & Two \\ Three & Four \end{tabular}
\[ E=mc^2 \]
\end{document}
").unwrap();
    let first = cli(&p, "main document.tex", "first.pdf");
    success(&first);
    let second = cli(&p, "main document.tex", "second.pdf");
    success(&second);
    let a = String::from_utf8(first.stdout).unwrap();
    let b = String::from_utf8(second.stdout).unwrap();
    let report = |s: &str| s.lines().find(|line| line.starts_with("Embedded generated fonts:")).unwrap().to_owned();
    assert_ne!(report(&a), report(&b), "fresh build must use different font identities");
    assert!(report(&a).split(", ").count() >= 3, "expected regular, italic, and sans faces: {a}");
    let text = Command::new("pdftotext").arg(p.0.join("first.pdf")).arg("-").output().unwrap();
    success(&text);
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("Bonjour Québec"), "{text}");
    assert!(text.contains("Included paragraph."), "{text}");
    assert!(text.contains("Bold"), "{text}");
    assert!(!text.contains("??"), "{text}");
    assert!(!cli(&p, "main document.tex", "first.pdf").status.success());
    fs::write(p.0.join("broken.tex"), r"\documentclass{article}\begin{document}\UndefinedCommand\end{document}").unwrap();
    assert!(!cli(&p, "broken.tex", "broken.pdf").status.success());
    assert!(!p.0.join("broken.pdf").exists());
    assert!(!fs::read_dir(&p.0).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".sansai-build-")));
}
