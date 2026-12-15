# Sans AI Rust

**Locally generated font ciphers for text and PDF documents.**

[![Rust and LaTeX regression tests](https://github.com/jordanlegare/doitrightthefirsttime/actions/workflows/latex.yml/badge.svg)](https://github.com/jordanlegare/doitrightthefirsttime/actions/workflows/latex.yml)

Sans AI Rust is a command-line application and Rust library derived from the Sans AI Chrome extension 6.0.0 font-cipher algorithm. It generates variation-specific TrueType fonts and substitutes supported characters with Unicode Private Use Area (PUA) code points. The matching font preserves the visible text while conventional text extraction returns substituted characters.

The application supports native plain-text PDFs, encoded text with an HTML preview, and structured LaTeX PDFs. Each new generation uses fresh operating-system entropy by default.

> [!IMPORTANT]
> Sans AI provides **text-layer obfuscation**, not encryption, access control, or guaranteed concealment from AI. OCR, visual AI, font analysis and substitution-cipher analysis can recover readable content. Use encryption and appropriate access controls for confidential material.

## Contents

- [Capabilities](#capabilities)
- [Installation](#installation)
- [Quick start](#quick-start)
- [LaTeX documents](#latex-documents)
- [Command reference](#command-reference)
- [Variation codes and reproducibility](#variation-codes-and-reproducibility)
- [Verification](#verification)
- [Troubleshooting](#troubleshooting)
- [Rust library](#rust-library)
- [Architecture](#architecture)
- [Security and limitations](#security-and-limitations)
- [Development and testing](#development-and-testing)
- [Attribution and licensing](#attribution-and-licensing)

## Capabilities

| Mode | Input | Output | Default extraction behavior |
| --- | --- | --- | --- |
| Font and text | UTF-8 text | Generated TTF, encoded text, variation code and HTML preview | PUA substitutions with optional bidi and zero-width perturbation |
| Native PDF | UTF-8 text | Self-contained PDF with full generated TTF | PUA substitutions, without perturbation |
| LaTeX PDF | UTF-8 LaTeX project | Typeset PDF with generated text fonts | PUA mappings for generated-font text |
| Searchable LaTeX PDF | UTF-8 LaTeX project | Typeset PDF with ordinary Unicode text | Searchable; explicit `--searchable` opt-in |

Three existing font styles are available: `regular`, `sans` and `italic`. LaTeX generates all three faces using one shared variation code. Bold and bold italic are synthetic shapes; no additional template style is introduced.

The native renderer requires neither a browser nor an installed font or external PDF engine at runtime. LaTeX is an optional workflow with additional dependencies.

## Installation

### Build from source

Install the stable Rust toolchain from [rustup.rs](https://rustup.rs/) and Git. Use a Git client compatible with the repository's SHA-256 object format.

```bash
git clone https://github.com/jordanlegare/doitrightthefirsttime.git
cd doitrightthefirsttime
cargo build --release --locked
./target/release/sans-ai-rust --version
./target/release/sans-ai-rust --help
```

On Windows, use a supported Rust toolchain and its required native build tools. The executable is `target\release\sans-ai-rust.exe`.

The build script reads the three original template files from `fonts/`, or the directory specified by `SANS_AI_FONT_DIR`:

| Required build asset | Style |
| --- | --- |
| `cipher-template.ttf` | Regular |
| `cipher-template-sans.ttf` | Sans |
| `cipher-template-italic.ttf` | Italic |

These assets are embedded into the compiled application. They are not required as separate runtime files. Confirm the rights to use and redistribute the templates before distribution.

### Optional LaTeX dependencies — Debian / Ubuntu

```bash
sudo apt update
sudo apt install texlive-luatex texlive-latex-extra texlive-fonts-recommended \
    latexmk biber poppler-utils qpdf python3 python3-venv

python3 -m venv .venv-latex
. .venv-latex/bin/activate
python -m pip install -r requirements-latex.txt
export SANS_AI_PYTHON="$VIRTUAL_ENV/bin/python"

python -c "from fontTools.ttLib import TTFont; from pypdf import PdfReader, PdfWriter; print('Dependencies OK')"
```

### Optional LaTeX dependencies — Windows

Install a current LuaLaTeX-capable TeX distribution (TeX Live or compatible MiKTeX installation) with `fontspec` and `latexmk` (including Perl where required), Poppler, qpdf and Python 3. Ensure the command-line executables are available on PATH.

From PowerShell in the repository:

```powershell
py -3 -m venv .venv-latex
.\.venv-latex\Scripts\python.exe -m pip install -r requirements-latex.txt
$env:SANS_AI_PYTHON = (Resolve-Path .\.venv-latex\Scripts\python.exe).Path
& $env:SANS_AI_PYTHON -c "from fontTools.ttLib import TTFont; from pypdf import PdfReader, PdfWriter; print('Dependencies OK')"
cargo build --release --locked
.\target\release\sans-ai-rust.exe --version
```

| Dependency | Purpose |
| --- | --- |
| LuaLaTeX and fontspec | Typesetting and loading generated TTFs |
| latexmk | Compilation passes and reference resolution |
| Biber | Bibliographies when required by the document |
| Poppler (`pdffonts`, `pdftotext`) | Embedding and extraction verification |
| qpdf | Optional strict structural verification via `--verify` |
| pypdf and fontTools | Default LaTeX PDF alias postprocessing |

Python dependencies are specified in [requirements-latex.txt](requirements-latex.txt): pypdf >= 5.9, < 6 and fontTools >= 4.55, < 5. They are not required for native text/PDF generation or explicit searchable LaTeX mode.

## Quick start

The examples below use the freshly compiled release executable. Use a new output filename for each PDF generation.

### 1. Generate a native PDF

```bash
printf 'Bonjour Québec!\n' > input.txt
./target/release/sans-ai-rust regular input.txt output --pdf document.pdf
```

The resulting `output/document.pdf` embeds the generated font. No separate TTF is needed to view the PDF.

The native backend uses A4 pages, 12-point text, 48-point margins, automatic wrapping and pagination. Tabs expand to four spaces, nonbreaking spaces become ordinary spaces, and unsupported characters or explicit format controls are rejected.

### 2. Generate encoded text and a matching font

```bash
./target/release/sans-ai-rust sans input.txt preview
```

Open `preview/preview.html` in a browser.

| File | Purpose |
| --- | --- |
| `SansAI*.ttf` | Generated TrueType font |
| `encoded.txt` | Substituted UTF-8 content |
| `variation.txt` | Normalized variation code |
| `preview.html` | Local preview using the generated font |

Keep the font and encoded text together. This legacy workflow overwrites existing files of the same name in its output directory.

### 3. Embed an existing generated font

Use the matching TTF created by the previous workflow. Substitute its actual filename in the command:

```bash
./target/release/sans-ai-rust sans input.txt preview \
    --reuse-font "preview/SansAI<VARIATION_ID>Sans.ttf" \
    --pdf reused.pdf
```

Replace the placeholder path (including angle brackets) with the actual generated TTF path before running the command. The sibling `variation.txt` supplies the code unless an explicit variation is provided.

The application reconstructs the deterministic reference font in memory and compares its bytes with the supplied TTF. A mismatched style, code or algorithm version is rejected; the existing font is never rewritten. The native PDF embeds the exact supplied bytes.

Without `--pdf`, reuse mode writes only encoded text (default: `encoded.txt` in the output directory). Use a different output directory or `--output-text` to avoid an existing file.

## LaTeX documents

### Compile a document

Create `document.tex`:

```latex
\documentclass{article}
\usepackage{amsmath}
\usepackage{hyperref}
\begin{document}
\tableofcontents
\section{Introduction}
Bonjour Québec! This document uses generated Sans AI fonts.

\textbf{Bold text}, \textit{italic text}, \textsf{sans-serif text}.

\[
E = mc^2
\]
\end{document}
```

Compile with default obfuscation:

```bash
./target/release/sans-ai-rust regular document.tex output \
    --pdf report.pdf --verify
```

The `.tex` extension is detected case-insensitively. Use `--latex` for a LaTeX input without that extension. All three font faces are generated automatically; `--all-styles` is accepted for compatibility.

The selected style controls the main body font. Fontspec loads the generated sans and italic faces for their corresponding roles. Mathematical and monospaced fonts remain under LaTeX's control.

### Document compatibility

The compiler stages the original source verbatim and configures the generated fonts through a fontspec hook. Relative includes, graphics and bibliography inputs resolve from the original source directory; latexmk manages compilation passes.

Sections, tables of contents, tables, equations, references and hyperlinks are supported in ordinary compatible LuaLaTeX projects. Classes or packages that override font families, use unsupported glyphs, depend on shell escape or use unusual output paths require individual testing.

### Searchable and accessible output

```bash
./target/release/sans-ai-rust regular document.tex output \
    --searchable --pdf searchable.pdf --verify
```

This explicitly bypasses alias postprocessing and preserves ordinary Unicode extraction, bookmarks and available accessibility properties. It does not guarantee PDF/UA compliance. Default alias mode reduces accessibility, copy/paste and search functionality.

### Python interpreter selection

Starting with version 0.3.0, the alias backend selects the interpreter in this order:

1. Explicit `SANS_AI_PYTHON` environment variable.
2. Python inside an active `VIRTUAL_ENV`.
3. Python inside `.venv-latex` in the current working directory, if present.
4. `python3` on Unix or `python` on Windows.

The program checks imports before compilation and stops on missing dependencies. It never installs Python packages automatically.

## Command reference

```text
sans-ai-rust <STYLE> <INPUT> <OUTPUT_DIR> [VARIATION_CODE] [OPTIONS]
sans-ai-rust --help
sans-ai-rust --version
```

| Argument | Description |
| --- | --- |
| `STYLE` | Required: `regular`, `sans` or `italic` |
| `INPUT` | Required: UTF-8 text or LaTeX source file |
| `OUTPUT_DIR` | Required: output directory, created if needed |
| `VARIATION_CODE` | Optional 24-character base32 code, with optional spaces or hyphens |

| Option | Applicable mode | Behavior |
| --- | --- | --- |
| `-h`, `--help` | All | Print usage |
| `-V`, `--version` | All | Print crate version |
| `--variation-code CODE` | All generation modes | Named alternative to positional code; do not combine both |
| `--pdf FILE` | Text, LaTeX | Generate PDF; required for LaTeX |
| `--reuse-font PATH` | Text | Validate and use an existing generated TTF |
| `--output-text FILE` | Native PDF or font reuse | Save substituted text |
| `--no-perturb` | Text | Disable bidi and zero-width perturbation; PUA substitutions remain |
| `--allow-unsupported` | Non-PDF text | Pass unsupported graphemes through unchanged |
| `--latex` | LaTeX | Force LaTeX mode |
| `--all-styles` | LaTeX | Compatibility flag; all three faces are already generated |
| `--searchable` | LaTeX | Preserve ordinary Unicode extraction |
| `--verify` | LaTeX | Require qpdf structural validation and all listed fonts embedded |
| `--verbose` | LaTeX | Print compilation and verification diagnostics |
| `--` | All | End option parsing |

**Output rules:** PDF and reuse-only outputs refuse to overwrite existing files. Relative output filenames resolve within `OUTPUT_DIR`; absolute paths are accepted. Create nested destination parent directories beforehand. LaTeX does not accept `--reuse-font`, `--output-text` or `--allow-unsupported`. Both PDF workflows disable text perturbation.

| Exit status | Meaning |
| --- | --- |
| 0 | Success, help or version |
| 1 | I/O, dependency, font-generation, encoding, compilation or verification error |
| 2 | Invalid command-line arguments |

## Variation codes and reproducibility

A new 24-character Crockford-style base32 variation is generated from OS randomness unless supplied explicitly or read from the sibling variation file in reuse mode.

```bash
./target/release/sans-ai-rust regular input.txt repeat \
    --variation-code 0123-4567-89AB-CDEF-GHJK-MNPQ --no-perturb
```

The same normalized code, style, algorithm and template reproduce the font and its aliases. To reproduce the encoded text as well, disable perturbation, which otherwise uses independent randomness. A reproducible font does not guarantee byte-identical LaTeX PDFs: compiler versions, timestamps and PDF subsetting may differ.

LaTeX uses a shared code across all generated faces. The CLI prints the variation on success; retain it separately if deterministic reconstruction is needed. A variation code is not a cryptographic encryption key.

## Verification

### Inspect embedded fonts and extract the text layer

```bash
pdffonts output/report.pdf
pdftotext -enc UTF-8 output/report.pdf -
qpdf --check output/report.pdf
```

Check for generated Sans AI font names and `emb=yes`. A subset prefix or `sub=yes` is normal for LaTeX; native PDF embeds the complete font. A `uni=yes` flag only indicates a ToUnicode mapping exists — it does not mean the mapping contains readable original text.

For default output, ordinary prose rendered with generated fonts should extract as PUA characters rather than the original sentences. Mathematical and monospaced content may still be readable.

Starting with 0.3.0, the CLI performs a mandatory independent extraction audit for default LaTeX output even without `--verify`. It also reopens the serialized PDF to verify generated-font mappings and font program fingerprints. The audit rejects zero valid aliases and foreign BMP PUA characters.

A successful run reports:

```text
Extraction mode: PUA aliases (generated fonts)
Extraction audit: PASS (... private-use characters)
Other extracted non-whitespace characters: ...
```

Counts vary with the document. Nonzero other-character counts indicate content outside the alias set and do not establish how much meaningful text is recoverable. A PASS is not an OCR or AI-resistance certification.

### Measure extraction coverage

The following read-only diagnostic counts private-use characters and other non-whitespace characters in Poppler's extracted text:

```bash
pdftotext -enc UTF-8 output/report.pdf extracted.txt
python3 - <<'PY'
from pathlib import Path
text = Path("extracted.txt").read_text(encoding="utf-8")
chars = [c for c in text if not c.isspace()]
pua = sum(0xE000 <= ord(c) <= 0xF8FF for c in chars)
print(f"Private-use characters: {pua}")
print(f"Other characters: {len(chars) - pua}")
print(f"PUA coverage: {100 * pua / len(chars) if chars else 0:.2f}%")
PY
```

This measures extraction coverage, not the probability of concealment from AI. Treat extracted files as potentially sensitive and store them appropriately.

### Check fresh generation

Compile the same source twice with distinct output names and without a variation code. Compare the printed variation codes and generated font identities with `pdffonts`. They should differ between independent runs.

## Troubleshooting

| Symptom | Resolution |
| --- | --- |
| `ModuleNotFoundError: No module named 'fontTools'` or `pypdf` | Install requirements into the interpreter selected by the application; set `SANS_AI_PYTHON` explicitly if needed. |
| `Could not execute latexmk`, `pdffonts` or `pdftotext` | Install the corresponding dependency and check PATH. |
| `qpdf` missing with `--verify` | Install qpdf. |
| `Output already exists` | Choose a new output filename. PDF outputs are not overwritten. |
| Plaintext extracted unexpectedly | Check executable version, confirm `--searchable` was not supplied, generate a new PDF and inspect actual extraction. |
| No generated fonts detected | Check class or package font overrides and ensure the document contains generated-font text. |
| Missing character or unsupported grapheme | Use supported precomposed Latin characters or an explicit suitable LaTeX font; fallback text may be extractable. |
| Font does not match variation | Use the original style, exact variation code and compatible template/algorithm version. |
| Unresolved references or bibliography | Check required packages, source-relative paths and bibliography tool installation. |

### Rebuild rather than invoke a stale binary

```bash
git pull --ff-only
cargo build --release --locked
./target/release/sans-ai-rust --version
./target/release/sans-ai-rust regular document.tex . --pdf NEW.pdf --verify
```

Cargo updates the executable under `target/release/`, not a separately copied executable in the repository root. Version 0.3.0 introduces the independent extraction audit. Earlier 0.2.0 builds may support alias mode without that audit.

## Rust library

The package exposes native font generation, encoding and both PDF backends. See [src/lib.rs](src/lib.rs), [src/pdf.rs](src/pdf.rs) and [src/latex.rs](src/latex.rs).

### Native PDF example

```rust
use sans_ai_rust::{CipherFont, Style};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let font = CipherFont::generate(Style::Regular)?;
    let encoded = font.encode("Bonjour Québec!", false, false)?;
    let pdf = sans_ai_rust::pdf::render(&font, &encoded.text)?;

    std::fs::write("document.pdf", pdf)?;
    println!("Variation: {}", font.variation);
    Ok(())
}
```

`encode` accepts the input string, an allow-unsupported flag and a perturbation flag, in that order. Use `false` for perturbation when producing a native PDF. `decode_aliases` reverses character substitution but does not undo bidi perturbation.

### LaTeX example

```rust
use sans_ai_rust::{latex, Style};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let result = latex::render(
        Path::new("document.tex"),
        Style::Regular,
        None,  // Generate a fresh variation.
        true,  // Strict verification.
        false, // Verbose diagnostics.
    )?;

    std::fs::write("document.pdf", &result.pdf)?;
    println!("Variation: {}", result.variation);
    println!("Embedded faces: {:?}", result.embedded_fonts);
    Ok(())
}
```

Use `latex::render_with_mode` with a final `true` argument to opt into searchable Unicode. The library returns bytes; consumers must enforce their own output path and overwrite policies. The CLI uses exclusive file creation for PDF outputs.

Native applications may load generated TTF bytes into their own rendering system. The legacy TTF's internal name table is retained for upstream compatibility and may differ from the returned family identifier. Qt/JNI bindings are not provided.

Generate local Rust API documentation:

```bash
cargo doc --no-deps --open
```

## Architecture

```mermaid
flowchart TD
    A[UTF-8 input] --> B[Variation code and font generation]
    B --> C{Output mode}
    C -->|Text| D[PUA encoding and optional perturbation]
    D --> E[Encoded text, TTF and HTML preview]
    C -->|Native PDF| F[PUA encoding without perturbation]
    F --> G[Native PDF renderer and full TTF embedding]
    C -->|LaTeX| H[Temporary Unicode-compatible generated fonts]
    H --> I[LuaLaTeX and latexmk typesetting]
    I --> J{Searchable opt-in?}
    J -->|Yes| K[Unicode PDF]
    J -->|No| L[Alias postprocessing and font-map validation]
    L --> M[Independent extraction audit]
    M --> N[Alias PDF]
```

| Component | Responsibility |
| --- | --- |
| [build.rs](build.rs) | Locate and embed the three source font templates |
| [src/lib.rs](src/lib.rs) | Variation codes, public API, character substitution and perturbation |
| [src/font.rs](src/font.rs) | TrueType glyph generation, table reconstruction and checksums |
| [src/pdf.rs](src/pdf.rs) | Native PDF 1.7 rendering, font embedding and alias-only ToUnicode mapping |
| [src/latex.rs](src/latex.rs) | External tool orchestration, temporary workspace, font checks and extraction audit |
| [src/latex_alias.py](src/latex_alias.py) | PDF postprocessing, generated font cmap filtering and serialized mapping checks |
| [src/main.rs](src/main.rs) | CLI parsing, mode selection and output handling |
| [tests/latex_integration.rs](tests/latex_integration.rs) | End-to-end LaTeX regression tests |

### Font-cipher implementation

- Assigns 319 supported Latin characters and punctuation to distinct code points in U+E000–U+F8FF.
- Derives deterministic variations with the upstream seeded xoshiro128** generator and rejection sampling.
- Randomizes glyph order and varies contours through rotation, subdivision, midpoint insertion and coordinate jitter.
- Rebuilds TrueType glyf, loca, hmtx and cmap (formats 4 and 12), updates head, hhea, maxp and OS/2, and recalculates checksums.
- Supports grapheme-aware substitution, optional zero-width separators and bidi-isolated reversal chunks in non-PDF encoding.

### LaTeX PDF pipeline

Unicode compatibility is needed temporarily for normal line breaking and typesetting. The alias backend operates after compilation, remapping generated-font PDF ToUnicode entries to the document's PUA aliases and filtering ordinary Unicode entries from the embedded font cmap tables. Glyph indices, outlines, metrics and page geometry are retained. LaTeX may subset the font, so its final font streams need not match the original full TTF byte for byte.

Common alternate text and metadata properties are removed, bookmark labels become generic while destinations remain, and interactive forms or embedded files are rejected in alias mode. Verification checks generated-font identities before and after processing. A failed alias or verification pass does not publish the intermediate searchable PDF.

A unique temporary workspace is created inside the source directory and cleaned on normal completion or error. Interrupted processes or cleanup failures may leave intermediate files.

## Security and limitations

| Area | Scope |
| --- | --- |
| Conventional PDF text extraction | Generated-font text is substituted with PUA aliases by default. |
| Visual AI and OCR | Not prevented; rendered glyphs remain readable. |
| Mathematical and monospaced fonts | Not covered by generated-font alias remapping. |
| Explicit fallback fonts, imported graphics/PDFs, links | May contain independently extractable text or readable metadata. |
| Reverse engineering | Substitution maps, repeated text patterns and glyph shapes can be analyzed. |
| Confidentiality | No encryption, key-based access control, or guarantee against data recovery. |
| Accessibility | Default mode degrades text search, copying and assistive technology support. |

The native text input limit is 100,000 UTF-16 code units. The font repertoire covers common Latin characters, accents, digits and punctuation, not arbitrary Unicode scripts. `--allow-unsupported` applies only to non-PDF text workflows and may leave plaintext unchanged. Font generation assumes valid, trusted template assets.

Only compile trusted LaTeX sources. Although shell escape and latexmk startup files are disabled, LuaTeX, TeX packages and bibliography tools are not a security sandbox. They can access files permitted to the process. Use external isolation and resource limits for untrusted inputs. Protect source files, variation records, compiler diagnostics and temporary build artifacts as appropriate.

## Development and testing

```bash
cargo test --locked --all-targets
cargo test --locked --test latex_integration -- --ignored --nocapture
```

The first command runs native tests; the second requires the optional LaTeX and PDF dependencies. Regression coverage includes upstream font golden vectors, glyph and metric preservation, checksums, variation reproducibility, CLI routing, PDF layout, generated font embedding, actual extraction and decoding, fixed-variation pixel equality, searchable opt-in, output collision protection, and failure cleanup. Version 0.3.0 adds dependency preflight and rejection of a postprocessor that returns an unmodified searchable document.

GitHub Actions runs native Rust tests on Linux and Windows and the LaTeX integration suite on Linux. Consult the [workflow runs](https://github.com/jordanlegare/doitrightthefirsttime/actions/workflows/latex.yml) for the actual result of a particular revision.

## Attribution and licensing

This native port is based on the Sans AI Chrome extension 6.0.0 combined font-cipher conversion routines. It preserves the reference variation algorithm and the three original template styles. It does not implement the extension's separate homoglyph-only or unkeyed conversion paths.

Font and extension redistribution rights have not been independently established. Verify applicable source-code and font licenses before distributing binaries, templates or derivative fonts.
