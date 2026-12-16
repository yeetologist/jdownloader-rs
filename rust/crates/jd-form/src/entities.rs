#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NumberFormat,
    IllegalArgument,
    UnpairedSurrogate,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NumberFormat => "invalid numeric entity",
            Self::UnpairedSurrogate => "unpaired surrogate in decoded action",
            Self::IllegalArgument => "code point out of range",
        })
    }
}

impl std::error::Error for Error {}

const AMP: u16 = b'&' as u16;
const SEMI: u16 = b';' as u16;
const HASH: u16 = b'#' as u16;
const SPACE: u16 = b' ' as u16;
const LOWER_X: u16 = b'x' as u16;
const BOM: u16 = 0xFEFF;

const DIGIT_ZEROS: [u16; 37] = [
    0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
    0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
    0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10,
];

const ENTITIES: [(&str, u16); 251] = [
    ("AElig", 198),
    ("Aacute", 193),
    ("Acirc", 194),
    ("Agrave", 192),
    ("Alpha", 913),
    ("Aring", 197),
    ("Atilde", 195),
    ("Auml", 196),
    ("Beta", 914),
    ("Ccedil", 199),
    ("Chi", 935),
    ("Dagger", 8225),
    ("Delta", 916),
    ("ETH", 208),
    ("Eacute", 201),
    ("Ecirc", 202),
    ("Egrave", 200),
    ("Epsilon", 917),
    ("Eta", 919),
    ("Euml", 203),
    ("Gamma", 915),
    ("Iacute", 205),
    ("Icirc", 206),
    ("Igrave", 204),
    ("Iota", 921),
    ("Iuml", 207),
    ("Kappa", 922),
    ("Lambda", 923),
    ("Mu", 924),
    ("Ntilde", 209),
    ("Nu", 925),
    ("OElig", 338),
    ("Oacute", 211),
    ("Ocirc", 212),
    ("Ograve", 210),
    ("Omega", 937),
    ("Omicron", 927),
    ("Oslash", 216),
    ("Otilde", 213),
    ("Ouml", 214),
    ("Phi", 934),
    ("Pi", 928),
    ("Prime", 8243),
    ("Psi", 936),
    ("Rho", 929),
    ("Scaron", 352),
    ("Sigma", 931),
    ("THORN", 222),
    ("Tau", 932),
    ("Theta", 920),
    ("Uacute", 218),
    ("Ucirc", 219),
    ("Ugrave", 217),
    ("Upsilon", 933),
    ("Uuml", 220),
    ("Xi", 926),
    ("Yacute", 221),
    ("Yuml", 376),
    ("Zeta", 918),
    ("aacute", 225),
    ("acirc", 226),
    ("acute", 180),
    ("aelig", 230),
    ("agrave", 224),
    ("alefsym", 8501),
    ("alpha", 945),
    ("amp", 38),
    ("and", 8743),
    ("ang", 8736),
    ("aring", 229),
    ("asymp", 8776),
    ("atilde", 227),
    ("auml", 228),
    ("bdquo", 8222),
    ("beta", 946),
    ("brvbar", 166),
    ("bull", 8226),
    ("cap", 8745),
    ("ccedil", 231),
    ("cedil", 184),
    ("cent", 162),
    ("chi", 967),
    ("circ", 710),
    ("clubs", 9827),
    ("comma", 44),
    ("cong", 8773),
    ("copy", 169),
    ("crarr", 8629),
    ("cup", 8746),
    ("curren", 164),
    ("dArr", 8659),
    ("dagger", 8224),
    ("darr", 8595),
    ("deg", 176),
    ("delta", 948),
    ("diams", 9830),
    ("divide", 247),
    ("eacute", 233),
    ("ecirc", 234),
    ("egrave", 232),
    ("empty", 8709),
    ("emsp", 8195),
    ("ensp", 8194),
    ("epsilon", 949),
    ("equiv", 8801),
    ("eta", 951),
    ("eth", 240),
    ("euml", 235),
    ("euro", 8364),
    ("exist", 8707),
    ("fnof", 402),
    ("forall", 8704),
    ("frac12", 189),
    ("frac14", 188),
    ("frac34", 190),
    ("frasl", 8260),
    ("gamma", 947),
    ("ge", 8805),
    ("hArr", 8660),
    ("harr", 8596),
    ("hearts", 9829),
    ("hellip", 8230),
    ("iacute", 237),
    ("icirc", 238),
    ("iexcl", 161),
    ("igrave", 236),
    ("image", 8465),
    ("infin", 8734),
    ("int", 8747),
    ("iota", 953),
    ("iquest", 191),
    ("isin", 8712),
    ("iuml", 239),
    ("kappa", 954),
    ("lArr", 8656),
    ("lambda", 955),
    ("lang", 9001),
    ("laquo", 171),
    ("larr", 8592),
    ("lceil", 8968),
    ("ldquo", 8220),
    ("le", 8804),
    ("lfloor", 8970),
    ("lowast", 8727),
    ("loz", 9674),
    ("lrm", 8206),
    ("lsaquo", 8249),
    ("lsquo", 8216),
    ("macr", 175),
    ("mdash", 8212),
    ("micro", 181),
    ("middot", 183),
    ("minus", 8722),
    ("mu", 956),
    ("nabla", 8711),
    ("nbsp", 160),
    ("ndash", 8211),
    ("ne", 8800),
    ("ni", 8715),
    ("not", 172),
    ("notin", 8713),
    ("nsub", 8836),
    ("ntilde", 241),
    ("nu", 957),
    ("oacute", 243),
    ("ocirc", 244),
    ("oelig", 339),
    ("ograve", 242),
    ("oline", 8254),
    ("omega", 969),
    ("omicron", 959),
    ("oplus", 8853),
    ("or", 8744),
    ("ordf", 170),
    ("ordm", 186),
    ("oslash", 248),
    ("otilde", 245),
    ("otimes", 8855),
    ("ouml", 246),
    ("para", 182),
    ("part", 8706),
    ("period", 46),
    ("permil", 8240),
    ("perp", 8869),
    ("phi", 966),
    ("pi", 960),
    ("piv", 982),
    ("plusmn", 177),
    ("pound", 163),
    ("prime", 8242),
    ("prod", 8719),
    ("prop", 8733),
    ("psi", 968),
    ("rArr", 8658),
    ("radic", 8730),
    ("rang", 9002),
    ("raquo", 187),
    ("rarr", 8594),
    ("rceil", 8969),
    ("rdquo", 8221),
    ("real", 8476),
    ("reg", 174),
    ("rfloor", 8971),
    ("rho", 961),
    ("rlm", 8207),
    ("rsaquo", 8250),
    ("rsquo", 8217),
    ("sbquo", 8218),
    ("scaron", 353),
    ("sdot", 8901),
    ("sect", 167),
    ("shy", 173),
    ("sigma", 963),
    ("sigmaf", 962),
    ("sim", 8764),
    ("spades", 9824),
    ("sub", 8834),
    ("sube", 8838),
    ("sum", 8721),
    ("sup", 8835),
    ("sup1", 185),
    ("sup2", 178),
    ("sup3", 179),
    ("supe", 8839),
    ("szlig", 223),
    ("tau", 964),
    ("there4", 8756),
    ("theta", 952),
    ("thetasym", 977),
    ("thinsp", 8201),
    ("thorn", 254),
    ("tilde", 732),
    ("times", 215),
    ("trade", 8482),
    ("uArr", 8657),
    ("uacute", 250),
    ("uarr", 8593),
    ("ucirc", 251),
    ("ugrave", 249),
    ("uml", 168),
    ("upsih", 978),
    ("upsilon", 965),
    ("uuml", 252),
    ("weierp", 8472),
    ("xi", 958),
    ("yacute", 253),
    ("yen", 165),
    ("yuml", 255),
    ("zeta", 950),
    ("zwj", 8205),
    ("zwnj", 8204),
];

