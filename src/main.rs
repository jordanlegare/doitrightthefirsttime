use sans_ai_rust::{CipherFont, Style};
use std::{error::Error, ffi::OsString, fs, io::Write, path::PathBuf, process::ExitCode};

const HELP: &str = "Sans AI Rust — generate a font cipher and encode UTF-8 text.

USAGE:
    sans-ai-rust <STYLE> <INPUT> <OUTPUT_DIR> [VARIATION_CODE] [OPTIONS]
    sans-ai-rust --help
    sans-ai-rust --version

ARGUMENTS:
    <STYLE>             Font template: regular, sans, or italic (required).
    <INPUT>             Path to a UTF-8 plain-text or LaTeX file (required).
    <OUTPUT_DIR>        Directory for the generated files (created if needed).
    [VARIATION_CODE]    Reuse a 24-character base32 code; otherwise generate
                        a random code. Hyphens and spaces are accepted.

OPTIONS:
    -h, --help          Print this help and exit.
    -V, --version       Print the program version and exit.
    --variation-code CODE
                        Named alternative to the positional variation code.
                        Do not supply both forms.
    --reuse-font PATH   Use an existing generated TTF without rewriting it.
                        Requires variation code or sibling variation.txt.
    --pdf FILE          Write a self-contained PDF with the cipher TTF embedded.
                        Relative FILE is resolved inside OUTPUT_DIR.
                        PDF mode disables bidi/zero-width perturbation.
    --latex             Compile a LaTeX document using fresh generated TTFs.
                        Automatically selected for .tex inputs; requires --pdf.
    --all-styles        Accepted in LaTeX mode; all three faces are always generated.
    --searchable        LaTeX: opt into ordinary searchable text (default: PUA aliases).
    --verify            LaTeX: require qpdf structural check and all fonts embedded.
    --verbose           LaTeX: print compiler and verification diagnostics.
    --output-text FILE  Also save encoded text to FILE (relative to OUTPUT_DIR).
                        In reuse-only mode defaults to encoded.txt.
    --no-perturb        Disable zero-width and bidirectional perturbation.
                        Private-use Unicode substitution remains enabled.
    --allow-unsupported Pass unsupported graphemes through unchanged.
                        Default: reject unsupported graphemes.
    --                  Stop interpreting arguments as options.

OUTPUT FILES (legacy mode; existing files are overwritten):
    encoded.txt         Encoded UTF-8 text.
    variation.txt       Normalized variation code for reproducing the font.
    SansAI*.ttf         Generated TrueType font for the encoded text.
    preview.html        Local HTML preview using the generated font.
    With --pdf, only the PDF and optional --output-text are written.
    With --reuse-font alone, only encoded text is written.
    New-mode outputs must not already exist.

EXAMPLES:
    sans-ai-rust sans input.txt output
    sans-ai-rust regular document.tex output --pdf document.pdf --verify
    sans-ai-rust regular input.txt output --reuse-font existing.ttf --pdf document.pdf
    sans-ai-rust italic input.txt output --no-perturb
    sans-ai-rust sans input.txt output --variation-code 0123-4567-89AB-CDEF-GHJK-MNPQ
    sans-ai-rust regular input.txt output 0123-4567-89AB-CDEF-GHJK-MNPQ --no-perturb

NOTES:
    Font templates are embedded at compile time; no external template files
    are required at runtime. A variation code plus the same style recreates
    the font and aliases, but perturbation is randomized on each encoding.
    Plain-text input is limited to 100,000 UTF-16 code units.
    LaTeX mode defaults to PUA extraction aliases for generated fonts.
    This does not prevent OCR or visual AI recognition. Unsupported characters can
    remain readable when passed through; keep the original text separately.
    This is text obfuscation, not encryption or guaranteed OCR resistance.

EXIT STATUS:
    0   Success, help, or version.
    1   File, font-generation, or encoding error.
    2   Invalid command-line arguments.
";

