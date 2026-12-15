//! Strict reader/writer for the single-revision, classic-xref PDFs emitted
//! by our LuaLaTeX driver. Not a general-purpose PDF parser. No decompression
//! or object-stream recovery is attempted; unsupported input fails closed.
use std::{collections::{BTreeMap, BTreeSet}, io::{self, Write}};

pub(crate) type Id = (u32, u16);
pub(crate) type Dict = BTreeMap<Vec<u8>, Value>;
pub(crate) type Result<T> = io::Result<T>;
pub(crate) fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value {
    Name(Vec<u8>),
    Raw(Vec<u8>),
    Ref(Id),
    Array(Vec<Value>),
    Dict(Dict),
}
impl Value {
    pub(crate) fn dict(&self) -> Result<&Dict> {
        if let Self::Dict(d) = self { Ok(d) } else { Err(bad("expected PDF dictionary")) }
    }
    pub(crate) fn dict_mut(&mut self) -> Result<&mut Dict> {
        if let Self::Dict(d) = self { Ok(d) } else { Err(bad("expected PDF dictionary")) }
    }
    pub(crate) fn reference(&self) -> Result<Id> {
        if let Self::Ref(id) = self { Ok(*id) } else { Err(bad("expected indirect PDF reference")) }
    }
    pub(crate) fn name(&self) -> Option<&[u8]> {
        if let Self::Name(n) = self { Some(n) } else { None }
    }
    fn number(&self) -> Result<usize> {
        if let Self::Raw(n) = self { uint(n) } else { Err(bad("expected PDF integer")) }
    }
    pub(crate) fn integer(n: usize) -> Self { Self::Raw(n.to_string().into_bytes()) }
}
pub(crate) fn get<'a>(d: &'a Dict, key: &[u8]) -> Result<&'a Value> {
    d.get(key).ok_or_else(|| bad(format!("missing PDF /{}", String::from_utf8_lossy(key))))
}
pub(crate) fn named(d: &Dict, key: &[u8], name: &[u8]) -> bool {
    d.get(key).and_then(Value::name) == Some(name)
}
fn uint(s: &[u8]) -> Result<usize> {
    if s.is_empty() || !s.iter().all(u8::is_ascii_digit) { return Err(bad("invalid PDF unsigned integer")); }
    std::str::from_utf8(s).map_err(|_| bad("invalid PDF integer"))?
        .parse().map_err(|_| bad("PDF integer overflow"))
}
fn ws(c: u8) -> bool { matches!(c, 0 | 9 | 10 | 12 | 13 | 32) }
fn delimiter(c: u8) -> bool { ws(c) || b"()<>[]{}/%".contains(&c) }
fn hex(c: u8) -> Result<u8> {
    match c {
        b'0'..=b'9' => Ok(c-b'0'), b'a'..=b'f' => Ok(c-b'a'+10),
        b'A'..=b'F' => Ok(c-b'A'+10), _ => Err(bad("invalid PDF hexadecimal digit")),
    }
}

