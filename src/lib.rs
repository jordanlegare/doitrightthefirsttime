//! Native Sans AI v6 font-cipher port. Obfuscation, not encryption.
mod font;
mod latex_pdf;
mod latex_alias;
pub mod pdf;
pub mod latex;
use std::{collections::{BTreeMap,BTreeSet},sync::OnceLock};
use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

const ALPHABET:&[u8]=b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const REGULAR:&[u8]=include_bytes!(concat!(env!("OUT_DIR"),"/cipher-template.ttf"));
const SANS:&[u8]=include_bytes!(concat!(env!("OUT_DIR"),"/cipher-template-sans.ttf"));
const ITALIC:&[u8]=include_bytes!(concat!(env!("OUT_DIR"),"/cipher-template-italic.ttf"));
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Style {#[default] Regular,Sans,Italic}
impl Style {fn bytes(self)->&'static[u8]{match self{Self::Regular=>REGULAR,Self::Sans=>SANS,Self::Italic=>ITALIC}}fn suffix(self)->&'static str{match self{Self::Regular=>"",Self::Sans=>"Sans",Self::Italic=>"Italic"}}}
#[derive(Debug,PartialEq,Eq)]
pub enum Error {InvalidCode,RandomUnavailable,TooLong,PrivateUseCollision,Unsupported(Vec<String>,usize)}
impl std::fmt::Display for Error {fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{match self{Self::InvalidCode=>write!(f,"Invalid variation code"),Self::RandomUnavailable=>write!(f,"OS random source unavailable"),Self::TooLong=>write!(f,"Text exceeds 100000 UTF-16 code units"),Self::PrivateUseCollision=>write!(f,"Text contains private-use characters reserved by this font"),Self::Unsupported(c,n)=>write!(f,"{n} unsupported graphemes: {c:?}")}}}
impl std::error::Error for Error{}
trait Random {fn next(&mut self)->u32;fn below(&mut self,n:u32)->u32 {assert!(n>0);let limit=(1u64<<32)/n as u64*n as u64;loop{let v=self.next();if (v as u64)<limit{return v%n}}}}
struct VariationRandom([u32;4]);
impl VariationRandom {fn new(code:&str)->Self{let mut w=[0u32;4];let mut bit=0;for c in code.bytes().filter(|&c|c!=b'-'){let v=ALPHABET.iter().position(|&a|a==c).unwrap();for shift in (0..5).rev(){if v>>shift&1!=0{w[bit/32]|=1u32<<(bit%32);}bit+=1;}}fn mix(mut x:u32)->u32{x=(x^(x>>16)).wrapping_mul(2246822507);x=(x^(x>>13)).wrapping_mul(3266489909);x^(x>>16)}let mut r=Self([mix(w[0]^2654435769),mix(w[1]^2135587861),mix(w[2]^2246822507),mix(w[3]^3266489909)]);if r.0==[0;4]{r.0[3]=1;}for _ in 0..16{r.next();}r}}
impl Random for VariationRandom {fn next(&mut self)->u32{let [mut a,mut b,mut c,mut d]=self.0;let result=b.wrapping_mul(5).rotate_left(7).wrapping_mul(9);let t=b<<9;c^=a;d^=b;b^=c;a^=d;c^=t;d=d.rotate_left(11);self.0=[a,b,c,d];result}}
// Buffered OS entropy for code creation; fallible and no silent insecure fallback.
pub fn new_variation_code()->Result<String,Error>{let mut bytes=[0u8;24];getrandom::getrandom(&mut bytes).map_err(|_|Error::RandomUnavailable)?;let raw:String=bytes.iter().map(|&v|ALPHABET[(v&31) as usize] as char).collect();Ok(group(&raw))}
fn group(raw:&str)->String{raw.as_bytes().chunks(4).map(|v|std::str::from_utf8(v).unwrap()).collect::<Vec<_>>().join("-")}
pub fn normalize_code(input:&str)->Result<String,Error>{let raw:String=input.chars().filter(|&c|c!='-'&&!c.is_whitespace()).map(|c|match c.to_ascii_uppercase(){'O'=>'0','I'|'L'=>'1',v=>v}).collect();if raw.len()!=24||!raw.bytes().all(|c|ALPHABET.contains(&c)){return Err(Error::InvalidCode)}Ok(group(&raw))}
fn fnv(s:&str)->u32{s.bytes().fold(2166136261,|h,c|(h^c as u32).wrapping_mul(16777619))}
pub fn family_name(code:&str,style:Style)->Result<String,Error>{let code=normalize_code(code)?;Ok(format!("SansAI{:08X}{:08X}{}",fnv(&format!("sans-ai-family:{code}")),fnv(&format!("{code}:sans-ai")),style.suffix()))}
fn characters()->Vec<char>{(33..=126).chain([0xA1,0xA2,0xA3,0xA4,0xA5,0xA7,0xAB,0xB0,0xB1,0xB7,0xBB,0xBF]).chain(0xC0..=0x17F).chain([0x1E0E,0x1E0F,0x1E3A,0x1E3B,0x1E48,0x1E49,0x1E5C,0x1E5D,0x1E5E,0x1E5F,0x1E6E,0x1E6F,0x2013,0x2014,0x2018,0x2019,0x201C,0x201D,0x2022,0x2026,0x20AC]).map(|v|char::from_u32(v).unwrap()).collect()}
#[derive(Debug)]
pub struct CipherFont {pub family:String,pub variation:String,pub style:Style,pub ttf:Vec<u8>,aliases:BTreeMap<char,char>}
#[derive(Debug,Default,PartialEq,Eq)]
pub struct Coverage {pub substituted:usize,pub unsupported:usize,pub unsupported_characters:Vec<String>}
#[derive(Debug)]
pub struct Encoded {pub text:String,pub coverage:Coverage}
impl CipherFont {
    pub fn generate(style:Style)->Result<Self,Error>{Self::from_code(&new_variation_code()?,style)}
    pub fn from_code(code:&str,style:Style)->Result<Self,Error>{let code=normalize_code(code)?;let mut r=VariationRandom::new(&code);let mut available:Vec<u32>=(0xE000..0xF900).collect();let mut aliases=BTreeMap::new();let mut order=vec![];for(i,c)in characters().into_iter().enumerate(){let selected=r.below(available.len() as u32) as usize;let cp=available.swap_remove(selected);aliases.insert(c,char::from_u32(cp).unwrap());order.push((i+2,cp));}let ttf=font::build(style.bytes(),order,&mut r);Ok(Self{family:family_name(&code,style)?,variation:code,style,ttf,aliases})}
    pub fn aliases(&self)->&BTreeMap<char,char>{&self.aliases}
    /// Perturbation is enabled by default. Disable it when the target renderer cannot reliably handle Unicode bidi controls.
    pub fn encode(&self,text:&str,allow_unsupported:bool,perturbation:bool)->Result<Encoded,Error>{if text.encode_utf16().count()>100000{return Err(Error::TooLong)}let reserved:BTreeSet<_>=self.aliases.values().copied().collect();if text.chars().any(|c|reserved.contains(&c)){return Err(Error::PrivateUseCollision)}let coverage=coverage(text,&self.aliases);if !allow_unsupported&&coverage.unsupported>0{return Err(Error::Unsupported(coverage.unsupported_characters,coverage.unsupported))}let text=if perturbation{let mut r=VariationRandom::new(&new_variation_code()?);perturb(text,&mut r)}else{text.to_owned()};Ok(Encoded{text:encode_text(&text,&self.aliases),coverage})}
    /// Reverse only the character mapping; this does not undo bidi perturbation.
    pub fn decode_aliases(&self,text:&str)->String{let inverse:BTreeMap<_,_>=self.aliases.iter().map(|(&a,&b)|(b,a)).collect();text.chars().map(|c|inverse.get(&c).copied().unwrap_or(c)).collect()}
}
fn alias(segment:&str,map:&BTreeMap<char,char>)->Option<String>{let mut chars=segment.chars();let a=map.get(&chars.next()?)?;let tail=chars.as_str();if tail.chars().all(|c|matches!(c,'\u{034F}'|'\u{200C}'|'\u{200D}')){Some(format!("{a}{tail}"))}else{None}}
fn encode_text(text:&str,map:&BTreeMap<char,char>)->String{text.graphemes(true).map(|g|alias(g,map).unwrap_or_else(||g.to_owned())).collect()}
fn coverage(text:&str,map:&BTreeMap<char,char>)->Coverage{static SKIP:OnceLock<Regex>=OnceLock::new();let skip=SKIP.get_or_init(||Regex::new(r"^[\s\p{Cf}]+$").unwrap());let mut result=Coverage::default();let mut seen=BTreeSet::new();for g in text.graphemes(true){if skip.is_match(g){continue;}if alias(g,map).is_some(){result.substituted+=1;}else{result.unsupported+=1;if seen.insert(g){result.unsupported_characters.push(g.into());}}}result}
fn simple(g:&str)->bool{static RE:OnceLock<Regex>=OnceLock::new();let re=RE.get_or_init(||Regex::new(r"^(?:[0-9]|[\p{Latin}\p{Cyrillic}\p{Greek}\p{Armenian}\p{Cherokee}]|[!-/:-@\[-`\{-~])$").unwrap());re.is_match(g)}
fn swappable(g:&str)->bool{simple(g)&&!matches!(g,"("|")"|"<"|">"|"["|"]"|"{"|"}")}
fn perturb(text:&str,r:&mut impl Random)->String{let orig:Vec<_>=text.graphemes(true).collect();let n=orig.len();let zero=['\u{200C}','\u{200D}','\u{2060}','\u{2063}','\u{034F}'];let mut gap=vec![String::new();n];for i in 1..n{if simple(orig[i-1])&&simple(orig[i]){for _ in 0..(1+r.below(3)){gap[i].push(zero[r.below(5) as usize]);}}}let mut out=String::new();let mut i=0;while i<n{if !swappable(orig[i]){out.push_str(&gap[i]);out.push_str(orig[i]);i+=1;continue;}let mut end=i;while end<n&&swappable(orig[end]){end+=1;}while i<end{let remaining=end-i;let mut len=(2+r.below(3) as usize).min(remaining);if remaining-len==1{len=remaining;}out.push_str(&gap[i]);if len<2{out.push_str(orig[i]);}else{out.push_str("\u{2066}\u{202E}");for t in (i..i+len).rev(){out.push_str(orig[t]);if t>i{out.push_str(&gap[t]);}}out.push_str("\u{202C}\u{2069}");}i+=len;}}out}

#[cfg(test)]
mod tests {
    use super::*;
    const CODE:&str="0123-4567-89AB-CDEF-GHJK-MNPQ";
    #[test]
    fn upstream_v6_golden_fonts(){
        for (style,size,hash,suffix) in [(Style::Regular,99684,0x28d55254,""),(Style::Sans,83800,0x783b9e6c,"Sans"),(Style::Italic,107304,0xb87add3f,"Italic")] {
            let f=CipherFont::from_code(CODE,style).unwrap();
            assert_eq!(f.family,format!("SansAI5306F553B797FD6A{suffix}"));
            assert_eq!(f.aliases.len(),319);assert_eq!(f.aliases[&'A'],'\u{eade}');assert_eq!(f.aliases[&'é'],'\u{e5ca}');
            assert_eq!(f.ttf.len(),size);
            assert_eq!(f.ttf.iter().fold(2166136261u32,|h,&b|(h^b as u32).wrapping_mul(16777619)),hash);
            let sum=f.ttf.chunks(4).fold(0u32,|sum,c|{let mut a=[0;4];a[..c.len()].copy_from_slice(c);sum.wrapping_add(u32::from_be_bytes(a))});assert_eq!(sum,0xB1B0AFBA);
        }
    }
    #[test]
    fn encode_decode_and_coverage(){let f=CipherFont::from_code(CODE,Style::Sans).unwrap();let text="Bonjour, Québec! 123 €";let e=f.encode(text,false,false).unwrap();assert_eq!(f.decode_aliases(&e.text),text);assert_eq!(e.coverage.unsupported,0);assert!(!e.text.contains("Bonjour"));assert!(matches!(f.encode("😀",false,false),Err(Error::Unsupported(_,1))));assert!(f.encode("😀",true,false).is_ok());assert!(matches!(f.encode("\u{eade}",true,false),Err(Error::PrivateUseCollision)));assert!(matches!(f.encode(&"x".repeat(100001),false,false),Err(Error::TooLong)));}
    #[test]
    fn code_and_randomness(){assert_eq!(normalize_code("ol23 4567 89ab cdef ghjk mnpq").unwrap(),CODE);assert!(normalize_code("bad").is_err());let a=CipherFont::from_code(CODE,Style::Sans).unwrap();let b=CipherFont::from_code("1123-4567-89AB-CDEF-GHJK-MNPQ",Style::Sans).unwrap();assert_ne!(a.ttf,b.ttf);assert_ne!(a.aliases,b.aliases);assert_eq!(new_variation_code().unwrap().len(),29);}
    #[test]
    fn perturbation_smoke(){let mut r=VariationRandom::new(CODE);let out=perturb("Hello, Québec!",&mut r);assert!(out.contains('\u{202E}'));assert!(out.contains('\u{2069}'));assert_ne!(out,"Hello, Québec!");}
}
