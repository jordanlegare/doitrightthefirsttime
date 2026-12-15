//! Native, fail-closed alias postprocessing for our LuaLaTeX output.
//! Only generated-font text is substituted; this is not OCR protection.
use crate::{font, latex_pdf::{self as pdf, bad, get, named, Id, Pdf, Result, Value}};
use regex::Regex;
use std::{collections::{BTreeMap, BTreeSet}, fmt::Write as _};

type Aliases = BTreeMap<char,char>;
type CidMappings = BTreeMap<u16, Vec<u16>>;

fn hex_bytes(s: &str) -> Result<Vec<u8>> {
    let hex = s.strip_prefix('<').and_then(|s| s.strip_suffix('>')).ok_or_else(|| bad("expected CMap hex string"))?;
    if hex.is_empty() || hex.len() % 2 != 0 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad("invalid CMap hex string"));
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i+2],16).map_err(|_| bad("invalid CMap hexadecimal byte"))).collect()
}
fn cid(s: &str) -> Result<u16> {
    let bytes: [u8;2] = hex_bytes(s)?.try_into().map_err(|_| bad("expected two-byte CID"))?;
    Ok(u16::from_be_bytes(bytes))
}
fn increment(bytes: &mut [u8]) -> Result<()> {
    for byte in bytes.iter_mut().rev() {
        let (next,carry) = byte.overflowing_add(1);
        *byte = next;
        if !carry { return Ok(()); }
    }
    Err(bad("CMap range destination overflow"))
}

fn add_mapping(entries: &mut BTreeMap<u16, Vec<u16>>, source: u16, dst: &[u8], aliases: &Aliases, allowed: &BTreeSet<char>) -> Result<()> {
    if dst.is_empty() || dst.len() % 2 != 0 || dst.len() > 1024 {
        return Err(bad("invalid UTF-16 CMap destination"));
    }
    let utf16: Vec<_> = dst.chunks_exact(2).map(|b| u16::from_be_bytes([b[0],b[1]])).collect();
    let plain = String::from_utf16(&utf16).map_err(|_| bad("invalid CMap UTF-16"))?;
    let encoded: String = plain.chars().map(|c| aliases.get(&c).copied().unwrap_or(c)).collect();
    if encoded.chars().any(|c| c != ' ' && c != '\u{a0}' && !allowed.contains(&c)) {
        return Err(bad("unsupported Unicode in generated font ToUnicode map"));
    }
    if entries.insert(source, encoded.encode_utf16().collect()).is_some() {
        return Err(bad("duplicate CMap CID mapping"));
    }
    Ok(())
}