struct Parser<'a> { data: &'a [u8], pos: usize }
impl<'a> Parser<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self { Self { data, pos } }
    fn peek(&self) -> Option<u8> { self.data.get(self.pos).copied() }
    fn starts(&self, s: &[u8]) -> bool { self.data.get(self.pos..).is_some_and(|v| v.starts_with(s)) }
    fn skip(&mut self) {
        loop {
            while self.peek().is_some_and(ws) { self.pos += 1; }
            if self.peek() != Some(b'%') { break; }
            while self.peek().is_some_and(|c| c != b'\r' && c != b'\n') { self.pos += 1; }
        }
    }
    fn word(&mut self) -> Result<&'a [u8]> {
        self.skip();
        let start = self.pos;
        while self.peek().is_some_and(|c| !delimiter(c)) { self.pos += 1; }
        if self.pos == start { return Err(bad("expected PDF token")); }
        Ok(&self.data[start..self.pos])
    }
    fn expect(&mut self, s: &[u8]) -> Result<()> {
        if self.word()? != s { return Err(bad(format!("expected PDF token {}", String::from_utf8_lossy(s)))); }
        Ok(())
    }
    fn name(&mut self) -> Result<Vec<u8>> {
        if self.peek() != Some(b'/') { return Err(bad("expected PDF name")); }
        self.pos += 1;
        let mut name = Vec::new();
        while let Some(c) = self.peek().filter(|c| !delimiter(*c)) {
            self.pos += 1;
            if c == b'#' {
                let pair = self.data.get(self.pos..self.pos+2).ok_or_else(|| bad("truncated PDF name escape"))?;
                name.push(hex(pair[0])? * 16 + hex(pair[1])?);
                self.pos += 2;
            } else { name.push(c); }
        }
        Ok(name)
    }
    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > 64 { return Err(bad("PDF nesting limit exceeded")); }
        self.skip();
        let start = self.pos;
        match self.peek().ok_or_else(|| bad("truncated PDF value"))? {
            b'/' => Ok(Value::Name(self.name()?)),
            b'[' => {
                self.pos += 1;
                let mut a = Vec::new();
                loop {
                    self.skip();
                    if self.peek() == Some(b']') { self.pos += 1; break; }
                    a.push(self.value(depth+1)?);
                }
                Ok(Value::Array(a))
            }
            b'<' if self.starts(b"<<") => {
                self.pos += 2;
                let mut d = Dict::new();
                loop {
                    self.skip();
                    if self.starts(b">>") { self.pos += 2; break; }
                    let key = self.name()?;
                    let value = self.value(depth+1)?;
                    if d.insert(key, value).is_some() { return Err(bad("duplicate PDF dictionary key")); }
                }
                Ok(Value::Dict(d))
            }
            b'<' => {
                self.pos += 1;
                loop {
                    let c = self.peek().ok_or_else(|| bad("unterminated PDF hex string"))?;
                    self.pos += 1;
                    if c == b'>' { break; }
                    if !ws(c) { hex(c)?; }
                }
                Ok(Value::Raw(self.data[start..self.pos].to_vec()))
            }
            b'(' => {
                self.pos += 1;
                let mut balance = 1usize;
                while balance != 0 {
                    let c = self.peek().ok_or_else(|| bad("unterminated PDF literal string"))?;
                    self.pos += 1;
                    match c {
                        b'\\' => {
                            if self.peek().is_none() { return Err(bad("truncated PDF string escape")); }
                            self.pos += 1;
                        }
                        b'(' => { balance += 1; if balance > 64 { return Err(bad("PDF string nesting limit exceeded")); } }
                        b')' => balance -= 1,
                        _ => {}
                    }
                }
                Ok(Value::Raw(self.data[start..self.pos].to_vec()))
            }
            _ => {
                let first = self.word()?;
                let after = self.pos;
                // Look ahead for an indirect object reference; restore the
                // cursor if these are separate numeric operands instead.
                if let Ok(n) = uint(first) {
                    if let Ok(second) = self.word() {
                        if let Ok(g) = uint(second) {
                            if self.word().ok() == Some(b"R".as_slice()) {
                                let id = (u32::try_from(n).map_err(|_| bad("object number overflow"))?,
                                    u16::try_from(g).map_err(|_| bad("generation overflow"))?);
                                return Ok(Value::Ref(id));
                            }
                        }
                    }
                    self.pos = after;
                }
                Ok(Value::Raw(first.to_vec()))
            }
        }
    }
}
fn emit_name(out: &mut Vec<u8>, name: &[u8]) {
    out.push(b'/');
    for &c in name {
        if delimiter(c) || c == b'#' || !(33..=126).contains(&c) {
            write!(out, "#{c:02X}").expect("writing Vec cannot fail");
        } else { out.push(c); }
    }
}
fn emit(out: &mut Vec<u8>, v: &Value) {
    match v {
        Value::Name(n) => emit_name(out, n),
        Value::Raw(s) => out.extend(s),
        Value::Ref((n,g)) => write!(out, "{n} {g} R").expect("writing Vec cannot fail"),
        Value::Array(a) => {
            out.push(b'[');
            for item in a { emit(out, item); out.push(b' '); }
            out.push(b']');
        }
        Value::Dict(d) => {
            out.extend(b"<<");
            for (key, val) in d { out.push(b' '); emit_name(out, key); out.push(b' '); emit(out, val); }
            out.extend(b" >>");
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Indirect {
    pub value: Value,
    pub stream: Option<Vec<u8>>,
}
pub(crate) struct Pdf {
    pub objects: BTreeMap<Id, Indirect>,
    pub trailer: Dict,
    header: Vec<u8>,
}
fn object_header<'a>(data: &'a [u8], at: usize, id: Id) -> Result<Parser<'a>> {
    let mut p = Parser::new(data, at);
    if uint(p.word()?)? != id.0 as usize || uint(p.word()?)? != id.1 as usize {
        return Err(bad("PDF xref points to wrong object"));
    }
    p.expect(b"obj")?;
    Ok(p)
}
impl Pdf {
    pub(crate) fn parse(data: &[u8]) -> Result<Self> {
        if !data.starts_with(b"%PDF-") { return Err(bad("missing PDF header")); }
        let header_end = data.iter().position(|c| *c == b'\n' || *c == b'\r').ok_or_else(|| bad("missing PDF header line"))?;
        if header_end > 16 { return Err(bad("invalid PDF header")); }
        let end = data.windows(9).rposition(|v| v == b"startxref").ok_or_else(|| bad("missing PDF startxref"))?;
        let mut last = Parser::new(data, end);
        last.expect(b"startxref")?;
        let at = uint(last.word()?)?;
        if at >= end { return Err(bad("invalid PDF xref offset")); }
        let mut p = Parser::new(data, at);
        p.expect(b"xref").map_err(|_| bad("alias mode requires a classic PDF xref table (no object streams)"))?;
        let mut offsets = BTreeMap::new();
        let mut ids = BTreeSet::new();
        loop {
            let token = p.word()?;
            if token == b"trailer" { break; }
            let start = uint(token)?;
            let count = uint(p.word()?)?;
            if start.checked_add(count).is_none_or(|n| n > 1_000_000) {
                return Err(bad("PDF object limit exceeded"));
            }
            for n in start..start+count {
                let offset = uint(p.word()?)?;
                let generation = u16::try_from(uint(p.word()?)?).map_err(|_| bad("PDF generation overflow"))?;
                match p.word()? {
                    b"n" => {
                        if n == 0 || offset >= at || !ids.insert(n) { return Err(bad("invalid or duplicate PDF xref entry")); }
                        offsets.insert((n as u32, generation), offset);
                    }
                    b"f" => {}
                    _ => return Err(bad("invalid PDF xref entry")),
                }
            }
        }
        let trailer = p.value(0)?.dict()?.clone();
        if [b"Prev".as_slice(), b"XRefStm", b"Encrypt"].iter().any(|k| trailer.contains_key(*k)) {
            return Err(bad("incremental, hybrid or encrypted PDFs are unsupported in alias mode"));
        }
        let size = get(&trailer,b"Size")?.number()?;
        if size > 1_000_000 || offsets.keys().any(|id| id.0 as usize >= size) {
            return Err(bad("invalid PDF trailer size"));
        }
        let mut objects = BTreeMap::new();
        for (&id, &offset) in &offsets {
            let mut q = object_header(data, offset, id)?;
            let value = q.value(0)?;
            q.skip();
            let stream = if q.starts(b"stream") {
                q.expect(b"stream")?;
                match q.peek() {
                    Some(b'\r') => { q.pos += 1; if q.peek() == Some(b'\n') { q.pos += 1; } }
                    Some(b'\n') => q.pos += 1,
                    _ => return Err(bad("missing PDF stream line ending")),
                }
                let len = match get(value.dict()?, b"Length")? {
                    Value::Ref(length_id) => {
                        let offset = *offsets.get(length_id).ok_or_else(|| bad("missing indirect PDF stream length"))?;
                        let mut len_parser = object_header(data, offset, *length_id)?;
                        let length = len_parser.value(0)?.number()?;
                        len_parser.expect(b"endobj")?;
                        length
                    }
                    direct => direct.number()?,
                };
                let stop = q.pos.checked_add(len).ok_or_else(|| bad("PDF stream length overflow"))?;
                if stop > at { return Err(bad("truncated PDF stream")); }
                let bytes = data[q.pos..stop].to_vec();
                q.pos = stop;
                q.expect(b"endstream")?;
                Some(bytes)
            } else { None };
            q.expect(b"endobj")?;
            if q.pos > at { return Err(bad("PDF object crosses xref")); }
            objects.insert(id, Indirect { value, stream });
        }
        let root = get(&trailer, b"Root")?.reference()?;
        if !objects.contains_key(&root) { return Err(bad("missing PDF catalog")); }
        Ok(Self { objects, trailer, header: data[..header_end].to_vec() })
    }
    pub(crate) fn object(&self, id: Id) -> Result<&Indirect> {
        self.objects.get(&id).ok_or_else(|| bad(format!("missing PDF object {:?}", id)))
    }
    pub(crate) fn resolve<'a>(&'a self, v: &'a Value) -> Result<&'a Value> {
        let mut value = v;
        for _ in 0..64 {
            match value { Value::Ref(id) => value = &self.object(*id)?.value, _ => return Ok(value) }
        }
        Err(bad("PDF reference chain limit exceeded"))
    }
    pub(crate) fn plain_stream(&self, id: Id) -> Result<&[u8]> {
        let obj = self.object(id)?;
        let d = obj.value.dict()?;
        if d.contains_key(b"Filter".as_slice()) || d.contains_key(b"F".as_slice()) {
            return Err(bad("compressed or external content stream in alias mode; keep LuaLaTeX PDF compression disabled"));
        }
        obj.stream.as_deref().ok_or_else(|| bad("expected PDF stream"))
    }
    pub(crate) fn replace_stream(&mut self, id: Id, bytes: Vec<u8>) -> Result<()> {
        let obj = self.objects.get_mut(&id).ok_or_else(|| bad("missing PDF stream"))?;
        let d = obj.value.dict_mut()?;
        d.remove(b"Filter".as_slice());
        d.remove(b"DecodeParms".as_slice());
        d.insert(b"Length".to_vec(), Value::integer(bytes.len()));
        if d.contains_key(b"Length1".as_slice()) {
            d.insert(b"Length1".to_vec(), Value::integer(bytes.len()));
        }
        obj.stream = Some(bytes);
        Ok(())
    }
    pub(crate) fn prune(&mut self) -> Result<()> {
        fn refs(v: &Value, pending: &mut Vec<Id>) {
            match v {
                Value::Ref(id) => pending.push(*id),
                Value::Dict(d) => for v in d.values() { refs(v, pending); },
                Value::Array(a) => for v in a { refs(v, pending); },
                _ => {}
            }
        }
        let mut reachable = BTreeSet::new();
        let mut pending = Vec::new();
        for v in self.trailer.values() { refs(v, &mut pending); }
        while let Some(id) = pending.pop() {
            if reachable.insert(id) { refs(&self.object(id)?.value, &mut pending); }
        }
        self.objects.retain(|id, _| reachable.contains(id));
        Ok(())
    }
    pub(crate) fn serialize(&self) -> Result<Vec<u8>> {
        let mut out = self.header.clone();
        out.extend(b"\n%\xE2\xE3\xCF\xD3\n");
        let max = self.objects.keys().map(|id| id.0).max().ok_or_else(|| bad("empty PDF"))? as usize;
        let mut offsets = BTreeMap::new();
        for (&(n,g), obj) in &self.objects {
            offsets.insert(n as usize, (out.len(),g));
            writeln!(out, "{n} {g} obj")?;
            emit(&mut out, &obj.value);
            if let Some(data) = &obj.stream {
                out.extend(b"\nstream\n");
                out.extend(data);
                out.extend(b"\nendstream");
            }
            out.extend(b"\nendobj\n");
        }
        let xref = out.len();
        if xref > 9_999_999_999u64 as usize { return Err(bad("PDF classic xref offset limit exceeded")); }
        writeln!(out, "xref\n0 {}", max+1)?;
        let free: Vec<_> = (1..=max).filter(|n| !offsets.contains_key(n)).collect();
        writeln!(out, "{:010} 65535 f ", free.first().copied().unwrap_or(0))?;
        let mut next_free = free.iter().copied().skip(1).chain(std::iter::once(0));
        for n in 1..=max {
            if let Some((offset,g)) = offsets.get(&n) { writeln!(out, "{offset:010} {g:05} n ")?; }
            else { writeln!(out, "{:010} 00000 f ", next_free.next().unwrap_or(0))?; }
        }
        let mut trailer = self.trailer.clone();
        trailer.insert(b"Size".to_vec(), Value::integer(max+1));
        out.extend(b"trailer\n");
        emit(&mut out, &Value::Dict(trailer));
        writeln!(out, "\nstartxref\n{xref}\n%%EOF")?;
        Ok(out)
    }
}

pub(crate) fn strip_properties(v: &mut Value) {
    match v {
        Value::Dict(d) => {
            for key in [b"ActualText".as_slice(), b"Alt", b"E", b"Metadata", b"PieceInfo"] { d.remove(key); }
            for v in d.values_mut() { strip_properties(v); }
        }
        Value::Array(a) => for v in a { strip_properties(v); },
        _ => {}
    }
}

/// Preserve content bytes except inline dictionaries carrying alternate text.
/// Images emitted by LuaLaTeX are XObjects; inline image syntax is rejected
/// rather than guessing where arbitrary binary inline image data ends.
pub(crate) fn strip_content(data: &[u8]) -> Result<Vec<u8>> {
    let mut p = Parser::new(data, 0);
    let mut out = Vec::new();
    let mut copied = 0;
    loop {
        p.skip();
        if p.pos == data.len() { break; }
        let start = p.pos;
        let mut v = p.value(0)?;
        if matches!(&v, Value::Raw(s) if s == b"BI") {
            return Err(bad("inline images unsupported in alias-mode PDF content"));
        }
        if matches!(v, Value::Dict(_)) {
            let before = v.clone();
            strip_properties(&mut v);
            if v != before {
                out.extend(&data[copied..start]);
                emit(&mut out, &v);
                copied = p.pos;
            }
        }
    }
    out.extend(&data[copied..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn content_scanner_preserves_literal_and_hex_strings() {
        let data = br#"/Span << /Actual#54ext (secret) /MCID 3 /Alt (hidden) >> BDC BT (escaped \(text\) /Alt) Tj <4142> Tj ET EMC"#;
        let out = strip_content(data).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("secret"));
        assert!(!text.contains("hidden"));
        assert!(text.contains(r"(escaped \(text\) /Alt) Tj <4142> Tj"));
        assert!(text.contains("/MCID 3"));
        assert!(strip_content(b"BI /W 1 ID x EI").is_err());
    }
    #[test]
    fn roundtrip_binary_stream_and_pruning() {
        let id = (1,0);
        let mut pdf = Pdf { objects: BTreeMap::new(), trailer: Dict::new(), header: b"%PDF-1.7".to_vec() };
        let data = b"\x00\nendstream\nendobj\n\xFF".to_vec();
        let mut dict = Dict::new();
        dict.insert(b"Length".to_vec(), Value::integer(data.len()));
        pdf.objects.insert(id, Indirect { value: Value::Dict(dict), stream: Some(data.clone()) });
        pdf.objects.insert((3,0), Indirect { value: Value::Raw(b"(orphan)".to_vec()), stream: None });
        pdf.trailer.insert(b"Root".to_vec(), Value::Ref(id));
        pdf.prune().unwrap();
        let bytes = pdf.serialize().unwrap();
        let parsed = Pdf::parse(&bytes).unwrap();
        assert_eq!(parsed.plain_stream(id).unwrap(), data);
        assert!(!parsed.objects.contains_key(&(3,0)));
        assert!(Pdf::parse(b"%PDF-1.7\nnot a pdf").is_err());
    }
}