pub fn try_decode(input: &str) -> Result<String, Error> {
    let units = decode_utf16(input)?;
    String::from_utf16(&units).map_err(|_| Error::UnpairedSurrogate)
}

pub fn decode_utf16(input: &str) -> Result<Vec<u16>, Error> {
    let units: Vec<u16> = input.encode_utf16().collect();
    let decoded = decode_units(&units)?;
    Ok(trim(&decoded).to_vec())
}

fn decode_units(s: &[u16]) -> Result<Vec<u16>, Error> {
    let mut buf = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let ch = s[i];
        if ch != AMP {
            buf.push(ch);
            i += 1;
            continue;
        }
        match s[i + 1..].iter().position(|&c| c == SEMI) {
            Some(offset) if offset + 1 > 9 => buf.push(AMP),
            Some(offset) => {
                let semi = i + 1 + offset;
                let entity = &s[i..=semi];
                if entity[1] == SPACE {
                    buf.push(AMP);
                } else {
                    push_code(
                        &mut buf,
                        entity_value(entity, &entity[..entity.len() - 1])?,
                        entity,
                    )?;
                    i = semi;
                }
            }
            None => i = decode_terminal(s, i, &mut buf),
        }
        i += 1;
    }
    Ok(buf)
}

fn entity_value(entity: &[u16], body: &[u16]) -> Result<Option<i32>, Error> {
    if body.get(1) != Some(&HASH) {
        return Ok(lookup(entity));
    }
    let Some(&kind) = body.get(2) else {
        return Err(Error::NumberFormat);
    };
    if kind == LOWER_X {
        parse_int(&body[3..], 16).map(Some)
    } else {
        parse_int(&body[2..], 10).map(Some)
    }
}