/// Expand bfchar and both bfrange forms to canonical two-byte-CID entries.
fn remap_cmap(data: &[u8], aliases: &Aliases) -> Result<(Vec<u8>, CidMappings)> {
    let text = std::str::from_utf8(data).map_err(|_| bad("non-UTF-8 generated CMap"))?;
    let text = text.lines().map(|line| line.split('%').next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let blocks = Regex::new(r"(?s)(\d+)\s+begin(bfchar|bfrange)\b(.*?)end(bfchar|bfrange)\b").expect("static regex");
    let token_re = Regex::new(r"<[0-9A-Fa-f]+>|\[|\]").expect("static regex");
    let space_re = Regex::new(r"\s+").expect("static regex");
    if text.contains("usecmap") {
        return Err(bad("inherited CMaps unsupported in generated fonts"));
    }
    let spaces = Regex::new(r"(?s)1\s+begincodespacerange\s*<0000>\s*<FFFF>\s*endcodespacerange").expect("static regex");
    if !spaces.is_match(&text) || text.matches("begincodespacerange").count() != 1 {
        return Err(bad("unexpected generated font codespace"));
    }
    let allowed = aliases.values().copied().collect::<BTreeSet<_>>();
    let mut entries = BTreeMap::new();
    let mut seen = 0;
    for block in blocks.captures_iter(&text) {
        seen += 1;
        if block[2] != block[4] { return Err(bad("mismatched CMap block")); }
        let count: usize = block[1].parse().map_err(|_| bad("invalid CMap block count"))?;
        if count > 65536 { return Err(bad("CMap block exceeds CID space")); }
        let raw = &block[3];
        if !space_re.replace_all(&token_re.replace_all(raw,""),"").is_empty() {
            return Err(bad("unsupported CMap block syntax"));
        }
        let mut tokens = token_re.find_iter(raw).map(|m| m.as_str()).peekable();
        for _ in 0..count {
            let lo = cid(tokens.next().ok_or_else(|| bad("truncated CMap"))?)?;
            if &block[2] == "bfchar" {
                let dst = hex_bytes(tokens.next().ok_or_else(|| bad("missing CMap destination"))?)?;
                add_mapping(&mut entries,lo,&dst,aliases,&allowed)?;
                continue;
            }
            let hi = cid(tokens.next().ok_or_else(|| bad("missing CMap range end"))?)?;
            if hi < lo { return Err(bad("reversed CMap range")); }
            if tokens.peek() == Some(&"[") {
                tokens.next();
                for code in lo..=hi {
                    let dst = hex_bytes(tokens.next().ok_or_else(|| bad("truncated CMap range array"))?)?;
                    add_mapping(&mut entries,code,&dst,aliases,&allowed)?;
                }
                if tokens.next() != Some("]") { return Err(bad("invalid CMap range array")); }
            } else {
                let mut dst = hex_bytes(tokens.next().ok_or_else(|| bad("missing CMap range destination"))?)?;
                for code in lo..=hi {
                    add_mapping(&mut entries,code,&dst,aliases,&allowed)?;
                    if code != hi { increment(&mut dst)?; }
                }
            }
        }
        if tokens.next().is_some() { return Err(bad("CMap block count mismatch")); }
    }
    if seen != text.matches("beginbfchar").count() + text.matches("beginbfrange").count()
        || seen != text.matches("endbfchar").count() + text.matches("endbfrange").count()
        || entries.is_empty() {
        return Err(bad("missing or unsupported generated CMap blocks"));
    }
    let mut out = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /SansAIAliases def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    let ordered = entries.iter().collect::<Vec<_>>();
    for chunk in ordered.chunks(100) {
        writeln!(out,"{} beginbfchar",chunk.len()).unwrap();
        for (source,dst) in chunk {
            write!(out,"<{source:04X}> <").unwrap();
            for unit in dst.iter() { write!(out,"{unit:04X}").unwrap(); }
            out.push_str(">\n");
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    Ok((out.into_bytes(), entries))
}

#[derive(Debug, PartialEq, Eq)]
struct Face {
    name: String,
    cmap: Id,
    font: Id,
}
fn faces(doc: &Pdf, families: &[String]) -> Result<BTreeMap<Id,Face>> {
    let mut found = BTreeMap::new();
    for (&id,obj) in &doc.objects {
        let Ok(d) = obj.value.dict() else { continue };
        if !named(d,b"Type",b"Font") || !named(d,b"Subtype",b"Type0") { continue; }
        let Some(name) = d.get(b"BaseFont".as_slice()).and_then(Value::name) else { continue };
        let name = std::str::from_utf8(name).map_err(|_| bad("invalid generated PostScript name"))?;
        let name = name.split_once('+').map_or(name,|(_,tail)| tail);
        if !families.iter().any(|f| f == name) { continue; }
        if !named(d,b"Encoding",b"Identity-H") { return Err(bad("unexpected generated font encoding")); }
        let cmap = get(d,b"ToUnicode")?.reference()?;
        let Value::Array(descendants) = doc.resolve(get(d,b"DescendantFonts")?)? else {
            return Err(bad("invalid descendant fonts"));
        };
        if descendants.len() != 1 { return Err(bad("expected exactly one descendant font")); }
        let desc = doc.resolve(&descendants[0])?.dict()?;
        if !named(desc,b"Subtype",b"CIDFontType2") ||
            (desc.contains_key(b"CIDToGIDMap".as_slice()) && !named(desc,b"CIDToGIDMap",b"Identity")) {
            return Err(bad("unexpected generated CID font or CIDToGIDMap"));
        }
        let descriptor = doc.resolve(get(desc,b"FontDescriptor")?)?.dict()?;
        let font = get(descriptor,b"FontFile2")?.reference()?;
        found.insert(id,Face { name: name.to_owned(), cmap, font });
    }
    let actual: BTreeSet<_> = found.values().map(|f| f.name.as_str()).collect();
    let expected: BTreeSet<_> = families.iter().map(String::as_str).collect();
    if actual.is_empty() || actual != expected {
        return Err(bad("generated font set mismatch during native PDF alias processing"));
    }
    Ok(found)
}
fn collect_contents(doc: &Pdf, v: &Value, ids: &mut BTreeSet<Id>, depth: usize) -> Result<()> {
    if depth > 64 { return Err(bad("page content nesting limit exceeded")); }
    match v {
        Value::Ref(id) => {
            let obj = doc.object(*id)?;
            if obj.stream.is_some() { ids.insert(*id); }
            else { collect_contents(doc,&obj.value,ids,depth+1)?; }
        }
        Value::Array(a) => for v in a { collect_contents(doc,v,ids,depth+1)?; },
        _ => return Err(bad("invalid page content reference")),
    }
    Ok(())
}

fn strip_document(doc: &mut Pdf) -> Result<()> {
    let root = get(&doc.trailer,b"Root")?.reference()?;
    let catalog = doc.object(root)?.value.dict()?;
    if catalog.contains_key(b"AcroForm".as_slice()) {
        return Err(bad("interactive forms unsupported in alias mode"));
    }
    if let Some(names) = catalog.get(b"Names".as_slice()) {
        if doc.resolve(names)?.dict()?.contains_key(b"EmbeddedFiles".as_slice()) {
            return Err(bad("embedded files unsupported in alias mode"));
        }
    }
    let mut content_ids = BTreeSet::new();
    for (&id,obj) in &doc.objects {
        let Ok(d) = obj.value.dict() else { continue };
        if named(d,b"Type",b"EmbeddedFile") || named(d,b"Subtype",b"FileAttachment") {
            return Err(bad("embedded files unsupported in alias mode"));
        }
        if named(d,b"Type",b"Page") {
            if let Some(contents) = d.get(b"Contents".as_slice()) {
                collect_contents(doc,contents,&mut content_ids,0)?;
            }
        }
        if obj.stream.is_some() && named(d,b"Subtype",b"Form") {
            // Imported Form XObjects may be compressed and are outside the
            // generated-font alias scope; reject rather than silently retain
            // alternate-text properties in their content.
            content_ids.insert(id);
        }
    }
    for id in content_ids {
        let original = doc.plain_stream(id)?;
        let clean = pdf::strip_content(original)?;
        if clean != original { doc.replace_stream(id,clean)?; }
    }
    doc.trailer.remove(b"Info".as_slice());
    doc.objects.get_mut(&root).ok_or_else(|| bad("missing catalog"))?.value.dict_mut()?.remove(b"StructTreeRoot".as_slice());
    let mut outline = 0;
    for obj in doc.objects.values_mut() {
        pdf::strip_properties(&mut obj.value);
        let Ok(d) = obj.value.dict_mut() else { continue };
        if d.contains_key(b"Title".as_slice()) &&
            (d.contains_key(b"Parent".as_slice()) || d.contains_key(b"Dest".as_slice())) {
            outline += 1;
            d.insert(b"Title".to_vec(),Value::Raw(format!("(Section {outline})").into_bytes()));
        }
        if named(d,b"Type",b"Annot") || (d.contains_key(b"Subtype".as_slice()) && d.contains_key(b"Rect".as_slice())) {
            for key in [b"Contents".as_slice(),b"T",b"Subj",b"RC"] { d.remove(key); }
        }
    }
    doc.prune()
}

pub(crate) fn rewrite(source: &[u8], families: &[String], aliases: &Aliases) -> Result<Vec<u8>> {
    let mut doc = Pdf::parse(source)?;
    doc.prune()?;
    let generated = faces(&doc,families)?;
    let mut maps = BTreeMap::new();
    let mut fonts = BTreeMap::new();
    for face in generated.values() {
        if !maps.contains_key(&face.cmap) {
            let (mapped, entries) = remap_cmap(doc.plain_stream(face.cmap)?,aliases)?;
            doc.replace_stream(face.cmap,mapped.clone())?;
            maps.insert(face.cmap,(mapped, entries));
        }
        // Validate every face, even if more than one CMap refers to the
        // same embedded font stream.
        let entries = &maps[&face.cmap].1;
        let filtered = font::latex_alias_only(doc.plain_stream(face.font)?,aliases,entries)?;
        if !fonts.contains_key(&face.font) {
            doc.replace_stream(face.font,filtered.clone())?;
            doc.objects.get_mut(&face.font).unwrap().value.dict_mut()?.insert(b"Length1".to_vec(),Value::integer(filtered.len()));
            fonts.insert(face.font,filtered);
        } else if fonts[&face.font] != filtered {
            return Err(bad("shared embedded font changed during alias validation"));
        }
    }
    strip_document(&mut doc)?;
    let serialized = doc.serialize()?;
    let checked = Pdf::parse(&serialized)?;
    if faces(&checked,families)? != generated {
        return Err(bad("serialized generated font identity changed"));
    }
    for (&id,(expected, entries)) in &maps {
        let actual = checked.plain_stream(id)?;
        let (remapped, reparsed) = remap_cmap(actual,aliases)?;
        if actual != expected.as_slice() || &remapped != expected || &reparsed != entries {
            return Err(bad("serialized generated ToUnicode map failed alias validation"));
        }
    }
    for face in generated.values() {
        let actual = checked.plain_stream(face.font)?;
        let expected = &fonts[&face.font];
        if actual != expected.as_slice() ||
            font::latex_alias_only(actual,aliases,&maps[&face.cmap].1)? != *expected {
            return Err(bad("serialized embedded font failed alias validation"));
        }
    }
    let catalog = checked.object(get(&checked.trailer,b"Root")?.reference()?)?.value.dict()?;
    if checked.trailer.contains_key(b"Info".as_slice()) || catalog.contains_key(b"Metadata".as_slice()) ||
        catalog.contains_key(b"StructTreeRoot".as_slice()) {
        return Err(bad("metadata survived alias processing"));
    }
    Ok(serialized)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn aliases() -> Aliases { [('A','\u{e123}'),('B','\u{e456}'),('C','\u{e789}')].into_iter().collect() }
    fn input(block: &str) -> Vec<u8> {
        format!("1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n{block}").into_bytes()
    }
    #[test]
    fn remaps_cid_ranges_and_arrays() {
        let original = input("1 beginbfchar\n<0001> <0041>\nendbfchar\n2 beginbfrange\n<0002> <0003> <0042>\n<0004> <0005> [<00410042><0020>]\nendbfrange");
        let (mapped, entries) = remap_cmap(&original,&aliases()).unwrap();
        let s = String::from_utf8(mapped.clone()).unwrap();
        for expected in ["<0001> <E123>","<0002> <E456>","<0003> <E789>","<0004> <E123E456>","<0005> <0020>"] {
            assert!(s.contains(expected),"{s}");
        }
        assert_eq!((mapped.clone(), entries),remap_cmap(&mapped,&aliases()).unwrap());
    }
    #[test]
    fn malformed_and_plaintext_mappings_fail() {
        for block in ["1 beginbfchar\n<0001> <005A>\nendbfchar",
                      "2 beginbfchar\n<0001> <0041>\nendbfchar",
                      "1 beginbfrange\n<0002> <0001> <0041>\nendbfrange",
                      "2 beginbfchar\n<0001> <0041>\n<0001> <0042>\nendbfchar"] {
            assert!(remap_cmap(&input(block),&aliases()).is_err());
        }
    }
}
