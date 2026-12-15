use std::collections::BTreeMap;
use crate::Random;
type Tables = BTreeMap<[u8;4], Vec<u8>>;
fn u16at(b:&[u8], p:usize)->u16 {u16::from_be_bytes(b[p..p+2].try_into().unwrap())}
fn i16at(b:&[u8], p:usize)->i16 {u16at(b,p) as i16}
fn u32at(b:&[u8], p:usize)->u32 {u32::from_be_bytes(b[p..p+4].try_into().unwrap())}
fn w16(b:&mut [u8],p:usize,v:i32){b[p..p+2].copy_from_slice(&(v as u16).to_be_bytes());}
fn w32(b:&mut [u8],p:usize,v:u32){b[p..p+4].copy_from_slice(&v.to_be_bytes());}
#[derive(Clone,Copy)]
struct Point {x:f64,y:f64,on:bool}
type Contours=Vec<Vec<Point>>;
struct Glyph {advance:u16,contours:Contours}
struct Template {tables:Tables,glyphs:Vec<Glyph>}
fn decode(b:&[u8])->Contours {
    if b.is_empty(){return vec![]}
    let n=i16at(b,0); assert!(n>=0,"composite glyph in template"); let n=n as usize;
    let ends:Vec<usize>=(0..n).map(|i|u16at(b,10+i*2) as usize).collect();
    let count=ends.last().map_or(0,|x|x+1); let mut p=10+n*2; p+=2+u16at(b,p) as usize;
    let mut flags=Vec::with_capacity(count);
    while flags.len()<count {let f=b[p];p+=1; flags.push(f);if f&8!=0{let repeat=b[p] as usize;p+=1; flags.extend(std::iter::repeat(f).take(repeat));}}
    assert_eq!(flags.len(),count);
    let mut coords=|short:u8,same:u8| {let mut v=0i32;flags.iter().map(|&f|{if f&short!=0 {let d=b[p] as i32;p+=1;v+=if f&same!=0{d}else{-d};}else if f&same==0{v+=i16at(b,p) as i32;p+=2;}v as f64}).collect::<Vec<_>>()};
    let xs=coords(2,16);let ys=coords(4,32);let mut start=0;
    ends.into_iter().map(|end|{let c=(start..=end).map(|i|Point{x:xs[i],y:ys[i],on:flags[i]&1!=0}).collect();start=end+1;c}).collect()
}
fn parse(b:&[u8])->Template {
    assert_eq!(u32at(b,0),65536); let mut tables=Tables::new();
    for i in 0..u16at(b,4) as usize {let p=12+i*16;let tag=b[p..p+4].try_into().unwrap();let o=u32at(b,p+8) as usize;let n=u32at(b,p+12) as usize;tables.insert(tag,b[o..o+n].to_vec());}
    for tag in [b"OS/2",b"cmap",b"glyf",b"head",b"hhea",b"hmtx",b"loca",b"maxp",b"name",b"post"]{assert!(tables.contains_key(tag));}
    let n=u16at(&tables[b"maxp"],4) as usize; let m=u16at(&tables[b"hhea"],34) as usize;let long=i16at(&tables[b"head"],50)==1;
    let off=|i:usize| if long{u32at(&tables[b"loca"],i*4) as usize}else{u16at(&tables[b"loca"],i*2) as usize*2};
    let glyphs=(0..n).map(|i|Glyph{advance:u16at(&tables[b"hmtx"],i.min(m-1)*4),contours:decode(&tables[b"glyf"][off(i)..off(i+1)])}).collect();
    Template{tables,glyphs}
}
fn mid(a:Point,b:Point,on:bool)->Point{Point{x:(a.x+b.x)/2.,y:(a.y+b.y)/2.,on}}
fn vary(c:&[Point],r:&mut impl Random)->Vec<Point>{
    if c.is_empty(){return vec![]}
    let mut ring=Vec::new();for (i,&p) in c.iter().enumerate(){let q=c[(i+1)%c.len()];ring.push(p);if !p.on&&!q.on{ring.push(mid(p,q,true));}}
    let Some(first)=ring.iter().position(|p|p.on) else{return ring};ring.rotate_left(first);
    let mut out=Vec::new();let mut i=0;while i<ring.len(){let p=ring[i];let q=ring[(i+1)%ring.len()];out.push(p);if q.on{if r.below(100)<35{out.push(mid(p,q,true));}i+=1;}else{let t=ring[(i+2)%ring.len()];if r.below(100)<35{let a=mid(p,q,false);let b=mid(q,t,false);out.extend([a,mid(a,b,true),b]);}else{out.push(q);}i+=2;}}
    for p in &mut out {p.x=(p.x+0.5).floor()+r.below(5) as f64-2.;p.y=(p.y+0.5).floor()+r.below(5) as f64-2.;}
    let on:Vec<_>=out.iter().enumerate().filter_map(|(i,p)|p.on.then_some(i)).collect();out.rotate_left(on[r.below(on.len() as u32) as usize]);out
}
fn shuffle<T>(v:&mut[T],r:&mut impl Random){for i in (1..v.len()).rev(){v.swap(i,r.below((i+1) as u32) as usize);}}
struct Enc {bytes:Vec<u8>,bounds:[i32;4],points:usize,contours:usize}
fn encode(c:&Contours)->Enc{
    let points:Vec<_>=c.iter().flatten().collect();if points.is_empty(){return Enc{bytes:vec![],bounds:[0;4],points:0,contours:0}}
    let mut bounds=[i32::MAX,i32::MAX,i32::MIN,i32::MIN];let mut flags=Vec::new();let mut xb=Vec::new();let mut yb=Vec::new();let(mut x,mut y)=(0,0);
    fn delta(d:i32,short:u8,same:u8,out:&mut Vec<u8>)->u8 {if d==0{same}else if d.abs()<256{out.push(d.unsigned_abs() as u8);short|if d>0{same}else{0}}else{out.extend_from_slice(&(d as i16).to_be_bytes());0}}
    for p in &points{let (nx,ny)=(p.x as i32,p.y as i32);bounds[0]=bounds[0].min(nx);bounds[1]=bounds[1].min(ny);bounds[2]=bounds[2].max(nx);bounds[3]=bounds[3].max(ny);flags.push(u8::from(p.on)|delta(nx-x,2,16,&mut xb)|delta(ny-y,4,32,&mut yb));x=nx;y=ny;}
    let mut packed=Vec::new();let mut i=0;while i<flags.len(){let mut run=1;while i+run<flags.len()&&flags[i+run]==flags[i]&&run<256{run+=1}if run>1{packed.extend([flags[i]|8,(run-1) as u8]);}else{packed.push(flags[i]);}i+=run;}
    let mut bytes=vec![0;12+2*c.len()];w16(&mut bytes,0,c.len() as i32);for (i,&v) in bounds.iter().enumerate(){w16(&mut bytes,2+i*2,v);}let mut end=0;for(i,contour)in c.iter().enumerate(){end+=contour.len();w16(&mut bytes,10+i*2,end as i32-1);}
    bytes.extend(packed);bytes.extend(xb);bytes.extend(yb);bytes.resize((bytes.len()+3)&!3,0);Enc{bytes,bounds,points:points.len(),contours:c.len()}
}
fn cmap(pairs:&[(u32,u32)])->Vec<u8>{
    let mut runs:Vec<(u32,u32,u32)>=vec![];for &(cp,g) in pairs{if let Some(last)=runs.last_mut(){if cp==last.1+1&&g==last.2+cp-last.0{last.1=cp;continue;}}runs.push((cp,cp,g));}
    let seg:Vec<_>=runs.iter().copied().filter(|r|r.1<65535).chain(std::iter::once((65535,65535,0))).collect();let n=seg.len();let l4=16+8*n;let l12=16+12*runs.len();let f4=20;let f12=f4+l4;let mut b=vec![0;f12+l12];let pow=n.next_power_of_two()>>(if n.is_power_of_two(){0}else{1});let sr=pow*2;
    w16(&mut b,2,2);w16(&mut b,4,3);w16(&mut b,6,1);w32(&mut b,8,f4 as u32);w16(&mut b,12,3);w16(&mut b,14,10);w32(&mut b,16,f12 as u32);w16(&mut b,f4,4);w16(&mut b,f4+2,l4 as i32);w16(&mut b,f4+6,(n*2) as i32);w16(&mut b,f4+8,sr as i32);w16(&mut b,f4+10,pow.trailing_zeros() as i32);w16(&mut b,f4+12,(n*2-sr) as i32);
    for(i,&(s,e,g))in seg.iter().enumerate(){w16(&mut b,f4+14+i*2,e as i32);w16(&mut b,f4+16+n*2+i*2,s as i32);w16(&mut b,f4+16+n*4+i*2,if s==65535{1}else{g as i32-s as i32});}
    w16(&mut b,f12,12);w32(&mut b,f12+4,l12 as u32);w32(&mut b,f12+12,runs.len() as u32);for(i,&(s,e,g))in runs.iter().enumerate(){w32(&mut b,f12+16+i*12,s);w32(&mut b,f12+20+i*12,e);w32(&mut b,f12+24+i*12,g);}b
}
fn checksum(b:&[u8])->u32{b.chunks(4).fold(0u32,|sum,c|{let mut a=[0;4];a[..c.len()].copy_from_slice(c);sum.wrapping_add(u32::from_be_bytes(a))})}
fn sfnt(t:Tables)->Vec<u8>{let n=t.len();let pow=n.next_power_of_two()>>(if n.is_power_of_two(){0}else{1});let sr=pow*16;let mut b=vec![0;12+n*16];w32(&mut b,0,65536);w16(&mut b,4,n as i32);w16(&mut b,6,sr as i32);w16(&mut b,8,pow.trailing_zeros() as i32);w16(&mut b,10,(n*16-sr) as i32);let mut head=0;for(i,(tag,data))in t.into_iter().enumerate(){let entry=12+i*16;let at=b.len();if &tag==b"head"{head=at;}b[entry..entry+4].copy_from_slice(&tag);w32(&mut b,entry+4,checksum(&data));w32(&mut b,entry+8,at as u32);w32(&mut b,entry+12,data.len() as u32);b.extend(data);b.resize((b.len()+3)&!3,0);}let sum=0xB1B0AFBAu32.wrapping_sub(checksum(&b));w32(&mut b,head+8,sum);b}
const INVISIBLE:&[u32]=&[847,8203,8204,8205,8206,8207,8234,8235,8236,8237,8238,8288,8289,8290,8291,8292,8294,8295,8296,8297,65279];
pub(crate) fn build(bytes:&[u8],mut order:Vec<(usize,u32)>,r:&mut impl Random)->Vec<u8>{
    let Template{mut tables,glyphs}=parse(bytes);shuffle(&mut order,r);let mut enc=vec![encode(&glyphs[0].contours),encode(&glyphs[1].contours),encode(&vec![])];let mut advances=vec![glyphs[0].advance,glyphs[1].advance,0];let mut pairs=vec![(32,1),(160,1)];pairs.extend(INVISIBLE.iter().map(|&cp|(cp,2)));
    for(i,(g,cp))in order.into_iter().enumerate(){let glyph=&glyphs[g];let mut contours:Contours=glyph.contours.iter().map(|c|vary(c,r)).collect();shuffle(&mut contours,r);enc.push(encode(&contours));advances.push(glyph.advance);pairs.push((cp,(i+3) as u32));}pairs.sort_unstable();
    let mut glyf=Vec::new();let mut loca=vec![0;4*(enc.len()+1)];let mut hmtx=vec![0;4*enc.len()];for(i,g)in enc.iter().enumerate(){w32(&mut loca,i*4,glyf.len() as u32);glyf.extend_from_slice(&g.bytes);w16(&mut hmtx,i*4,advances[i] as i32);w16(&mut hmtx,i*4+2,g.bounds[0]);}w32(&mut loca,enc.len()*4,glyf.len() as u32);
    let ink:Vec<_>=enc.iter().filter(|g|g.points>0).collect();let minx=ink.iter().map(|g|g.bounds[0]).min().unwrap();let miny=ink.iter().map(|g|g.bounds[1]).min().unwrap();let maxx=ink.iter().map(|g|g.bounds[2]).max().unwrap();let maxy=ink.iter().map(|g|g.bounds[3]).max().unwrap();
    let h=tables.get_mut(b"head").unwrap();w32(h,8,0);for(i,v)in [minx,miny,maxx,maxy].into_iter().enumerate(){w16(h,36+i*2,v);}w16(h,50,1);
    let h=tables.get_mut(b"hhea").unwrap();w16(h,10,*advances.iter().max().unwrap() as i32);w16(h,12,minx);w16(h,14,enc.iter().zip(&advances).filter(|(g,_)|g.points>0).map(|(g,a)|*a as i32-g.bounds[2]).min().unwrap());w16(h,16,maxx);w16(h,34,enc.len() as i32);
    let m=tables.get_mut(b"maxp").unwrap();w16(m,4,enc.len() as i32);w16(m,6,enc.iter().map(|g|g.points).max().unwrap() as i32);w16(m,8,enc.iter().map(|g|g.contours).max().unwrap() as i32);for p in [10,12,28,30]{w16(m,p,0);}
    let o=tables.get_mut(b"OS/2").unwrap();w16(o,64,pairs[0].0 as i32);w16(o,66,pairs.last().unwrap().0.min(65535) as i32);
    for(tag,v)in [(*b"glyf",glyf),(*b"loca",loca),(*b"hmtx",hmtx),(*b"cmap",cmap(&pairs))]{tables.insert(tag,v);}sfnt(tables)
}


