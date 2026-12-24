mod io;
mod mutf8;
mod snbt;

pub use io::{
    MAX_DEPTH, NbtError, Quota, read_limited, read_named, read_network, write_named, write_network,
};
pub use mutf8::{decode_mutf8, encode_mutf8};

use indexmap::IndexMap;

/// Compound payload; keeps insertion order for deterministic output.
pub type Compound = IndexMap<String, Tag>;

/// One NBT value.
#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    /// TAG_Byte.
    Byte(i8),
    /// TAG_Short.
    Short(i16),
    /// TAG_Int.
    Int(i32),
    /// TAG_Long.
    Long(i64),
    /// TAG_Float.
    Float(f32),
    /// TAG_Double.
    Double(f64),
    /// TAG_Byte_Array.
    ByteArray(Vec<i8>),
    /// TAG_String.
    String(String),
    /// TAG_List; mixed element types are wrapped.
    List(Vec<Tag>),
    /// TAG_Compound.
    Compound(Compound),
    /// TAG_Int_Array.
    IntArray(Vec<i32>),
    /// TAG_Long_Array.
    LongArray(Vec<i64>),
}

/// Tag type ids.
pub mod id {
    pub const END: u8 = 0;
    pub const BYTE: u8 = 1;
    pub const SHORT: u8 = 2;
    pub const INT: u8 = 3;
    pub const LONG: u8 = 4;
    pub const FLOAT: u8 = 5;
    pub const DOUBLE: u8 = 6;
    pub const BYTE_ARRAY: u8 = 7;
    pub const STRING: u8 = 8;
    pub const LIST: u8 = 9;
    pub const COMPOUND: u8 = 10;
    pub const INT_ARRAY: u8 = 11;
    pub const LONG_ARRAY: u8 = 12;
}

impl Tag {
    /// Type id of this tag.
    pub fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => id::BYTE,
            Tag::Short(_) => id::SHORT,
            Tag::Int(_) => id::INT,
            Tag::Long(_) => id::LONG,
            Tag::Float(_) => id::FLOAT,
            Tag::Double(_) => id::DOUBLE,
            Tag::ByteArray(_) => id::BYTE_ARRAY,
            Tag::String(_) => id::STRING,
            Tag::List(_) => id::LIST,
            Tag::Compound(_) => id::COMPOUND,
            Tag::IntArray(_) => id::INT_ARRAY,
            Tag::LongArray(_) => id::LONG_ARRAY,
        }
    }

    /// Compound view.
    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }

    /// String view.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tag::String(s) => Some(s),
            _ => None,
        }
    }

    /// Value of any number as a whole one. Fractions round down.
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Tag::Byte(v) => Some(v as i64),
            Tag::Short(v) => Some(v as i64),
            Tag::Int(v) => Some(v as i64),
            Tag::Long(v) => Some(v),
            Tag::Float(v) => Some(v.floor() as i64),
            Tag::Double(v) => Some(v.floor() as i64),
            _ => None,
        }
    }

    /// Value of any number widened to f64.
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Tag::Float(v) => Some(f64::from(v)),
            Tag::Double(v) => Some(v),
            _ => self.as_i64().map(|v| v as f64),
        }
    }
}

macro_rules! from_impl {
    ($($t:ty => $v:ident),* $(,)?) => {$(
        impl From<$t> for Tag { fn from(v: $t) -> Self { Tag::$v(v) } }
    )*};
}
from_impl!(i8 => Byte, i16 => Short, i32 => Int, i64 => Long, f32 => Float, f64 => Double,
    String => String, Compound => Compound, Vec<i32> => IntArray, Vec<i64> => LongArray);

impl From<bool> for Tag {
    fn from(v: bool) -> Self {
        Tag::Byte(v as i8)
    }
}

impl From<&str> for Tag {
    fn from(v: &str) -> Self {
        Tag::String(v.to_owned())
    }
}

