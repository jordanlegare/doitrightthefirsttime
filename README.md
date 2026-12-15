# Sans AI native Rust port (extension 6.0.0)

A standalone Rust library and CLI based on the font-cipher and combined conversion routines in the supplied Sans AI Chrome extension `background.js`. It does not require JavaScript, Chrome, or external font files at runtime. This is text obfuscation, not encryption, access control, or protection against OCR.

## CLI

After compiling, the executable is `target/release/sans-ai-rust` (on Windows, `target\release\sans-ai-rust.exe`). Run the built-in help without any input file:

```sh
./target/release/sans-ai-rust --help
./target/release/sans-ai-rust --version
# Or directly through Cargo:
cargo run --release -- --help
```

### Command reference

```text
Sans AI Rust — generate a font cipher and encode UTF-8 text.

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
    --latex             Explicit LaTeX mode (automatically selected for .tex).
    --all-styles        LaTeX: generate all three existing faces (default).
    --searchable        LaTeX: opt into searchable Unicode text (PUA aliases by default).
    --verify            LaTeX: qpdf check and require all fonts embedded.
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
    sans-ai-rust regular input.txt output --reuse-font existing.ttf --pdf document.pdf
    sans-ai-rust italic input.txt output --no-perturb
    sans-ai-rust sans input.txt output --variation-code 0123-4567-89AB-CDEF-GHJK-MNPQ
    sans-ai-rust regular input.txt output 0123-4567-89AB-CDEF-GHJK-MNPQ --no-perturb

NOTES:
    Font templates are embedded at compile time; no external template files
    are required at runtime. A variation code plus the same style recreates
    the font and aliases, but perturbation is randomized on each encoding.
    Plain-text input is limited to 100,000 UTF-16 code units. Unsupported characters can
    remain readable when passed through; keep the original text separately.
    This is text obfuscation, not encryption or guaranteed OCR resistance.

EXIT STATUS:
    0   Success, help, or version.
    1   File, font-generation, or encoding error.
    2   Invalid command-line arguments.
```

### Quick start

```sh
printf 'Bonjour Québec!\n' > input.txt
cargo run --release -- sans input.txt output
cargo run --release -- sans input.txt output2 0123-4567-89AB-CDEF-GHJK-MNPQ --no-perturb
cargo run --release -- sans input.txt output3 --variation-code 0123-4567-89AB-CDEF-GHJK-MNPQ --no-perturb
```

Open `output/preview.html` in a browser to view the encoded text using the generated font. Keep the generated TTF next to the preview. For repeatable encoded text as well as a repeatable font, reuse the same variation code and style with `--no-perturb`. `--allow-unsupported` leaves unsupported graphemes unencoded and may require a fallback font; it does not disable private-use collision checks or the input-length limit.

Outputs: `encoded.txt`, `variation.txt`, generated TTF, and `preview.html`. The generated font is different from the embedded static templates. An application must register the generated font alongside its encoded text. Qt6 can use `QFontDatabase::addApplicationFontFromData`; Android can load a generated font via the Android font APIs. The generated font's internal name table is retained from the original template for compatibility with upstream byte output; do not assume that it equals the CSS family name returned by this library. Native font registration should use the family returned by the renderer; multiple simultaneously loaded fonts may need unique internal name tables or isolated rendering contexts. This port does not implement Qt/JNI bindings or extraction from existing PDFs.

## Encode a text file into PDF using an existing generated TTF

```sh
./target/release/sans-ai-rust regular original.txt . \
    --reuse-font SansAI6F8D35F919CB887C.ttf \
    --variation-code H2T0-13BW-6ZEV-5GCR-38SG-4S2A \
    --pdf protected.pdf
```

The variation code can be omitted if `variation.txt` is next to the supplied TTF. The program reconstructs the deterministic reference font in memory to check the supplied bytes and reject mismatched codes, styles or versions; the original TTF is not rewritten. The exact supplied TTF bytes are embedded in the PDF (not a subset). `--output-text encoded-new.txt` additionally writes the PUA-encoded UTF-8 text. `--reuse-font` without `--pdf` writes only encoded text (default `encoded.txt`). New-mode outputs must not already exist. Relative output filenames are resolved under `OUTPUT_DIR`; absolute paths are also accepted. Nested output parent directories must already exist.

PDF mode renders the private-use substitutions directly as positioned glyph IDs, uses a ToUnicode map containing only the encoded PUA aliases (and space), disables bidi/zero-width perturbation, and wraps/paginates text on A4 pages at 12 points with 48-point margins. Tabs become four spaces and nonbreaking spaces become ordinary spaces. Unsupported characters and explicit format controls are rejected instead of producing missing glyphs. No plaintext, variation code, or original text attachment is intentionally stored in the PDF. This is not encryption, and it does not prevent OCR or font-based reverse engineering. PDF input extraction, image handling, glyph-order shuffling and original PDF layout preservation are not implemented by this mode.