// LaTeX needs ordinary Unicode for line breaking, hyphenation and shaping.
// Keep the cipher's actual glyph order, outlines, metrics and PUA mappings,
// adding Unicode aliases only in a separate, typesetting-compatible font.
pub(crate) fn latex_compatible(
    bytes: &[u8], aliases: &BTreeMap<char, char>, family: &str, italic: bool,
) -> Vec<u8> {
    let mut tables = Tables::new();
    for i in 0..u16at(bytes, 4) as usize {
        let p = 12 + i * 16;
        let tag: [u8; 4] = bytes[p..p + 4].try_into().unwrap();
        let start = u32at(bytes, p + 8) as usize;
        let size = u32at(bytes, p + 12) as usize;
        tables.insert(tag, bytes[start..start + size].to_vec());
    }
    // Input is exclusively the freshly generated, trusted cipher font.
    let original = &tables[b"cmap"];
    let mut pairs = BTreeMap::new();
    for i in 0..u16at(original, 2) as usize {
        let p = u32at(original, 8 + i * 8) as usize;
        if u16at(original, p) != 12 { continue; }
        for j in 0..u32at(original, p + 12) as usize {
            let q = p + 16 + 12 * j;
            let start = u32at(original, q);
            let end = u32at(original, q + 4);
            let gid = u32at(original, q + 8);
            for cp in start..=end {
                pairs.insert(cp, gid + cp - start);
            }
        }
        break;
    }
    for (&plain, &alias) in aliases {
        let gid = pairs[&(alias as u32)];
        pairs.insert(plain as u32, gid);
    }
    // Drop optional tables that may refer to the original template glyph
    // order (GSUB, GPOS, kern, etc.). The generated outlines are unhinted.
    tables.retain(|tag, _| matches!(tag,
        b"OS/2" | b"cmap" | b"glyf" | b"head" | b"hhea" | b"hmtx" |
        b"loca" | b"maxp" | b"name" | b"post" | b"gasp"));
    let pairs: Vec<_> = pairs.into_iter().collect();
    tables.insert(*b"cmap", cmap(&pairs));
    let os2 = tables.get_mut(b"OS/2").unwrap();
    w16(os2, 64, pairs[0].0 as i32);
    w16(os2, 66, pairs.last().unwrap().0.min(65535) as i32);
    // The font's name and PostScript identity must be unique per build.
    // Retain copyright, trademark, license and other non-identity records.
    let names = latex_names(&tables[b"name"], family, italic);
    tables.insert(*b"name", names);
    let post = tables.get_mut(b"post").unwrap();
    post.resize(32, 0);
    w32(post, 0, 0x00030000); // format 3: no stale glyph-name indices
    w32(tables.get_mut(b"head").unwrap(), 8, 0);
    sfnt(tables)
}

