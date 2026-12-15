//! LuaLaTeX backend for trusted LaTeX projects.
//! By default generated-font text uses private-use extraction mappings.
use crate::{font, new_variation_code, normalize_code, CipherFont, Style};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub struct LatexOutput {
    pub pdf: Vec<u8>,
    pub variation: String,
    /// PostScript names of the generated faces actually used in the PDF.
    pub embedded_fonts: Vec<String>,
    /// Independent Poppler extraction check for default alias output.
    pub extraction_audit: Option<ExtractionAudit>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExtractionAudit {
    pub private_use_characters: usize,
    pub other_non_whitespace_characters: usize,
}

fn audit_extracted_text(text: &str, aliases: &std::collections::BTreeMap<char, char>) -> Result<ExtractionAudit, Box<dyn Error>> {
    let allowed: std::collections::BTreeSet<_> = aliases.values().copied().collect();
    let mut audit = ExtractionAudit { private_use_characters: 0, other_non_whitespace_characters: 0 };
    for ch in text.chars() {
        if ch.is_whitespace() { continue; }
        if allowed.contains(&ch) {
            audit.private_use_characters += 1;
        } else {
            if ('\u{e000}'..='\u{f8ff}').contains(&ch) {
                return Err("Extracted private-use character does not belong to this build's variation".into());
            }
            audit.other_non_whitespace_characters += 1;
        }
    }
    if audit.private_use_characters == 0 {
        return Err("Default LaTeX PDF rejected: pdftotext extracted no aliases for this build. The alias pass did not produce verifiable output; no PDF was published.".into());
    }
    Ok(audit)
}

struct Workspace(PathBuf);
impl Workspace {
    fn create(parent: &Path) -> Result<Self, Box<dyn Error>> {
        for _ in 0..8 {
            let name = format!(".sansai-build-{}", new_variation_code()?);
            let path = parent.join(name);
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Cannot create LaTeX workspace in {}: {e}", parent.display()).into()),
            }
        }
        Err("Could not allocate a unique LaTeX workspace".into())
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("Warning: could not remove LaTeX workspace {}: {e}", self.0.display());
        }
    }
}

fn run(command: &mut Command, tool: &str, verbose: bool) -> Result<Output, Box<dyn Error>> {
    let result = command.output().map_err(|e| format!("Could not execute {tool}: {e}. Install the LaTeX/PDF dependencies listed in README.md."))?;
    if verbose {
        eprintln!("{}", String::from_utf8_lossy(&result.stdout));
        eprintln!("{}", String::from_utf8_lossy(&result.stderr));
    }
    if !result.status.success() {
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        let tail = |s: &str| {
            let lines: Vec<_> = s.lines().collect();
            lines[lines.len().saturating_sub(45)..].join("\n")
        };
        return Err(format!("{tool} failed ({}):\n{}\n{}", result.status, tail(&stdout), tail(&stderr)).into());
    }
    Ok(result)
}

// Honour an explicit interpreter first, then an activated virtual environment
// or the documented project-local virtual environment. Never install packages
// implicitly or select an interpreter from the input document's directory.
fn python_interpreter() -> Result<std::ffi::OsString, Box<dyn Error>> {
    if let Some(explicit) = std::env::var_os("SANS_AI_PYTHON") {
        if explicit.is_empty() {
            return Err("SANS_AI_PYTHON must name a Python executable".into());
        }
        return Ok(explicit);
    }
    let executable = if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" };
    if let Some(active) = std::env::var_os("VIRTUAL_ENV") {
        return Ok(PathBuf::from(active).join(executable).into_os_string());
    }
    let local = std::env::current_dir()?.join(".venv-latex").join(executable);
    if local.is_file() {
        return Ok(local.into_os_string());
    }
    Ok(if cfg!(windows) { "python".into() } else { "python3".into() })
}

fn preflight_python(verbose: bool) -> Result<std::ffi::OsString, Box<dyn Error>> {
    let python = python_interpreter()?;
    let result = run(Command::new(&python).args(["-c",
        "from fontTools.ttLib import TTFont; from pypdf import PdfReader, PdfWriter"]),
        "Python alias dependency preflight", verbose);
    if let Err(e) = result {
        return Err(format!(
            "Default LaTeX alias mode requires fontTools and pypdf in the selected Python interpreter {:?}.\n\
             Install them in a virtual environment: python -m pip install -r requirements-latex.txt\n\
             Activate .venv-latex or set SANS_AI_PYTHON to that environment's Python executable.\n\
             No PDF was published.\n{e}", python
        ).into());
    }
    Ok(python)
}

