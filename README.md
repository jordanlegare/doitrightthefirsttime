# Sans AI native Rust port (extension 6.0.0)

A standalone Rust library and CLI based on the font-cipher and combined conversion routines in the supplied Sans AI Chrome extension `background.js`. It does not require JavaScript, Chrome, or external font files at runtime. This is text obfuscation, not encryption, access control, or protection against OCR.

## Build with statically embedded font templates

From the root of this crate, extract the three original templates from your own `sans_ai.tar.gz`:

```sh
mkdir -p fonts
tar -xzf /path/to/sans_ai.tar.gz -C . \
    fonts/cipher-template.ttf \
    fonts/cipher-template-sans.ttf \
    fonts/cipher-template-italic.ttf
cargo build --release
cargo test --release
```

Alternatively, point to an existing extension directory's `fonts` subdirectory:

```sh
SANS_AI_FONT_DIR=/absolute/path/to/fonts cargo build --release
SANS_AI_FONT_DIR=/absolute/path/to/fonts cargo test --release
```

`build.rs` copies the templates into Cargo's build output; `include_bytes!` embeds each into the binary/library at compile time. The font templates are not redistributed in this source package. The resulting binary still uses the platform's normal Rust linking defaults; static embedding of the fonts does not imply a fully statically linked executable.

## Library

```rust
use sans_ai_rust::{CipherFont, Style};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let font = CipherFont::generate(Style::Sans)?;
    let encoded = font.encode("Bonjour Québec!", false, true)?;
    // Register font.ttf in the renderer using its in-memory font loading API.
    println!("{} {}", font.family, encoded.text);
    // Save the variation code and style to recreate the same font.
    let restored = CipherFont::from_code(&font.variation, font.style)?;
    assert_eq!(font.ttf, restored.ttf);
    Ok(())
}
```

The `encode` arguments are text, allow unsupported graphemes, and enable Unicode perturbation. `false` for unsupported characters is strict. `false` for perturbation still applies the private-use substitutions, but omits invisible separators and bidi overrides, and permits direct reversal with `decode_aliases`. With perturbation on, `decode_aliases` does not reconstruct the original logical string. Store the original separately if you need editable text, search or accessibility.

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
    <INPUT>             Path to a UTF-8 plain-text file (required).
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
    Input is limited to 100,000 UTF-16 code units. Unsupported characters can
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

## Algorithm

- 24-character Crockford-style base32 variation code; seeded xoshiro128** PRNG with the extension's initialization and rejection sampling.
- 319 character aliases assigned without replacement from U+E000 through U+F8FF; spaces and zero-width control glyphs are handled separately.
- Random glyph order, midpoint insertion and quadratic curve subdivision (35% probability), coordinate jitter (±2 units), contour rotation and shuffling.
- Rebuilt TrueType `glyf`, `loca`, `hmtx`, `cmap` (formats 4 and 12), plus adjusted `head`, `hhea`, `maxp`, `OS/2` and checksums.
- Grapheme-aware substitution, zero-width separators, bidi-isolated reversal chunks and unsupported-character validation. Unicode segmentation/regex database versions can differ from Chromium. The port covers combined conversion with reusable variation codes, not the extension's separate homoglyph-only or unkeyed conversion paths. Fresh codes use OS entropy; perturbation is seeded separately from OS entropy and will differ between calls, as upstream does.

## Verification and limitations

The original JavaScript was executed under Node.js against all three supplied templates to generate fixed reference vectors. `cargo test` includes expected byte lengths, FNV-1a fingerprints, aliases and whole-font checksums for these vectors. The PDF module includes embedding, wrapping and pagination tests, and the CLI has new option-parsing tests. No Rust compiler was available in the creation environment, so the Rust implementation has not been compiled or executed there; the tests are supplied for local verification. The template parser assumes trusted, valid embedded font data; it is not an arbitrary untrusted-TTF parser. Font and extension redistribution rights have not been established; confirm licensing before shipping a binary or derivative implementation. No font files are included in this archive.

PDF design validation: a separate reference PDF constructed using the upstream JavaScript-generated regular font for `H2T0-13BW-6ZEV-5GCR-38SG-4S2A` and the same PDF font dictionaries rendered correctly in Poppler. `pdffonts` reported an embedded, non-subset CID TrueType font, and `pdftotext` returned private-use aliases rather than the original sample text. This validates the PDF design, not compilation or runtime execution of the Rust implementation.
