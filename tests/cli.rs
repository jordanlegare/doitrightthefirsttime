use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sans-ai-rust")).args(args).output().unwrap()
}

#[test]
fn help_and_version_are_successful() {
    for flag in ["--help", "-h"] {
        let out = run(&[flag]);
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        let help = String::from_utf8(out.stdout).unwrap();
        for item in ["USAGE:", "--version", "--variation-code", "--no-perturb", "--allow-unsupported", "preview.html", "EXIT STATUS:"] {
            assert!(help.contains(item), "missing help entry: {item}");
        }
    }
    let out = run(&["--version"]);
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), concat!("sans-ai-rust ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn exit_statuses_distinguish_usage_and_runtime_errors() {
    for args in [&[][..], &["sans", "in", "out", "--unknown"][..], &["bold", "in", "out"][..]] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("--help"));
    }
    let missing = std::env::temp_dir().join(format!("sans-ai-cli-test-{}", std::process::id())).join("missing.txt");
    let out = Command::new(env!("CARGO_BIN_EXE_sans-ai-rust")).arg("sans").arg(missing).arg("unused-output").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn reuse_font_pdf_keeps_original_bytes_and_rejects_mismatch() {
    use sans_ai_rust::{CipherFont, Style};
    use std::fs;
    let dir=std::env::temp_dir().join(format!("sans-ai-pdf-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let font=CipherFont::from_code("H2T0-13BW-6ZEV-5GCR-38SG-4S2A",Style::Regular).unwrap();
    let path=dir.join("original.ttf");
    fs::write(&path,&font.ttf).unwrap();
    fs::write(dir.join("variation.txt"),&font.variation).unwrap();
    fs::write(dir.join("in.txt"),"Bonjour Québec!\nPDF test.").unwrap();
    let run_pdf=|style:&str,pdf:&str| Command::new(env!("CARGO_BIN_EXE_sans-ai-rust")).current_dir(&dir).args([style,"in.txt",".","--reuse-font","original.ttf","--pdf",pdf]).output().unwrap();
    let out=run_pdf("regular","document.pdf");
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(fs::read(&path).unwrap(),font.ttf);
    let pdf=fs::read(dir.join("document.pdf")).unwrap();
    assert!(pdf.windows(font.ttf.len()).any(|w|w==font.ttf.as_slice()));
    assert!(!pdf.windows(7).any(|w|w==b"Bonjour"));
    assert!(!run_pdf("sans","wrong.pdf").status.success());
    assert!(!dir.join("wrong.pdf").exists());
    assert!(!run_pdf("regular","document.pdf").status.success());
    assert_eq!(fs::read(dir.join("document.pdf")).unwrap(),pdf);
    fs::remove_dir_all(dir).unwrap();
}