#[derive(Debug, PartialEq, Eq)]
struct Config {
    style: Style,
    input: PathBuf,
    output: PathBuf,
    variation: Option<String>,
    perturb: bool,
    allow_unsupported: bool,
    reuse_font: Option<PathBuf>,
    pdf: Option<PathBuf>,
    output_text: Option<PathBuf>,
    latex: bool,
    searchable: bool,
    verify: bool,
    verbose: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Encode(Config),
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut positional = Vec::new();
    let mut variation = None;
    let mut perturb = true;
    let mut allow_unsupported = false;
    let mut options = true;
    let mut reuse_font = None;
    let mut pdf = None;
    let mut output_text = None;
    let mut latex = false;
    let mut searchable = false;
    let mut verify = false;
    let mut verbose = false;
    let mut all_styles = false;
    while let Some(arg) = args.next() {
        if options {
            match arg.to_str() {
                Some("-h" | "--help") => return Ok(Command::Help),
                Some("-V" | "--version") => return Ok(Command::Version),
                Some("--") => { options = false; continue; }
                Some("--latex") => { latex = true; continue; }
                Some("--searchable") => { searchable = true; continue; }
                Some("--verify") => { verify = true; continue; }
                Some("--verbose") => { verbose = true; continue; }
                Some("--all-styles") => { all_styles = true; continue; }
                Some("--no-perturb") => { perturb = false; continue; }
                Some("--allow-unsupported") => { allow_unsupported = true; continue; }
                Some("--reuse-font" | "--pdf" | "--output-text") => {
                    let flag = arg.to_str().unwrap();
                    let slot = match flag { "--reuse-font" => &mut reuse_font, "--pdf" => &mut pdf, _ => &mut output_text };
                    if slot.is_some() { return Err(format!("{flag} may only be supplied once")); }
                    let value = args.next().ok_or_else(|| format!("{flag} requires a path"))?;
                    if value.is_empty() || value.to_string_lossy().starts_with('-') { return Err(format!("{flag} requires a path")); }
                    *slot = Some(PathBuf::from(value));
                    continue;
                }
                Some("--variation-code") => {
                    if variation.is_some() {
                        return Err("--variation-code may only be supplied once".into());
                    }
                    let value = args.next().ok_or("--variation-code requires a value")?;
                    let value = value.into_string().map_err(|_| "Variation code must be valid UTF-8")?;
                    if value.starts_with('-') {
                        return Err("--variation-code requires a code, not another option".into());
                    }
                    variation = Some(value);
                    continue;
                }
                Some(s) if s.starts_with('-') => return Err(format!("Unknown option: {s}")),
                _ => {}
            }
        }
        positional.push(arg);
    }
    if !(3..=4).contains(&positional.len()) {
        return Err("Expected STYLE, INPUT, OUTPUT_DIR and at most one VARIATION_CODE".into());
    }
    let mut positional = positional.into_iter();
    let style = match positional.next().unwrap().to_str() {
        Some("regular") => Style::Regular,
        Some("sans") => Style::Sans,
        Some("italic") => Style::Italic,
        _ => return Err("Invalid STYLE: expected regular, sans, or italic".into()),
    };
    let input = PathBuf::from(positional.next().unwrap());
    let output = PathBuf::from(positional.next().unwrap());
    latex |= input.extension().and_then(|e| e.to_str()).map_or(false, |e| e.eq_ignore_ascii_case("tex"));
    if let Some(code) = positional.next() {
        if variation.is_some() {
            return Err("Supply the variation code either positionally or with --variation-code, not both".into());
        }
        variation = Some(code.into_string().map_err(|_| "Variation code must be valid UTF-8")?);
    }
    if let Some(code) = variation.as_mut() {
        *code = sans_ai_rust::normalize_code(code).map_err(|e| e.to_string())?;
    }
    if latex {
        if pdf.is_none() { return Err("LaTeX input requires --pdf FILE".into()); }
        if reuse_font.is_some() || output_text.is_some() || allow_unsupported {
            return Err("LaTeX mode does not support --reuse-font, --output-text or --allow-unsupported".into());
        }
    } else if verify || verbose || all_styles || searchable {
        return Err("--verify, --verbose, --all-styles and --searchable require LaTeX input".into());
    }
    if pdf.is_some() && allow_unsupported { return Err("PDF mode cannot render unsupported characters; remove --allow-unsupported".into()); }
    if output_text.is_some() && pdf.is_none() && reuse_font.is_none() { return Err("--output-text requires --pdf or --reuse-font".into()); }
    if pdf.is_some() { perturb = false; }
    Ok(Command::Encode(Config { style, input, output, variation, perturb, allow_unsupported, reuse_font, pdf, output_text, latex, searchable, verify, verbose }))
}

