//! Read-only Ruby Marshal (4.8) parser, enough for RPG Maker XP / Pokémon Essentials saves.

use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<Vec<u8>>),
    Sym(Rc<str>),
    Array(Rc<Vec<Value>>),
    Hash(Rc<Vec<(Value, Value)>>),
    /// Plain object: class name and instance variables (names keep their "@").
    Object(Rc<str>, Rc<HashMap<String, Value>>),
    /// Custom-serialised data we don't interpret (_dump / marshal_dump / Data).
    Opaque(Rc<str>),
}

impl Value {
    pub fn ivar(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Object(_, iv) => iv.get(name),
            _ => None,
        }
    }
    pub fn class(&self) -> Option<&str> {
        match self {
            Value::Object(c, _) => Some(c),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Float(f) => Some(*f as i64),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<String> {
        match self {
            Value::Str(s) => Some(String::from_utf8_lossy(s).into_owned()),
            Value::Sym(s) => Some(s.to_string()),
            _ => None,
        }
    }
    pub fn array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    /// Hash lookup by symbol or string key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Hash(h) => h.iter().find(|(k, _)| k.str().as_deref() == Some(key)).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
    syms: Vec<Rc<str>>,
    objs: Vec<Value>,
    depth: u32,
}

type R<T> = Result<T, String>;

impl<'a> Reader<'a> {
    fn byte(&mut self) -> R<u8> {
        let v = *self.b.get(self.pos).ok_or("unexpected end of save data")?;
        self.pos += 1;
        Ok(v)
    }
    fn bytes(&mut self, n: usize) -> R<&'a [u8]> {
        let s = self.b.get(self.pos..self.pos + n).ok_or("unexpected end of save data")?;
        self.pos += n;
        Ok(s)
    }
    fn long(&mut self) -> R<i64> {
        let c = self.byte()? as i8 as i64;
        Ok(match c {
            0 => 0,
            5..=127 => c - 5,
            -128..=-5 => c + 5,
            1..=4 => {
                let mut x = 0i64;
                for i in 0..c {
                    x |= (self.byte()? as i64) << (8 * i);
                }
                x
            }
            _ => {
                let n = -c;
                let mut x = -1i64;
                for i in 0..n {
                    x &= !(0xff << (8 * i));
                    x |= (self.byte()? as i64) << (8 * i);
                }
                x
            }
        })
    }
    fn raw_string(&mut self) -> R<Vec<u8>> {
        let n = self.long()? as usize;
        Ok(self.bytes(n)?.to_vec())
    }
    fn symbol(&mut self) -> R<Rc<str>> {
        match self.byte()? {
            b':' => {
                let s: Rc<str> = String::from_utf8_lossy(&self.raw_string()?).into();
                self.syms.push(s.clone());
                Ok(s)
            }
            b';' => {
                let i = self.long()? as usize;
                self.syms.get(i).cloned().ok_or_else(|| "bad symbol link".to_string())
            }
            b'I' => {
                // symbol with encoding ivars
                let s = self.symbol()?;
                let n = self.long()?;
                for _ in 0..n {
                    self.symbol()?;
                    self.value()?;
                }
                Ok(s)
            }
            t => Err(format!("expected symbol, got {:?}", t as char)),
        }
    }
    fn push(&mut self, v: Value) -> usize {
        self.objs.push(v);
        self.objs.len() - 1
    }

    fn value(&mut self) -> R<Value> {
        self.depth += 1;
        if self.depth > 400 {
            return Err("save data nested too deeply".into());
        }
        let v = self.value_inner();
        self.depth -= 1;
        v
    }

    fn value_inner(&mut self) -> R<Value> {
        let t = self.byte()?;
        Ok(match t {
            b'0' => Value::Nil,
            b'T' => Value::Bool(true),
            b'F' => Value::Bool(false),
            b'i' => Value::Int(self.long()?),
            b':' | b';' => {
                self.pos -= 1;
                Value::Sym(self.symbol()?)
            }
            b'@' => {
                let i = self.long()? as usize;
                self.objs.get(i).cloned().unwrap_or(Value::Nil)
            }
            b'I' => {
                let v = self.value()?;
                let n = self.long()?;
                for _ in 0..n {
                    self.symbol()?;
                    self.value()?;
                }
                v
            }
            b'"' => {
                let v = Value::Str(Rc::new(self.raw_string()?));
                self.push(v.clone());
                v
            }
            b'f' => {
                let s = String::from_utf8_lossy(&self.raw_string()?).into_owned();
                let v = Value::Float(s.parse().unwrap_or(0.0));
                self.push(v.clone());
                v
            }
            b'l' => {
                let sign = self.byte()?;
                let n = self.long()? as usize * 2;
                let bytes = self.bytes(n)?;
                let mut x: i64 = 0;
                for (i, b) in bytes.iter().enumerate().take(8) {
                    x |= (*b as i64) << (8 * i);
                }
                let v = Value::Int(if sign == b'-' { -x } else { x });
                self.push(v.clone());
                v
            }
            b'[' => {
                let slot = self.push(Value::Nil);
                let n = self.long()? as usize;
                let mut a = Vec::with_capacity(n.min(1 << 16));
                for _ in 0..n {
                    a.push(self.value()?);
                }
                let v = Value::Array(Rc::new(a));
                self.objs[slot] = v.clone();
                v
            }
            b'{' | b'}' => {
                let slot = self.push(Value::Nil);
                let n = self.long()? as usize;
                let mut h = Vec::with_capacity(n.min(1 << 16));
                for _ in 0..n {
                    let k = self.value()?;
                    let v = self.value()?;
                    h.push((k, v));
                }
                if t == b'}' {
                    self.value()?; // default value
                }
                let v = Value::Hash(Rc::new(h));
                self.objs[slot] = v.clone();
                v
            }
            b'o' => {
                let slot = self.push(Value::Nil);
                let class = self.symbol()?;
                let n = self.long()? as usize;
                let mut iv = HashMap::with_capacity(n);
                for _ in 0..n {
                    let k = self.symbol()?;
                    let v = self.value()?;
                    iv.insert(k.to_string(), v);
                }
                let v = Value::Object(class, Rc::new(iv));
                self.objs[slot] = v.clone();
                v
            }
            b'S' => {
                let slot = self.push(Value::Nil);
                let class = self.symbol()?;
                let n = self.long()? as usize;
                let mut iv = HashMap::with_capacity(n);
                for _ in 0..n {
                    let k = self.symbol()?;
                    let v = self.value()?;
                    iv.insert(k.to_string(), v);
                }
                let v = Value::Object(class, Rc::new(iv));
                self.objs[slot] = v.clone();
                v
            }
            b'u' => {
                let class = self.symbol()?;
                self.raw_string()?;
                let v = Value::Opaque(class);
                self.push(v.clone());
                v
            }
            b'U' => {
                let slot = self.push(Value::Nil);
                let class = self.symbol()?;
                let inner = self.value()?;
                // marshal_load data: keep it reachable as an object with one ivar
                let mut iv = HashMap::new();
                iv.insert("@__data".to_string(), inner);
                let v = Value::Object(class, Rc::new(iv));
                self.objs[slot] = v.clone();
                v
            }
            b'e' => {
                self.symbol()?;
                self.value()?
            }
            b'C' => {
                self.symbol()?;
                self.value()?
            }
            b'c' | b'm' | b'M' => {
                let v = Value::Opaque(String::from_utf8_lossy(&self.raw_string()?).into());
                self.push(v.clone());
                v
            }
            b'/' => {
                self.raw_string()?;
                self.byte()?;
                let v = Value::Opaque("Regexp".into());
                self.push(v.clone());
                v
            }
            b'd' => {
                let slot = self.push(Value::Nil);
                let class = self.symbol()?;
                self.value()?;
                self.objs[slot] = Value::Opaque(class.clone());
                Value::Opaque(class)
            }
            t => return Err(format!("unknown marshal type {:?} at byte {}", t as char, self.pos - 1)),
        })
    }
}