fn driver(dir: &str, main: &str) -> String {
    // dir and main are generated ASCII names, never untrusted TeX input.
    // The source itself is copied unchanged. Run the engine from the source
    // project root so relative includes, images and bibliographies resolve.
    format!(r#"\AddToHook{{begindocument/before}}{{%
\RequirePackage{{fontspec}}%
\setmainfont{{{main}.ttf}}[Path=./{dir}/,BoldFont={main}.ttf,BoldFeatures={{FakeBold=2}},ItalicFont=italic.ttf,BoldItalicFont=italic.ttf,BoldItalicFeatures={{FakeBold=2}}]%
\setsansfont{{sans.ttf}}[Path=./{dir}/,BoldFont=sans.ttf,BoldFeatures={{FakeBold=2}},ItalicFont=italic.ttf,BoldItalicFont=italic.ttf,BoldItalicFeatures={{FakeBold=2}}]%
\tracinglostchars=3\relax
}}
\input{{{dir}/source.tex}}
"#)
}

// Poppler prints five fixed trailing fields: emb, sub, uni, object, generation.
// The type column may contain whitespace (e.g. "CID TrueType").
fn embedded_generated(
    report: &str, families: &[String], strict: bool,
) -> Result<Vec<String>, Box<dyn Error>> {
    let mut found = Vec::new();
    for line in report.lines().skip(2).filter(|l| !l.trim().is_empty()) {
        let cols: Vec<_> = line.split_whitespace().collect();
        if cols.len() < 8 {
            return Err("Could not parse pdffonts output".into());
        }
        let embedded = cols[cols.len() - 5] == "yes";
        let name = cols[0].split_once('+').map_or(cols[0], |(_, suffix)| suffix);
        if let Some(family) = families.iter().find(|f| f.as_str() == name) {
            if !embedded {
                return Err(format!("Generated font {name} was not embedded").into());
            }
            if !found.contains(family) {
                found.push(family.clone());
            }
        } else if strict && !embedded {
            return Err(format!("PDF includes unembedded font {name}").into());
        }
    }
    if found.is_empty() {
        return Err("PDF contains none of this build's generated Sans AI fonts; the document may override its font families or contain no text".into());
    }
    Ok(found)
}

/// Compile a trusted UTF-8 LaTeX project with the three existing font templates.
///
/// Fresh variation code by default. The generated TTFs keep their original
/// randomized outlines, but add ordinary Unicode cmap entries for LaTeX.
/// Default output remaps the generated-font text to PUA aliases and removes
/// its ordinary Unicode cmap entries after typesetting. This does not prevent
/// OCR, glyph analysis, or reading text from other fonts and imported content.
/// Requires latexmk, lualatex (TeX Live 2021+), fontspec, and pdffonts.
/// Default alias mode additionally requires Python with pypdf 5.9.x and
/// fontTools 4.x. Strict verification additionally requires qpdf.
/// Shell escape and latexmk startup files are disabled, not a security sandbox.
pub fn render(
    input: &Path, style: Style, variation: Option<&str>, verify: bool, verbose: bool,
) -> Result<LatexOutput, Box<dyn Error>> {
    render_with_mode(input, style, variation, verify, verbose, false)
}