fn encode(config: Config) -> Result<(), Box<dyn Error>> {
    if config.latex {
        let pdf_path = config.output.join(config.pdf.as_ref().ok_or("Missing PDF output")?);
        if fs::symlink_metadata(&pdf_path).is_ok() {
            return Err(format!("Output already exists: {}", pdf_path.display()).into());
        }
        fs::create_dir_all(&config.output)?;
        let result = sans_ai_rust::latex::render_with_mode(
            &config.input, config.style, config.variation.as_deref(), config.verify, config.verbose, config.searchable,
        )?;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&pdf_path)?;
        if let Err(e) = file.write_all(&result.pdf).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&pdf_path);
            return Err(e.into());
        }
        println!("PDF: {}", pdf_path.display());
        println!("Variation: {}", result.variation);
        println!("Embedded generated fonts: {}", result.embedded_fonts.join(", "));
        println!("Extraction mode: {}", if config.searchable { "searchable Unicode" } else { "PUA aliases (generated fonts)" });
        if let Some(audit) = result.extraction_audit {
            println!("Extraction audit: PASS ({} private-use characters)", audit.private_use_characters);
            println!("Other extracted non-whitespace characters: {}", audit.other_non_whitespace_characters);
            if audit.other_non_whitespace_characters > 0 {
                eprintln!("Warning: text from other fonts or content may remain extractable; this is not OCR protection.");
            }
        }
        return Ok(());
    }
    let text = fs::read_to_string(&config.input)?;
    let font = if let Some(path) = &config.reuse_font {
        let code = match &config.variation {
            Some(code) => code.clone(),
            None => fs::read_to_string(path.with_file_name("variation.txt"))
                .map_err(|e| format!("Supply --variation-code or a variation.txt next to the TTF: {e}"))?,
        };
        let existing = fs::read(path)?;
        // Build a deterministic reference in memory solely to validate code/style/font.
        // The PDF embeds the supplied bytes; no replacement font is written.
        let mut font = CipherFont::from_code(&code, config.style)?;
        if existing != font.ttf { return Err("Existing TTF does not match the variation code and style (or was generated by another algorithm version)".into()); }
        font.ttf = existing;
        font
    } else {
        match config.variation.as_deref() {
            Some(code) => CipherFont::from_code(code, config.style)?,
            None => CipherFont::generate(config.style)?,
        }
    };
    let encoded = font.encode(&text, config.allow_unsupported, config.perturb)?;
    let dir = &config.output;
    if config.pdf.is_some() || config.reuse_font.is_some() {
        let pdf_bytes = if config.pdf.is_some() { Some(sans_ai_rust::pdf::render(&font, &encoded.text)?) } else { None };
        let pdf_path = config.pdf.as_ref().map(|p| dir.join(p));
        let text_path = config.output_text.as_ref().map(|p| dir.join(p)).or_else(|| if pdf_path.is_none() { Some(dir.join("encoded.txt")) } else { None });
        // Never overwrite existing files, including input or font via hardlinks/symlinks.
        for path in [pdf_path.as_ref(), text_path.as_ref()].into_iter().flatten() {
            if fs::symlink_metadata(path).is_ok() { return Err(format!("Output already exists: {}",path.display()).into()); }
        }
        if pdf_path.is_some() && pdf_path == text_path { return Err("PDF and encoded text must have different paths".into()); }
        fs::create_dir_all(dir)?;
        if let (Some(path), Some(bytes)) = (pdf_path, pdf_bytes) {
            fs::OpenOptions::new().write(true).create_new(true).open(&path)?.write_all(&bytes)?;
            println!("PDF: {}", path.display());
        }
        if let Some(path) = text_path {
            fs::OpenOptions::new().write(true).create_new(true).open(&path)?.write_all(encoded.text.as_bytes())?;
            println!("Encoded text: {}",path.display());
        }
        println!("{} | {} | {} graphemes substituted",font.family,font.variation,encoded.coverage.substituted);
        if encoded.coverage.unsupported > 0 { eprintln!("Warning: {} unsupported graphemes passed through unchanged.",encoded.coverage.unsupported); }
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let filename = format!("{}.ttf", font.family);
    fs::write(dir.join(&filename), &font.ttf)?;
    fs::write(dir.join("encoded.txt"), &encoded.text)?;
    fs::write(dir.join("variation.txt"), &font.variation)?;
    let escaped = encoded.text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    fs::write(dir.join("preview.html"), format!("<!doctype html><meta charset=\"utf-8\"><style>@font-face{{font-family:{};src:url('{}') format('truetype')}}main{{font-family:{},monospace;white-space:pre-wrap;direction:ltr;unicode-bidi:isolate;}}</style><main>{}</main>", font.family, filename, font.family, escaped))?;
    println!("{} | {} | {} graphemes substituted", font.family, font.variation, encoded.coverage.substituted);
    if encoded.coverage.unsupported > 0 {
        eprintln!("Warning: {} unsupported graphemes passed through unchanged.", encoded.coverage.unsupported);
    }
    Ok(())
}