fn latex_names(original: &[u8], family: &str, italic: bool) -> Vec<u8> {
    let start = u16at(original, 4) as usize;
    let mut records: Vec<([u16; 4], Vec<u8>)> = Vec::new();
    for i in 0..u16at(original, 2) as usize {
        let p = 6 + i * 12;
        let platform = u16at(original, p);
        let encoding = u16at(original, p + 2);
        let language = u16at(original, p + 4);
        let id = u16at(original, p + 6);
        if language >= 0x8000 || matches!(id, 1 | 2 | 3 | 4 | 6 | 16 | 17 | 18 | 20 | 21 | 22 | 25) {
            continue;
        }
        let len = u16at(original, p + 8) as usize;
        let offset = start + u16at(original, p + 10) as usize;
        records.push(([platform, encoding, language, id], original[offset..offset + len].to_vec()));
    }
    let style = if italic { "Italic" } else { "Regular" };
    let full = format!("{family} {style}");
    for (id, value) in [(1, family), (2, style), (3, family), (4, &full), (6, family), (16, family), (17, style)] {
        let encoded = value.encode_utf16().flat_map(u16::to_be_bytes).collect();
        records.push(([3, 1, 0x0409, id], encoded));
    }
    records.sort_by_key(|(key, _)| *key);
    let start = 6 + 12 * records.len();
    let mut result = vec![0; start];
    w16(&mut result, 2, records.len() as i32);
    w16(&mut result, 4, start as i32);
    for (i, (key, value)) in records.into_iter().enumerate() {
        let p = 6 + 12 * i;
        for (j, v) in key.into_iter().enumerate() {
            w16(&mut result, p + j * 2, v as i32);
        }
        let offset = result.len() - start;
        w16(&mut result, p + 8, value.len() as i32);
        w16(&mut result, p + 10, offset as i32);
        result.extend(value);
    }
    result
}