/// Explicitly opt into ordinary searchable Unicode text when searchable is true.
pub fn render_with_mode(
    input: &Path, style: Style, variation: Option<&str>, verify: bool, verbose: bool,
    searchable: bool,
) -> Result<LatexOutput, Box<dyn Error>> {
    let input = input.canonicalize()?;
    if !input.is_file() {
        return Err("LaTeX input must be a regular file".into());
    }
    let parent = input.parent().ok_or("LaTeX input has no parent directory")?;
    let code = match variation {
        Some(code) => normalize_code(code)?,
        None => new_variation_code()?,
    };
    // Detect a missing interpreter or module before generating fonts or
    // invoking LuaLaTeX, so failed setup never leaves an intermediate PDF.
    let python = if searchable { None } else { Some(preflight_python(verbose)?) };
    let work = Workspace::create(parent)?;
    let dir = work.0.file_name().and_then(|s| s.to_str()).ok_or("Invalid workspace name")?;
    let mut families = Vec::new();
    let mut mapping = String::new();
    for (face, filename) in [(Style::Regular, "regular.ttf"), (Style::Sans, "sans.ttf"), (Style::Italic, "italic.ttf")] {
        let generated = CipherFont::from_code(&code, face)?;
        if mapping.is_empty() {
            for (&plain, &alias) in generated.aliases() {
                use std::fmt::Write as _;
                writeln!(&mut mapping, "{:X} {:X}", plain as u32, alias as u32)?;
            }
        }
        let family = format!("{}TeX", generated.family);
        let ttf = font::latex_compatible(&generated.ttf, generated.aliases(), &family, face == Style::Italic);
        fs::write(work.0.join(filename), &ttf)?;
        families.push(family);
    }
    let main = match style {
        Style::Regular => "regular",
        Style::Sans => "sans",
        Style::Italic => "italic",
    };
    // Validate UTF-8 and stage the original verbatim; no token substitution.
    let source = fs::read_to_string(&input)?;
    fs::write(work.0.join("source.tex"), source)?;
    fs::write(work.0.join("driver.tex"), driver(dir, main))?;
    let mut latex = Command::new("latexmk");
    latex.current_dir(parent)
        .arg("-norc")
        .arg("-lualatex")
        .arg("-lualatex=lualatex -no-shell-escape %O %S")
        .arg("-interaction=nonstopmode")
        .arg("-halt-on-error")
        .arg("-file-line-error")
        .arg("-e").arg("$max_repeat = 5;")
        .arg(format!("-outdir={dir}"))
        .arg(format!("{dir}/driver.tex"));
    run(&mut latex, "latexmk/LuaLaTeX", verbose)?;
    let log = fs::read_to_string(work.0.join("driver.log"))?;
    if log.contains("Missing character:") {
        return Err("LaTeX reported missing glyphs. The existing Sans AI fonts cover a limited Latin repertoire; use another explicit font for unsupported symbols.".into());
    }
    let original = work.0.join("driver.pdf");
    let report = run(Command::new("pdffonts").arg(&original), "pdffonts", verbose)?;
    let report = String::from_utf8_lossy(&report.stdout);
    let embedded_fonts = embedded_generated(&report, &families, verify)?;
    let mut extraction_audit = None;
    let output = if searchable {
        original
    } else {
        // Keep the normal Unicode document strictly inside the temporary workspace.
        // Never fall back to publishing it if the alias pass fails.
        let helper = work.0.join("latex_alias.py");
        let map = work.0.join("aliases.txt");
        let target = work.0.join("aliased.pdf");
        fs::write(&helper, include_str!("latex_alias.py"))?;
        fs::write(&map, mapping)?;
        let python = python.as_ref().ok_or("Missing preflighted Python interpreter")?;
        run(Command::new(python).arg(&helper).arg(&original).arg(&target)
            .arg(&map).args(&embedded_fonts), "PDF alias postprocessor (Python)", verbose)?;
        let final_report = run(Command::new("pdffonts").arg(&target), "pdffonts", verbose)?;
        let final_fonts = embedded_generated(&String::from_utf8_lossy(&final_report.stdout), &families, verify)?;
        if final_fonts.len() != embedded_fonts.len() ||
            !embedded_fonts.iter().all(|face| final_fonts.contains(face)) {
            return Err("Embedded generated font set changed during alias postprocessing".into());
        }
        // Validate the exact serialized bytes independently of the helper.
        // This check is mandatory, even when --verify was not requested.
        let extracted = run(Command::new("pdftotext").arg("-enc").arg("UTF-8").arg(&target).arg("-"),
            "pdftotext alias audit", false)?;
        let extracted = std::str::from_utf8(&extracted.stdout)?;
        let cipher = CipherFont::from_code(&code, style)?;
        extraction_audit = Some(audit_extracted_text(extracted, cipher.aliases())?);
        target
    };
    let pdf = fs::read(&output)?;
    if !pdf.starts_with(b"%PDF-") {
        return Err("LaTeX backend did not produce a valid PDF header".into());
    }
    if verify {
        run(Command::new("qpdf").arg("--check").arg(&output), "qpdf", verbose)?;
    }
    Ok(LatexOutput { pdf, variation: code, embedded_fonts, extraction_audit })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn driver_preserves_source_and_selects_fonts() {
        let s = driver(".sansai-build-test", "sans");
        assert!(s.contains(r"\setmainfont{sans.ttf}"));
        assert!(s.contains(r"\setsansfont{sans.ttf}"));
        assert!(s.contains(r"\input{.sansai-build-test/source.tex}"));
        assert!(s.contains("ItalicFont=italic.ttf"));
    }

    #[test]
    fn extraction_audit_rejects_plaintext_and_foreign_variation() {
        let aliases = [('A', '\u{e123}'), ('B', '\u{e456}')].into_iter().collect();
        assert!(audit_extracted_text("AB plaintext", &aliases).is_err());
        assert!(audit_extracted_text("\n \t", &aliases).is_err());
        assert!(audit_extracted_text("\u{e123}\u{e999}", &aliases).is_err());
        assert_eq!(audit_extracted_text("\u{e123} \u{e456}\n42", &aliases).unwrap(),
            ExtractionAudit { private_use_characters: 2, other_non_whitespace_characters: 2 });
    }

    #[test]
    fn verifies_generated_font_embedding() {
        let family = vec!["SansAITestTeX".to_owned()];
        let header = "name type encoding emb sub uni object ID\n------------------\n";
        let ok = format!("{header}ABCDEF+SansAITestTeX CID TrueType Identity-H yes yes yes 12 0\n");
        assert_eq!(embedded_generated(&ok, &family, true).unwrap(), family);
        let bad = ok.replace("yes yes yes", "no yes yes");
        assert!(embedded_generated(&bad, &family, false).is_err());
        assert!(embedded_generated(header, &family, false).is_err());
        let fallback = format!("{ok}Other Type 1 Builtin no no no 14 0\n");
        assert!(embedded_generated(&fallback, &family, false).is_ok());
        assert!(embedded_generated(&fallback, &family, true).is_err());
    }
}