/// Builds a compound from key and value pairs.
#[macro_export]
macro_rules! compound {
    () => { $crate::Compound::new() };
    ($($k:expr => $v:expr),+ $(,)?) => {{
        let mut c = $crate::Compound::new();
        $( c.insert(::std::string::String::from($k), $crate::Tag::from($v)); )+
        c
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractions_round_down_to_whole_numbers() {
        assert_eq!(Tag::Float(2.9).as_i64(), Some(2));
        assert_eq!(Tag::Double(-0.5).as_i64(), Some(-1));
        assert_eq!(Tag::Byte(1).as_i64(), Some(1));
        assert_eq!(Tag::String("1".into()).as_i64(), None);
    }

    #[test]
    fn network_roundtrip() {
        let tag = Tag::Compound(compound! {
            "name" => "magnetite",
            "n" => 7i32,
            "list" => Tag::List(vec![Tag::Int(1), Tag::Int(2)]),
            "longs" => vec![1i64, -1],
            "flag" => true,
        });
        let mut buf = Vec::new();
        write_network(&mut buf, Some(&tag));
        let back = read_network(&mut buf.as_slice()).unwrap();
        assert_eq!(back, Some(tag));
    }

    #[test]
    fn named_roundtrip() {
        let c = compound! { "DataVersion" => 5023i32 };
        let mut buf = Vec::new();
        write_named(&mut buf, "", &c);
        let (name, back) = read_named(&mut buf.as_slice()).unwrap();
        assert_eq!(name, "");
        assert_eq!(back, c);
    }

    #[test]
    fn strings_that_do_not_fit_are_written_empty() {
        let most = usize::from(u16::MAX);
        let kept = |s: String| {
            let c = compound! { "a" => s, "b" => 7i32 };
            let mut buf = Vec::new();
            write_named(&mut buf, "", &c);
            let back = read_named(&mut buf.as_slice()).unwrap().1;
            assert_eq!(back["b"], Tag::Int(7));
            back["a"].as_str().unwrap().len()
        };
        assert_eq!(kept("x".repeat(most)), most);
        assert_eq!(kept("x".repeat(most + 1)), 0);
        // These take more bytes in the file than in memory.
        assert_eq!(kept("\0".repeat(most / 2)), most / 2);
        assert_eq!(kept("\0".repeat(most)), 0);
        assert_eq!(kept("\u{1f980}".repeat(most / 4)), 0);
    }

    #[test]
    fn mixed_list_is_wrapped() {
        let tag = Tag::List(vec![Tag::Int(1), Tag::String("a".into())]);
        let mut buf = Vec::new();
        write_network(&mut buf, Some(&tag));
        let back = read_network(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, tag, "wrapped elements unwrap on read");
    }

    #[test]
    fn a_limit_stops_long_and_deep_tags() {
        // A list of bytes costs far more memory than its bytes.
        let mut long = vec![id::LIST, id::BYTE];
        long.extend_from_slice(&1_000_000i32.to_be_bytes());
        long.resize(long.len() + 1_000_000, 0);
        let read = |b: &[u8], size, depth| {
            let memory = usize::MAX;
            read_limited(
                &mut &*b,
                &mut Quota {
                    size,
                    memory,
                    depth,
                },
            )
        };
        assert!(matches!(read(&long, 2 << 20, 512), Err(NbtError::TooLarge)));
        assert!(read_network(&mut long.as_slice()).is_ok());
        let mut deep = vec![id::LIST];
        for _ in 0..20 {
            deep.extend_from_slice(&[id::LIST, 0, 0, 0, 1]);
        }
        deep.extend_from_slice(&[id::END, 0, 0, 0, 0]);
        assert!(matches!(read(&deep, 32768, 16), Err(NbtError::TooDeep)));
        assert!(read(&deep, 32768, 32).is_ok());
    }

    #[test]
    fn a_quota_pays_for_the_memory_of_every_tag() {
        // Memory the tags inside a tag take.
        fn taken(tag: &Tag) -> usize {
            match tag {
                Tag::ByteArray(v) => v.len(),
                Tag::IntArray(v) => v.len() * 4,
                Tag::LongArray(v) => v.len() * 8,
                Tag::String(s) => s.len(),
                Tag::List(l) => {
                    l.capacity() * size_of::<Tag>() + l.iter().map(taken).sum::<usize>()
                }
                Tag::Compound(c) => c.iter().fold(
                    c.capacity() * size_of::<(usize, String, Tag)>(),
                    |sum, (k, v)| sum + k.len() + taken(v),
                ),
                _ => 0,
            }
        }
        let list = |n: usize, of: Tag| Tag::List(vec![of; n]);
        let one = Tag::Compound(compound! { "a" => 1i8 });
        let mut wide = Compound::new();
        for i in 0..1000 {
            wide.insert(i.to_string(), Tag::Byte(0));
        }
        for tag in [
            list(5000, Tag::Byte(1)),
            list(3000, one.clone()),
            list(2000, list(1, Tag::String("abc".into()))),
            Tag::Compound(wide),
            Tag::LongArray(vec![1; 500]),
            Tag::IntArray(vec![1; 500]),
            Tag::ByteArray(vec![1; 500]),
        ] {
            let mut buf = Vec::new();
            write_network(&mut buf, Some(&tag));
            let mut quota = Quota {
                memory: 1 << 30,
                ..Quota::none()
            };
            let back = read_limited(&mut buf.as_slice(), &mut quota).unwrap();
            let (paid, real) = ((1 << 30) - quota.memory, taken(&back.unwrap()));
            assert!(paid >= real && paid < real * 3 / 2, "{paid} for {real}");
            quota.memory = paid - 1;
            let short = read_limited(&mut buf.as_slice(), &mut quota);
            assert!(matches!(short, Err(NbtError::TooLarge)));
        }
    }

    #[test]
    fn snbt_output() {
        let c = Tag::Compound(compound! { "a" => 1i8, "b" => "x y" });
        assert_eq!(c.to_string(), r#"{a:1b,b:"x y"}"#);
    }
}