/// Remove ordinary Unicode cmap entries from a LuaTeX-embedded generated
/// TrueType subset. The input may have a different table directory, but
/// glyph IDs, metrics, outlines and font identity must remain unchanged.
pub(crate) fn latex_alias_only(
    bytes: &[u8], aliases: &BTreeMap<char, char>,
    used: &BTreeMap<u16, Vec<u16>>,
) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind};
    let bad = |message: &str| Error::new(ErrorKind::InvalidData, message.to_owned());
    if bytes.len() < 12 || u32at(bytes, 0) != 0x10000 {
        return Err(bad("Expected embedded TrueType font"));
    }
    let count = u16at(bytes, 4) as usize;
    if count == 0 || 12 + count * 16 > bytes.len() {
        return Err(bad("Invalid embedded TrueType table directory"));
    }
    let mut tables = Tables::new();
    for i in 0..count {
        let p = 12 + 16*i;
        let tag: [u8;4] = bytes[p..p+4].try_into().unwrap();
        let offset = u32at(bytes,p+8) as usize;
        let size = u32at(bytes,p+12) as usize;
        let end = offset.checked_add(size).ok_or_else(|| bad("TrueType table size overflow"))?;
        let data = bytes.get(offset..end).ok_or_else(|| bad("Truncated TrueType table"))?;
        if tables.insert(tag,data.to_vec()).is_some() {
            return Err(bad("Duplicate TrueType table"));
        }
    }
    for (tag, min) in [(b"head",54), (b"maxp",6), (b"OS/2",68),
                       (b"hhea",36), (b"hmtx",4), (b"cmap",4),
                       (b"loca",2), (b"glyf",0), (b"name",6)] {
        if tables.get(tag).is_none_or(|v| v.len() < min) {
            return Err(bad("Missing or truncated required TrueType table"));
        }
    }
    let glyph_count = u16at(&tables[b"maxp"],4) as u32;
    let original = &tables[b"cmap"];
    let n = u16at(original,2) as usize;
    if 4 + 8*n > original.len() { return Err(bad("Invalid cmap directory")); }
    let mut mappings = None;
    for i in 0..n {
        let start = u32at(original,8+8*i) as usize;
        let sub = original.get(start..).ok_or_else(|| bad("Invalid cmap subtable offset"))?;
        if sub.len() < 2 { return Err(bad("Truncated cmap subtable")); }
        if u16at(sub,0) != 12 { continue; }
        if sub.len() < 16 { return Err(bad("Truncated format-12 cmap")); }
        let length = u32at(sub,4) as usize;
        let groups = u32at(sub,12) as usize;
        if length < 16 || length > sub.len() || groups > (length-16)/12 {
            return Err(bad("Invalid format-12 cmap length"));
        }
        let mut map = BTreeMap::new();
        for j in 0..groups {
            let p = 16 + 12*j;
            let lo = u32at(sub,p);
            let hi = u32at(sub,p+4);
            let gid = u32at(sub,p+8);
            // LuaTeX copies the source cmap but may truncate the embedded
            // glyph array to the highest used GID. Entries for unused glyphs
            // beyond maxp.numGlyphs are stale, not evidence of a corrupt range.
            // Validate range structure here; filter missing glyphs below.
            if hi < lo || hi > 0x10ffff || gid.checked_add(hi-lo).is_none_or(|g| g > u16::MAX as u32) {
                return Err(bad("Invalid format-12 cmap range"));
            }
            for cp in lo..=hi {
                if map.insert(cp,gid+cp-lo).is_some() { return Err(bad("Overlapping cmap ranges")); }
            }
        }
        if let Some(previous) = &mappings {
            if previous != &map { return Err(bad("Conflicting Unicode cmap subtables")); }
        } else { mappings = Some(map); }
    }
    let original = mappings.ok_or_else(|| bad("Generated font has no format-12 cmap"))?;
    for (&plain,&alias) in aliases {
        if let Some(gid) = original.get(&(plain as u32)) {
            if original.get(&(alias as u32)) != Some(gid) {
                return Err(bad("Generated font Unicode and PUA glyph indices disagree"));
            }
        }
    }
    let allowed: std::collections::BTreeSet<_> = aliases.values().map(|&c| c as u32).collect();
    // The PDF uses Identity-H with an identity CIDToGIDMap. Every
    // referenced CID must exist; for single-code-unit destinations its
    // retained alias must also point to exactly that GID. Never silently
    // discard a mapping for a referenced glyph.
    for (&cid, dst) in used {
        if u32::from(cid) >= glyph_count || cid == 0 {
            return Err(bad("Generated ToUnicode references a missing embedded glyph"));
        }
        if let [unit] = dst.as_slice() {
            if original.get(&u32::from(*unit)) != Some(&u32::from(cid)) {
                return Err(bad("Generated ToUnicode and embedded font glyph indices disagree"));
            }
        }
    }
    let pairs: Vec<_> = original.into_iter().filter(|(cp,gid)|
        *gid < glyph_count && (*cp == 32 || *cp == 160 || allowed.contains(cp))).collect();
    if !pairs.iter().any(|(cp,_)| allowed.contains(cp)) {
        return Err(bad("Embedded font has no matching PUA glyph mappings"));
    }
    tables.insert(*b"cmap", cmap(&pairs));
    let os2 = tables.get_mut(b"OS/2").unwrap();
    w16(os2,64,pairs.first().unwrap().0 as i32);
    w16(os2,66,pairs.last().unwrap().0 as i32);
    if let Some(post) = tables.get_mut(b"post") {
        if post.len() < 32 { return Err(bad("Truncated post table")); }
        post.truncate(32);
        w32(post,0,0x00030000);
    }
    w32(tables.get_mut(b"head").unwrap(),8,0);
    Ok(sfnt(tables))
}

