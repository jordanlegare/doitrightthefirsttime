//! Minimal PDF 1.7 writer for the cipher's generated TrueType fonts.
//! No plaintext ToUnicode map, no external rendering dependencies.
use std::{collections::BTreeMap, fmt::Write as _, io::{self, Write as _}};
use crate::{CipherFont, Style};

fn bad(msg: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, msg) }
fn u16at(b: &[u8], p: usize) -> io::Result<u16> {
    Ok(u16::from_be_bytes(b.get(p..p+2).ok_or_else(||bad("Truncated TTF"))?.try_into().unwrap()))
}
fn i16at(b: &[u8], p: usize) -> io::Result<i16> { Ok(u16at(b,p)? as i16) }
fn u32at(b: &[u8], p: usize) -> io::Result<u32> {
    Ok(u32::from_be_bytes(b.get(p..p+4).ok_or_else(||bad("Truncated TTF"))?.try_into().unwrap()))
}
fn table<'a>(b: &'a [u8], tag: &[u8;4]) -> io::Result<&'a [u8]> {
    if u32at(b,0)? != 0x10000 { return Err(bad("Expected a TrueType font")); }
    for i in 0..u16at(b,4)? as usize {
        let p=12+i*16;
        if b.get(p..p+4)==Some(tag.as_slice()) {
            let start=u32at(b,p+8)? as usize; let n=u32at(b,p+12)? as usize;
            return b.get(start..start.checked_add(n).ok_or_else(||bad("Invalid TTF table size"))?).ok_or_else(||bad("Truncated TTF table"));
        }
    }
    Err(bad("Required TTF table missing"))
}
struct Metrics { cmap: BTreeMap<char,u16>, widths: Vec<f64>, bbox:[f64;4], ascent:f64, descent:f64 }
impl Metrics {
    fn parse(b:&[u8])->io::Result<Self>{
        let head=table(b,b"head")?; let hhea=table(b,b"hhea")?;
        let hmtx=table(b,b"hmtx")?; let maxp=table(b,b"maxp")?;
        let units=u16at(head,18)? as f64; let n=u16at(maxp,4)? as usize;
        let m=u16at(hhea,34)? as usize;
        if units==0. || m==0 || m>n { return Err(bad("Invalid TTF metrics")); }
        let scale=1000./units;
        let widths=(0..n).map(|i|Ok(u16at(hmtx,i.min(m-1)*4)? as f64*scale)).collect::<io::Result<Vec<_>>>()?;
        let bbox=[36,38,40,42].map(|p|i16at(head,p).map(|v|v as f64*scale));
        let [a,bx,c,d]=bbox;
        let cmap=table(b,b"cmap")?;
        let mut map=BTreeMap::new(); let mut found=false;
        for i in 0..u16at(cmap,2)? as usize {
            let offset=u32at(cmap,4+i*8+4)? as usize;
            let sub=cmap.get(offset..).ok_or_else(||bad("Invalid cmap offset"))?;
            if u16at(sub,0)?!=12 {continue;}
            let len=u32at(sub,4)? as usize;
            let sub=sub.get(..len).ok_or_else(||bad("Truncated cmap"))?;
            let groups=u32at(sub,12)? as usize;
            if groups>sub.len().saturating_sub(16)/12 {return Err(bad("Invalid cmap groups"));}
            for j in 0..groups {
                let p=16+j*12; let lo=u32at(sub,p)?; let hi=u32at(sub,p+4)?; let gid=u32at(sub,p+8)?;
                if hi<lo || hi>0x10ffff || hi-lo>=n as u32 || gid.checked_add(hi-lo).map_or(true,|x|x>=n as u32) {return Err(bad("Invalid cmap range"));}
                for cp in lo..=hi {if let Some(ch)=char::from_u32(cp){map.insert(ch,(gid+cp-lo) as u16);}}
            }
            found=true; break;
        }
        if !found {return Err(bad("Generated font has no format-12 cmap"));}
        Ok(Self{cmap:map,widths,bbox:[a?,bx?,c?,d?],ascent:i16at(hhea,4)? as f64*scale,descent:i16at(hhea,6)? as f64*scale})
    }
}
fn stream(dict:&str, bytes:&[u8])->Vec<u8>{
    let mut result=format!("<< /Length {} {} >>\nstream\n",bytes.len(),dict).into_bytes();
    result.extend_from_slice(bytes); result.extend_from_slice(b"\nendstream"); result
}
struct Pdf { objects:Vec<Vec<u8>> }
impl Pdf {
    fn new()->Self{Self{objects:vec![]}}
    fn add(&mut self,b:impl Into<Vec<u8>>)->usize{self.objects.push(b.into());self.objects.len()}
    fn set(&mut self,id:usize,b:impl Into<Vec<u8>>){self.objects[id-1]=b.into();}
    fn finish(self,root:usize)->io::Result<Vec<u8>>{
        let mut out=b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec(); let mut offsets=vec![];
        for (i,obj) in self.objects.iter().enumerate(){offsets.push(out.len());writeln!(out,"{} 0 obj",i+1)?;out.extend_from_slice(obj);out.extend_from_slice(b"\nendobj\n");}
        let xref=out.len(); writeln!(out,"xref\n0 {}\n0000000000 65535 f ",offsets.len()+1)?;
        for offset in &offsets{writeln!(out,"{offset:010} 00000 n ")?;}
        writeln!(out,"trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF",offsets.len()+1)?; Ok(out)
    }
}
// PDF character codes are glyph IDs (Identity-H). Extraction maps to the
// encoded PUA characters, never the original character aliases.
fn to_unicode(m:&Metrics)->String{
    let mut inverse=BTreeMap::new();
    for (&c,&gid) in &m.cmap {if c==' ' || (0xe000..=0xf8ff).contains(&(c as u32)){inverse.insert(gid,c);}}
    let entries:Vec<_>=inverse.into_iter().collect();
    let mut s=String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /CipherUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    for chunk in entries.chunks(100){writeln!(s,"{} beginbfchar",chunk.len()).unwrap();for (gid,ch) in chunk{writeln!(s,"<{gid:04X}> <{:04X}>",*ch as u32).unwrap();}s.push_str("endbfchar\n");}
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");s
}
const WIDTH:f64=595.28; const HEIGHT:f64=841.89; const MARGIN:f64=48.; const SIZE:f64=12.; const LEADING:f64=17.;
fn layout(encoded:&str,m:&Metrics)->io::Result<Vec<Vec<Vec<u16>>>>{
    let mut lines=Vec::new(); let mut line=Vec::new(); let mut width=0.;
    // Normalize ordinary text line endings; expand tabs to four spaces.
    let text=encoded.replace("\r\n","\n").replace('\r',"\n").replace('\t',"    ");
    for ch in text.chars(){
        if ch=='\n'{lines.push(std::mem::take(&mut line));width=0.;continue;}
        let ch=if ch=='\u{a0}'{' '}else{ch};
        if ch!=' ' && !(0xe000..=0xf8ff).contains(&(ch as u32)){return Err(bad("PDF supports encoded Latin text, spaces, tabs and line breaks only"));}
        let gid=*m.cmap.get(&ch).ok_or_else(||bad("Encoded character missing from font"))?;
        let advance=m.widths[gid as usize]*SIZE/1000.;
        if width+advance>WIDTH-2.*MARGIN && !line.is_empty(){
            // Prefer wrapping at the most recent space, or hard-wrap long words.
            let space=m.cmap.get(&' ').copied();
            if let Some(split)=line.iter().rposition(|&g|Some(g)==space){
                let tail=line.split_off(split+1); lines.push(std::mem::replace(&mut line,tail));
                width=line.iter().map(|&g|m.widths[g as usize]*SIZE/1000.).sum();
            }
            if width+advance>WIDTH-2.*MARGIN {lines.push(std::mem::take(&mut line));width=0.;}
        }
        line.push(gid);width+=advance;
    }
    lines.push(line);
    let count=((HEIGHT-2.*MARGIN-SIZE)/LEADING).floor() as usize+1;
    Ok(lines.chunks(count).map(|c|c.to_vec()).collect())
}
/// Embed the exact TTF and render previously encoded, non-perturbed text.
/// Uses A4, 12pt, word wrapping and automatic pagination.
pub fn render(font:&CipherFont,encoded:&str)->io::Result<Vec<u8>>{
    let m=Metrics::parse(&font.ttf)?; let pages=layout(encoded,&m)?;
    let mut p=Pdf::new(); let root=p.add(Vec::new()); let tree=p.add(Vec::new());
    let fontfile=p.add(stream(&format!("/Length1 {}",font.ttf.len()),&font.ttf));
    let name=&font.family; let [x1,y1,x2,y2]=m.bbox;
    let italic=if font.style==Style::Italic{-12}else{0}; let flags=if italic!=0{68}else{4};
    let descriptor=p.add(format!("<< /Type /FontDescriptor /FontName /{name} /Flags {flags} /FontBBox [{x1:.3} {y1:.3} {x2:.3} {y2:.3}] /ItalicAngle {italic} /Ascent {:.3} /Descent {:.3} /CapHeight {:.3} /StemV 80 /FontFile2 {fontfile} 0 R >>",m.ascent,m.descent,m.ascent));
    let widths=m.widths.iter().map(|v|format!("{v:.4}")).collect::<Vec<_>>().join(" ");
    let cid=p.add(format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /CIDToGIDMap /Identity /DW 1000 /W [0 [{widths}]] >>"));
    let unicode=p.add(stream("",to_unicode(&m).as_bytes()));
    let font_id=p.add(format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {unicode} 0 R >>"));
    let mut kids=Vec::new();
    for page in pages {
        let mut contents=format!("BT\n/F1 {SIZE} Tf\n");
        for (i,line) in page.iter().enumerate(){
            let y=HEIGHT-MARGIN-SIZE-i as f64*LEADING;
            write!(contents,"1 0 0 1 {MARGIN} {y:.3} Tm\n<").unwrap();
            for gid in line{write!(contents,"{gid:04X}").unwrap();}contents.push_str("> Tj\n");
        }
        contents.push_str("ET\n");let content=p.add(stream("",contents.as_bytes()));
        let page_id=p.add(format!("<< /Type /Page /Parent {tree} 0 R /MediaBox [0 0 {WIDTH} {HEIGHT}] /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {content} 0 R >>"));
        kids.push(format!("{page_id} 0 R"));
    }
    p.set(tree,format!("<< /Type /Pages /Count {} /Kids [{}] >>",kids.len(),kids.join(" ")));
    p.set(root,format!("<< /Type /Catalog /Pages {tree} 0 R >>"));p.finish(root)
}

#[cfg(test)] mod tests{
    use super::*;
    #[test] fn embeds_exact_font_and_encodes(){
        let f=CipherFont::from_code("0123-4567-89AB-CDEF-GHJK-MNPQ",Style::Regular).unwrap();
        let e=f.encode("Bonjour Québec!\nSecond line.",false,false).unwrap();
        let pdf=render(&f,&e.text).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.7"));assert!(pdf.windows(f.ttf.len()).any(|w|w==f.ttf.as_slice()));
        assert!(!pdf.windows(7).any(|w|w==b"Bonjour"));
        assert!(render(&f,"plaintext").is_err());
    }
    #[test] fn wraps_and_paginates(){
        let f=CipherFont::from_code("0123-4567-89AB-CDEF-GHJK-MNPQ",Style::Sans).unwrap();
        let e=f.encode(&"A long line of text. ".repeat(600),false,false).unwrap();
        let m=Metrics::parse(&f.ttf).unwrap();let pages=layout(&e.text,&m).unwrap();
        assert!(pages.len()>1);assert_eq!(pages.iter().flatten().map(Vec::len).sum::<usize>(),e.text.chars().count());
        for line in pages.iter().flatten(){assert!(line.iter().map(|&g|m.widths[g as usize]*SIZE/1000.).sum::<f64>()<=WIDTH-2.*MARGIN+0.001);}
    }
}