fn main() -> ExitCode {
    match parse_args(std::env::args_os().skip(1)) {
        Ok(Command::Help) => { print!("{HELP}"); ExitCode::SUCCESS }
        Ok(Command::Version) => { println!("sans-ai-rust {}", env!("CARGO_PKG_VERSION")); ExitCode::SUCCESS }
        Ok(Command::Encode(config)) => match encode(config) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => { eprintln!("Error: {error}"); ExitCode::from(1) }
        },
        Err(error) => { eprintln!("Error: {error}\nRun sans-ai-rust --help for usage."); ExitCode::from(2) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CODE: &str = "0123-4567-89AB-CDEF-GHJK-MNPQ";
    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|s| OsString::from(*s)))
    }
    #[test]
    fn help_and_version() {
        for flag in ["-h", "--help"] { assert_eq!(parse(&[flag]), Ok(Command::Help)); }
        for flag in ["-V", "--version"] { assert_eq!(parse(&[flag]), Ok(Command::Version)); }
    }
    #[test]
    fn defaults_and_legacy_syntax() {
        assert_eq!(parse(&["sans", "in.txt", "out"]), Ok(Command::Encode(Config {
            style: Style::Sans, input: "in.txt".into(), output: "out".into(), variation: None, perturb: true, allow_unsupported: false, reuse_font: None, pdf: None, output_text: None, latex: false, searchable: false, verify: false, verbose: false,
        })));
        assert_eq!(parse(&["regular", "in.txt", "out", CODE, "--no-perturb"]), Ok(Command::Encode(Config {
            style: Style::Regular, input: "in.txt".into(), output: "out".into(), variation: Some(CODE.into()), perturb: false, allow_unsupported: false, reuse_font: None, pdf: None, output_text: None, latex: false, searchable: false, verify: false, verbose: false,
        })));
    }
    #[test]
    fn named_options_and_end_marker() {
        assert_eq!(parse(&["--allow-unsupported", "--variation-code", CODE, "italic", "--no-perturb", "--", "-in.txt", "out"]), Ok(Command::Encode(Config {
            style: Style::Italic, input: "-in.txt".into(), output: "out".into(), variation: Some(CODE.into()), perturb: false, allow_unsupported: true, reuse_font: None, pdf: None, output_text: None, latex: false, searchable: false, verify: false, verbose: false,
        })));
    }
    #[test]
    fn pdf_reuse_options() {
        let Command::Encode(config) = parse(&["regular", "in.txt", ".", "--reuse-font", "old.ttf", "--pdf", "document.pdf", "--output-text", "new.txt"]).unwrap() else { panic!("expected encode") };
        assert_eq!(config.reuse_font, Some("old.ttf".into()));
        assert_eq!(config.pdf, Some("document.pdf".into()));
        assert_eq!(config.output_text, Some("new.txt".into()));
        assert!(!config.perturb);
        assert!(parse(&["sans", "in", "out", "--pdf"]).is_err());
        assert!(parse(&["sans", "in", "out", "--pdf", "a.pdf", "--allow-unsupported"]).is_err());
    }
    #[test]
    fn latex_routing_and_options() {
        let Command::Encode(config) = parse(&["regular", "doc.TEX", "out", "--pdf", "doc.pdf", "--verify", "--verbose", "--all-styles"]).unwrap() else { panic!("expected encode") };
        assert!(config.latex && config.verify && config.verbose && !config.perturb && !config.searchable);
        let Command::Encode(searchable) = parse(&["regular", "doc.tex", "out", "--pdf", "doc.pdf", "--searchable"]).unwrap() else { panic!("expected encode") };
        assert!(searchable.searchable);
        assert!(parse(&["regular", "doc.txt", "out", "--searchable"]).is_err());
        let Command::Encode(explicit) = parse(&["sans", "source", "out", "--latex", "--pdf", "doc.pdf"]).unwrap() else { panic!("expected encode") };
        assert!(explicit.latex);
        assert!(parse(&["regular", "doc.tex", "out"]).is_err());
        assert!(parse(&["regular", "doc.tex", "out", "--pdf", "a.pdf", "--reuse-font", "a.ttf"]).is_err());
        assert!(parse(&["regular", "doc.tex", "out", "--pdf", "a.pdf", "--output-text", "a.txt"]).is_err());
        assert!(parse(&["regular", "doc.txt", "out", "--verify"]).is_err());
    }

    #[test]
    fn rejects_invalid_arguments() {
        assert!(parse(&[]).is_err());
        assert!(parse(&["bold", "in", "out"]).is_err());
        assert!(parse(&["sans", "in", "out", "--unknown"]).is_err());
        assert!(parse(&["sans", "in", "out", "--variation-code"]).is_err());
        assert!(parse(&["sans", "in", "out", "--variation-code", "--no-perturb"]).is_err());
        assert!(parse(&["sans", "in", "out", CODE, "--variation-code", CODE]).is_err());
        assert!(parse(&["sans", "in", "out", "--variation-code", CODE, "--variation-code", CODE]).is_err());
        assert!(parse(&["sans", "in", "out", "bad-code"]).is_err());
        assert!(parse(&["sans", "in", "out", CODE, "extra"]).is_err());
    }
}