fn push_code(buf: &mut Vec<u16>, value: Option<i32>, entity: &[u16]) -> Result<(), Error> {
    match value {
        None => buf.extend_from_slice(entity),
        Some(code) if code > 0xFFFF => {
            let scalar = u32::try_from(code).map_err(|_| Error::IllegalArgument)?;
            if scalar > 0x0010_FFFF {
                return Err(Error::IllegalArgument);
            }
            let offset = scalar - 0x1_0000;
            buf.push(0xD800 | u16::try_from(offset >> 10).map_err(|_| Error::IllegalArgument)?);
            buf.push(0xDC00 | u16::try_from(offset & 0x3FF).map_err(|_| Error::IllegalArgument)?);
        }
        Some(code) => buf.push(truncate(code)),
    }
    Ok(())
}

fn truncate(code: i32) -> u16 {
    code.to_le_bytes()
        .first_chunk::<2>()
        .map_or(0, |low| u16::from_le_bytes(*low))
}

fn decode_terminal(s: &[u16], i: usize, buf: &mut Vec<u16>) -> usize {
    let finish = &s[i..];
    if finish.len() < 2 || finish[1] == SPACE {
        buf.push(AMP);
        return i;
    }
    if finish[1] != HASH {
        buf.extend_from_slice(finish);
        return s.len();
    }
    if let Ok(Some(code)) = entity_value(finish, finish) {
        buf.push(truncate(code));
        s.len()
    } else {
        buf.push(AMP);
        i
    }
}

fn lookup(entity: &[u16]) -> Option<i32> {
    let name = String::from_utf16(entity.get(1..entity.len() - 1)?).ok()?;
    if entity.last() != Some(&SEMI) {
        return None;
    }
    ENTITIES
        .binary_search_by(|(key, _)| key.cmp(&name.as_str()))
        .ok()
        .map(|index| i32::from(ENTITIES[index].1))
}

fn digit(unit: u16, radix: u16) -> Option<u16> {
    let value = match unit {
        0x41..=0x46 | 0x61..=0x66 => (unit | 0x20) - 0x61 + 10,
        0xFF21..=0xFF26 => unit - 0xFF21 + 10,
        0xFF41..=0xFF46 => unit - 0xFF41 + 10,
        _ => {
            let index = DIGIT_ZEROS
                .partition_point(|&zero| zero <= unit)
                .checked_sub(1)?;
            let value = unit - DIGIT_ZEROS[index];
            if value > 9 {
                return None;
            }
            value
        }
    };
    (value < radix).then_some(value)
}

fn parse_int(text: &[u16], radix: u16) -> Result<i32, Error> {
    let (negative, digits) = match text.first() {
        Some(&0x2D) => (true, &text[1..]),
        Some(&0x2B) => (false, &text[1..]),
        _ => (false, text),
    };
    if digits.is_empty() {
        return Err(Error::NumberFormat);
    }
    let limit = if negative {
        1_i64 << 31
    } else {
        (1_i64 << 31) - 1
    };
    let mut value = 0_i64;
    for &unit in digits {
        let next = digit(unit, radix).ok_or(Error::NumberFormat)?;
        value = value * i64::from(radix) + i64::from(next);
        if value > limit {
            return Err(Error::NumberFormat);
        }
    }
    i32::try_from(if negative { -value } else { value }).map_err(|_| Error::NumberFormat)
}

fn is_space(unit: u16) -> bool {
    matches!(
        unit,
        0x09..=0x0D
            | 0x20
            | 0x85
            | 0xA0
            | 0x1680
            | 0x180E
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
    )
}

fn trim(units: &[u16]) -> &[u16] {
    let start = units
        .iter()
        .position(|&u| !is_space(u))
        .unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|&u| !is_space(u))
        .map_or(start, |p| p + 1);
    let trimmed = &units[start..end.max(start)];
    trimmed.strip_prefix(&[BOM]).unwrap_or(trimmed)
}