Generate a new cipher and PDF without writing a separate TTF with `--pdf new.pdf` and no `--reuse-font`. The generated variation code is printed to stdout; retain it if you need to reproduce the font. Existing normal (non-PDF) mode is unchanged.


## Compile a LaTeX project to PDF using freshly generated fonts

This is a second PDF backend; the original plain-text PUA PDF renderer and
its deterministic variation-code compatibility are unchanged. LaTeX mode
uses the existing three templates (regular, sans, italic), not additional
font assets, and requires external LaTeX tools **only when invoked**.

On Debian/Ubuntu:

```sh
sudo apt install texlive-luatex texlive-latex-extra texlive-fonts-recommended \
    latexmk biber poppler-utils qpdf python3 python3-venv
python3 -m venv .venv-latex
. .venv-latex/bin/activate
python -m pip install -r requirements-latex.txt
export SANS_AI_PYTHON="$VIRTUAL_ENV/bin/python"
cargo build --release
```

On Windows install a current TeX Live or MiKTeX distribution with LuaLaTeX,
fontspec and latexmk (and Perl if required), Poppler's pdffonts, and qpdf.
Ensure the executables are available on PATH. The generated TTFs are loaded
by filename; system font installation is not required. For default alias mode,
install Python 3 and run `python -m pip install -r requirements-latex.txt`.
Set `SANS_AI_PYTHON` to the full interpreter path if necessary. The program
selects `SANS_AI_PYTHON` first, then an active `VIRTUAL_ENV`, then `.venv-latex` in the current working directory, and finally `python3` on Unix or `python` on Windows. It checks both imports before compiling; missing packages stop the build without publishing a PDF. `--searchable`
requires no Python packages.

```sh
# Auto-detect .tex (case-insensitive), generate new font variation.
./target/release/sans-ai-rust regular document.tex . --pdf OUTPUT.pdf

# Equivalent explicit mode, with stricter validation.
./target/release/sans-ai-rust regular document.tex output \
    --latex --all-styles --verify --verbose --pdf report.pdf

# Explicitly opt into readable text extraction (no alias postprocessing).
./target/release/sans-ai-rust regular document.tex output --searchable --pdf accessible.pdf

# Select a different default text face, or reproduce a variation.
./target/release/sans-ai-rust sans document.tex output --pdf sans.pdf
./target/release/sans-ai-rust italic document.tex output --pdf italic.pdf
./target/release/sans-ai-rust regular document.tex output \
    --variation-code 0123-4567-89AB-CDEF-GHJK-MNPQ --pdf repeat.pdf
```

LaTeX automatically generates all three faces, so --all-styles is optional.
The positional style selects the default body face. The sans family uses the
generated sans face; the italic shape uses the generated italic face.
Bold and bold italic are synthetic (fontspec FakeBold); sans italic uses the
available italic template. Monospace and mathematical fonts are intentionally
left to LaTeX, rather than inventing unsupported template styles.

The main input is staged verbatim and compiled with a fontspec hook before
the document body. There is no regex encoding or rewriting of LaTeX commands.
Relative inputs, graphics and bibliographies are resolved from the original
document directory. latexmk handles reruns and available bibliography tools.
For complex projects, classes that override fonts, special output directories,
packages requiring shell escape, and nested include paths, compatibility
must be tested; use ordinary LuaLaTeX-compatible projects.

Each build generates a shared fresh variation code (or uses the explicit
code), then derives three TTFs with the same randomized glyph outlines,
glyph indices and metrics as the corresponding cipher fonts. A separate
LaTeX-compatible cmap adds normal Unicode entries to those same glyphs;
unique internal and PostScript names distinguish the build. Legacy cipher
TTFs and their golden vectors are not changed. The compiler may subset the
generated TTFs, so embedded font streams need not be byte-identical to the
complete font. Font names are checked using pdffonts before writing the final
PDF. With --verify, qpdf must also pass its structural check and every listed
font must be embedded. --verbose prints compiler and verification diagnostics.

**Default output:** after LuaLaTeX has finished typesetting, the embedded
generated fonts' PDF ToUnicode maps are rewritten to the same variation's
private-use aliases as native text PDF mode. Their embedded TrueType cmap
tables are also filtered to those aliases and spaces. Character IDs, glyph
outlines, positioning and page geometry are retained. Common alternative
text properties and document metadata are removed; outline labels become
generic section names while destinations remain. Interactive forms and
embedded files are rejected in default mode. The intermediate searchable PDF
is never published if the alias pass fails. Python and the pinned package
ranges in requirements-latex.txt are required for this pass.

