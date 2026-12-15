//! Run with cargo test --test latex_integration -- --ignored --nocapture
//! Requires TeX Live LuaLaTeX/fontspec, latexmk, Poppler and qpdf.
use std::{fs, path::PathBuf, process::Command};
use sans_ai_rust::{CipherFont, Style};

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
    cli_extra(project, source, output, &[])
}
fn cli_extra(project: &Project, source: &str, output: &str, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sans-ai-rust"))
        .current_dir(&project.0)
        .args(["regular", source, ".", "--pdf", output, "--verify"])
        .args(extra)
        .output().unwrap()
}
fn success(result: &std::process::Output) {
    assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
}

#[test]
#[ignore = "requires installed LaTeX and PDF tools; run explicitly in integration CI"]
fn structured_latex_embeds_fresh_fonts_and_aliases_by_default() {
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
    assert!(a.contains("Extraction audit: PASS"), "{a}");
    assert!(text.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)), "{text}");
    for phrase in ["Bonjour Québec", "Included paragraph.", "Bold", "Italic", "Hello"] {
        assert!(!text.contains(phrase), "plaintext leaked: {phrase}");
    }
    let variation = a.lines().find_map(|line| line.strip_prefix("Variation: ")).unwrap();
    let font = CipherFont::from_code(variation, Style::Regular).unwrap();
    let decoded = font.decode_aliases(&text);
    assert!(decoded.contains("Bonjour Québec"), "{decoded}");
    assert!(decoded.contains("Included paragraph."), "{decoded}");
    assert!(decoded.contains("Bold"), "{decoded}");
    assert!(!decoded.contains("??"), "{decoded}");

    // A fixed variation keeps the glyph geometry identical. Searchable mode
    // is a baseline for visual regression and remains explicitly accessible.
    success(&cli_extra(&p, "main document.tex", "searchable.pdf",
        &["--searchable", "--variation-code", variation]));
    let plain = Command::new("pdftotext").arg(p.0.join("searchable.pdf")).arg("-").output().unwrap();
    success(&plain);
    let plain = String::from_utf8(plain.stdout).unwrap();
    assert!(plain.contains("Bonjour Québec"), "{plain}");
    assert!(plain.contains("Included paragraph."), "{plain}");
    for (input, prefix) in [("first.pdf", "alias-render"), ("searchable.pdf", "plain-render")] {
        let render = Command::new("pdftoppm").current_dir(&p.0)
            .args(["-r", "96", input, prefix]).output().unwrap();
        success(&render);
    }
    let mut images = 0;
    for entry in fs::read_dir(&p.0).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(suffix) = name.strip_prefix("alias-render-") {
            if suffix.ends_with(".ppm") {
                assert_eq!(fs::read(entry.path()).unwrap(),
                    fs::read(p.0.join(format!("plain-render-{suffix}"))).unwrap(),
                    "visual regression on {suffix}");
                images += 1;
            }
        }
    }
    assert!(images > 0, "no rendered pages compared");

    // A broken helper must fail closed rather than publish the Unicode PDF.
    let failed = Command::new(env!("CARGO_BIN_EXE_sans-ai-rust"))
        .current_dir(&p.0)
        .env("SANS_AI_PYTHON", p.0.join("nonexistent-python"))
        .args(["regular", "main document.tex", ".", "--pdf", "fail-closed.pdf"])
        .output().unwrap();
    assert!(!failed.status.success());
    assert!(!p.0.join("fail-closed.pdf").exists());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("Python alias dependency preflight"));
    // A helper that exits successfully but copies the original searchable
    // PDF must also fail closed, not merely pass the font embedding check.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fake = p.0.join("fake-python");
        fs::write(&fake, "#!/bin/sh\nif [ \"$1\" = \"-c\" ]; then exit 0; fi\ncp \"$2\" \"$3\"\n").unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
        let bypass = Command::new(env!("CARGO_BIN_EXE_sans-ai-rust"))
            .current_dir(&p.0)
            .env("SANS_AI_PYTHON", &fake)
            .args(["regular", "main document.tex", ".", "--pdf", "bypass.pdf"])
            .output().unwrap();
        assert!(!bypass.status.success());
        assert!(!p.0.join("bypass.pdf").exists());
        let stderr = String::from_utf8_lossy(&bypass.stderr);
        assert!(stderr.contains("extracted no aliases"), "{stderr}");
    }
    assert!(!cli(&p, "main document.tex", "first.pdf").status.success());
    fs::write(p.0.join("broken.tex"), r"\documentclass{article}\begin{document}\UndefinedCommand\end{document}").unwrap();
    assert!(!cli(&p, "broken.tex", "broken.pdf").status.success());
    assert!(!p.0.join("broken.pdf").exists());
    assert!(!fs::read_dir(&p.0).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".sansai-build-")));
}