#[cfg(test)]
mod latex_tests {
    use super::*;
    use crate::{CipherFont, Style};

    fn directory(bytes: &[u8], tag: &[u8; 4]) -> (usize, usize) {
        for i in 0..u16at(bytes, 4) as usize {
            let p = 12 + 16 * i;
            if &bytes[p..p + 4] == tag {
                return (u32at(bytes, p + 8) as usize, u32at(bytes, p + 12) as usize);
            }
        }
        panic!("missing table");
    }
    fn glyph(bytes: &[u8], code: char) -> Option<u32> {
        let (p, _) = directory(bytes, b"cmap");
        let data = &bytes[p..];
        for i in 0..u16at(data, 2) as usize {
            let p = u32at(data, 8 + i * 8) as usize;
            if u16at(data, p) != 12 { continue; }
            for j in 0..u32at(data, p + 12) as usize {
                let q = p + 16 + j * 12;
                let lo = u32at(data, q);
                let hi = u32at(data, q + 4);
                if (lo..=hi).contains(&(code as u32)) {
                    return Some(u32at(data, q + 8) + code as u32 - lo);
                }
            }
        }
        None
    }

    #[test]
    fn alias_only_subset_preserves_glyphs_and_removes_plaintext() {
        for style in [Style::Regular, Style::Sans, Style::Italic] {
            let font = CipherFont::from_code("0123-4567-89AB-CDEF-GHJK-MNPQ", style).unwrap();
            let compatible = latex_compatible(&font.ttf, font.aliases(), &font.family, style == Style::Italic);
            let filtered = latex_alias_only(&compatible, font.aliases(), &BTreeMap::new()).unwrap();
            for (&plain,&alias) in font.aliases() {
                assert_eq!(glyph(&filtered, alias), glyph(&compatible, alias));
                assert_eq!(glyph(&filtered, plain), None);
            }
            for tag in [b"glyf", b"loca", b"hmtx"] {
                let (a,n) = directory(&compatible,tag);
                let (b,m) = directory(&filtered,tag);
                assert_eq!(&compatible[a..a+n], &filtered[b..b+m]);
            }
            assert_eq!(checksum(&filtered),0xB1B0AFBA);
            assert_eq!(latex_alias_only(&filtered,font.aliases(), &BTreeMap::new()).unwrap(),filtered);
            assert!(latex_alias_only(&compatible[..100],font.aliases(), &BTreeMap::new()).is_err());
        }
    }