Use `--searchable` to retain normal Unicode extraction, accessible text
properties, bookmarks and metadata. The default intentionally reduces
copy/paste, search and accessibility. It is **obfuscation, not encryption or
a guarantee against AI, OCR or reverse engineering**. Visually readable
content remains readable to image-capable systems. Mathematical and
monospace fonts, explicit fallback fonts, imported graphics/PDFs, hyperlink
URLs and other non-generated content are outside the generated-font alias
coverage and may remain extractable. The original 319-character repertoire
is unchanged. Missing characters are errors rather than silent missing
glyphs. Use `pdftotext OUTPUT.pdf -` to inspect actual extraction results.

The Rust library's `latex::render` defaults to alias mode; callers wanting
searchable output can call `latex::render_with_mode` with its final
`searchable` argument set to true.

Compilation uses a uniquely named temporary directory under the source
project directory (which must be writable). Generated fonts, staged source,
driver and auxiliary files are cleaned on success or failure. Existing output
files are never intentionally overwritten. The final PDF is only written after
compilation and font verification succeed. --reuse-font, --output-text and
--allow-unsupported are rejected in LaTeX mode. The variation and actually
embedded generated font names are printed on success.

Only compile **trusted** LaTeX documents. Shell escape and latexmk startup
configuration are disabled, but TeX/LuaTeX and bibliography tools are not a
security sandbox. They may read files available to the process and trusted
projects can override settings. For untrusted inputs use an externally
sandboxed, resource-limited environment.

### Tests

```sh
cargo test --locked --all-targets
cargo test --locked --test latex_integration -- --ignored --nocapture
```

The first command includes cmap equivalence, glyph/metric preservation, font
checksums, CLI routing and verification parser tests, plus the existing golden
cipher tests. The second requires all external tools and exercises actual
LuaLaTeX compilation, included files, equations, tables, cross-references,
font embedding, fresh variation, default alias extraction, variation-based
decoding, explicit searchable mode, page-render equality, fail-closed behavior,
output collision protection and failure cleanup.

## Algorithm

- 24-character Crockford-style base32 variation code; seeded xoshiro128** PRNG with the extension's initialization and rejection sampling.
- 319 character aliases assigned without replacement from U+E000 through U+F8FF; spaces and zero-width control glyphs are handled separately.
- Random glyph order, midpoint insertion and quadratic curve subdivision (35% probability), coordinate jitter (±2 units), contour rotation and shuffling.
- Rebuilt TrueType `glyf`, `loca`, `hmtx`, `cmap` (formats 4 and 12), plus adjusted `head`, `hhea`, `maxp`, `OS/2` and checksums.
- Grapheme-aware substitution, zero-width separators, bidi-isolated reversal chunks and unsupported-character validation. Unicode segmentation/regex database versions can differ from Chromium. The port covers combined conversion with reusable variation codes, not the extension's separate homoglyph-only or unkeyed conversion paths. Fresh codes use OS entropy; perturbation is seeded separately from OS entropy and will differ between calls, as upstream does.

## Verification and limitations

The original JavaScript was executed under Node.js against all three supplied templates to generate fixed reference vectors. `cargo test` includes expected byte lengths, FNV-1a fingerprints, aliases and whole-font checksums for these vectors. The PDF module includes embedding, wrapping and pagination tests, and the CLI has new option-parsing tests. No Rust compiler was available in the creation environment, so the Rust implementation has not been compiled or executed there; the tests are supplied for local verification. The template parser assumes trusted, valid embedded font data; it is not an arbitrary untrusted-TTF parser. Font and extension redistribution rights have not been established; confirm licensing before shipping a binary or derivative implementation. No font files are included in this archive.

PDF design validation: a separate reference PDF constructed using the upstream JavaScript-generated regular font for `H2T0-13BW-6ZEV-5GCR-38SG-4S2A` and the same PDF font dictionaries rendered correctly in Poppler. `pdffonts` reported an embedded, non-subset CID TrueType font, and `pdftotext` returned private-use aliases rather than the original sample text. This validates the PDF design, not compilation or runtime execution of the Rust implementation.

### Verify the installed executable (0.3.0 or later)

The repository-root executable, if present, is not updated by Cargo. Rebuild and invoke the actual release binary explicitly:

```sh
git pull --ff-only
cargo build --release --locked
./target/release/sans-ai-rust --version
./target/release/sans-ai-rust regular document.tex . --pdf NEW.pdf --verify
pdftotext NEW.pdf -
```

Default LaTeX output now requires an independent Poppler extraction audit even without `--verify`. The audit refuses to publish the PDF if no PUA characters belonging to this variation are extracted, or if it contains foreign BMP PUA characters. The Python helper also reopens the serialized document and checks the generated fonts' alias-only mappings and embedded font program fingerprints. The CLI reports `Extraction audit: PASS` and separate counts of private-use and other non-whitespace extracted characters. This verifies generated-font obfuscation, not whole-document confidentiality: other font families, math, imported graphics/PDFs, hyperlinks and visually readable content may still be extractable or recognized by OCR/AI. Do not use this as an access-control mechanism. Use `--searchable` only when ordinary extraction and accessibility are desired.