/// Parses every top-level value in the file (RMXP saves are a series of Marshal dumps).
pub fn load_all(b: &[u8]) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 2 <= b.len() {
        if b[pos] != 4 || b[pos + 1] != 8 {
            break;
        }
        let mut r = Reader { b, pos: pos + 2, syms: Vec::new(), objs: Vec::new(), depth: 0 };
        out.push(r.value()?);
        pos = r.pos;
    }
    if out.is_empty() {
        return Err("not a Ruby Marshal file".into());
    }
    Ok(out)
}

/// Debug view of a value's shape, a few levels deep.
pub fn outline(v: &Value, depth: usize, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    match v {
        Value::Object(c, iv) => {
            out.push_str(&format!("{c}\n"));
            if depth > 0 {
                let mut keys: Vec<_> = iv.keys().collect();
                keys.sort();
                for k in keys {
                    out.push_str(&format!("{pad}  {k} = "));
                    outline(&iv[k], depth - 1, indent + 2, out);
                }
            }
        }
        Value::Hash(h) => {
            out.push_str(&format!("Hash({})\n", h.len()));
            if depth > 0 {
                for (k, val) in h.iter().take(60) {
                    out.push_str(&format!("{pad}  [{}] = ", k.str().unwrap_or_else(|| format!("{k:?}"))));
                    outline(val, depth - 1, indent + 2, out);
                }
            }
        }
        Value::Array(a) => {
            out.push_str(&format!("Array({})\n", a.len()));
            if depth > 0 {
                for (i, x) in a.iter().enumerate().take(3) {
                    out.push_str(&format!("{pad}  [{i}] = "));
                    outline(x, depth - 1, indent + 2, out);
                }
            }
        }
        Value::Str(s) => out.push_str(&format!("{:?}\n", String::from_utf8_lossy(s).chars().take(40).collect::<String>())),
        Value::Sym(s) => out.push_str(&format!(":{s}\n")),
        other => out.push_str(&format!("{other:?}\n")),
    }
}