    #[test]
    fn alias_subset_drops_stale_cmap_gids_but_rejects_referenced_missing_glyphs() {
        let font = CipherFont::from_code("0123-4567-89AB-CDEF-GHJK-MNPQ", Style::Regular).unwrap();
        let compatible = latex_compatible(&font.ttf, font.aliases(), &font.family, false);
        let mut tables = Tables::new();
        for i in 0..u16at(&compatible, 4) as usize {
            let p = 12 + 16 * i;
            let tag: [u8; 4] = compatible[p..p + 4].try_into().unwrap();
            let (start, len) = directory(&compatible, &tag);
            tables.insert(tag, compatible[start..start + len].to_vec());
        }
        let count = u16at(&tables[b"maxp"], 4);
        let stale = font.aliases()[&'A'];
        let live = font.aliases()[&'B'];
        let live_gid = glyph(&compatible, live).unwrap() as u16;
        // Reproduce LuaTeX's subset quirk: the source cmap retains entries
        // for glyphs that are no longer present in the embedded maxp table.
        let original = &tables[b"cmap"];
        let p = u32at(original, 16) as usize;
        let mut pairs = BTreeMap::new();
        for j in 0..u32at(original, p + 12) as usize {
            let q = p + 16 + 12 * j;
            let (lo, hi, gid) = (u32at(original,q), u32at(original,q+4), u32at(original,q+8));
            for cp in lo..=hi {
                pairs.insert(cp, if cp == 'A' as u32 || cp == stale as u32 { u32::from(count) } else { gid + cp - lo });
            }
        }
        tables.insert(*b"cmap", cmap(&pairs.into_iter().collect::<Vec<_>>()));
        w32(tables.get_mut(b"head").unwrap(),8,0);
        let subset = sfnt(tables);
        let used = BTreeMap::from([(live_gid, vec![live as u16])]);
        let filtered = latex_alias_only(&subset, font.aliases(), &used).unwrap();
        assert_eq!(glyph(&filtered, stale), None);
        assert_eq!(glyph(&filtered, 'A'), None);
        assert_eq!(glyph(&filtered, live), Some(u32::from(live_gid)));
        assert_eq!(latex_alias_only(&filtered, font.aliases(), &used).unwrap(), filtered);
        for tag in [b"glyf", b"loca", b"hmtx"] {
            let (a,n) = directory(&subset,tag);
            let (b,m) = directory(&filtered,tag);
            assert_eq!(&subset[a..a+n], &filtered[b..b+m]);
        }
        let missing = BTreeMap::from([(count, vec![stale as u16])]);
        assert!(latex_alias_only(&subset, font.aliases(), &missing).is_err());
        let wrong_alias = BTreeMap::from([(live_gid, vec![stale as u16])]);
        assert!(latex_alias_only(&subset, font.aliases(), &wrong_alias).is_err());
    }

    #[test]
    fn latex_font_keeps_generated_glyphs_and_adds_unicode() {
        for style in [Style::Regular, Style::Sans, Style::Italic] {
            let font = CipherFont::from_code("0123-4567-89AB-CDEF-GHJK-MNPQ", style).unwrap();
            let family = format!("{}TeX", font.family);
            let ttf = latex_compatible(&font.ttf, font.aliases(), &family, style == Style::Italic);
            for (&plain, &alias) in font.aliases() {
                assert_eq!(glyph(&ttf, plain), glyph(&font.ttf, alias));
                assert_eq!(glyph(&ttf, alias), glyph(&font.ttf, alias));
                assert!(glyph(&ttf, plain).is_some());
            }
            for tag in [b"glyf", b"loca", b"hmtx"] {
                let (a, n) = directory(&font.ttf, tag);
                let (b, m) = directory(&ttf, tag);
                assert_eq!(&font.ttf[a..a+n], &ttf[b..b+m]);
            }
            assert_eq!(checksum(&ttf), 0xB1B0AFBA);
            assert_ne!(font.ttf, ttf);
        }
    }
}
