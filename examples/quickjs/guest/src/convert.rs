//! JavaScript values to and from the MessagePack the wire carries.
//!
//! Each direction makes the other side's form once, with no value tree
//! between: a write walks JavaScript values straight into an `Encoder`, and
//! a read builds JavaScript values straight from the bytes through a
//! `Visitor`, as the mruby guest does.
//!
//! The mapping follows what a Ruby-to-JavaScript bridge such as mini_racer
//! does: a Ruby Symbol and a Hash key arrive as JavaScript strings, and a
//! JavaScript number with no fractional part leaves as an Integer. A
//! Handle crosses as the proxy the prelude builds for it, and reads back
//! as the same id.

use std::cell::RefCell;
use std::result::Result as StdResult;

use kobako_codec::msgpack::{
    Decoder, Encoder, Error as WireError, MAX_NESTING_DEPTH, MapAccess, SeqAccess, Visitor,
};
use rquickjs::{
    Array, ArrayBuffer, BigInt, Ctx, Exception, Function, Object, Result, String as JsString,
    Symbol, TypedArray, Value as JsValue,
};

/// Integers past this magnitude lose precision as a JavaScript number, so
/// they cross as a BigInt instead.
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// Why a read stopped: the bytes were not a payload this guest reads, or
/// JavaScript threw while the values were being made.
pub(crate) enum ReadError {
    Wire(WireError),
    Js(rquickjs::Error),
}

/// What a conversion needs from the prelude: the key a Handle proxy answers
/// its id under, and the factory that builds one.
pub(crate) struct Bridge<'js> {
    pub(crate) handle_key: Symbol<'js>,
    pub(crate) handle: Function<'js>,
}

impl<'js> Bridge<'js> {
    /// One JavaScript value as a sole payload value, written after what
    /// `message` holds. A value with no wire form, such as a function,
    /// throws a `TypeError` the script can catch.
    pub(crate) fn encode(
        &self,
        ctx: &Ctx<'js>,
        value: &JsValue<'js>,
        message: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let mut encoder = Encoder::from(message);
        self.write(ctx, &mut encoder, value, 0)?;
        Ok(encoder.into_bytes())
    }

    /// A Call's `[args, kwargs]` frame, written after what `message` holds.
    /// Each keyword's name rides as a Symbol, as Ruby keywords do.
    pub(crate) fn encode_call(
        &self,
        ctx: &Ctx<'js>,
        args: &Array<'js>,
        kwargs: &JsValue<'js>,
        message: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let keywords = match kwargs.as_object() {
            Some(object) => properties(object)?,
            None => Vec::new(),
        };
        let mut encoder = Encoder::from(message);
        wire(ctx, encoder.write_array_len(2))?;
        wire(ctx, encoder.write_array_len(args.len()))?;
        for arg in args.iter::<JsValue>() {
            self.write(ctx, &mut encoder, &arg?, 0)?;
        }
        wire(ctx, encoder.write_map_len(keywords.len()))?;
        for (name, value) in &keywords {
            wire(ctx, encoder.write_sym(name))?;
            self.write(ctx, &mut encoder, value, 0)?;
        }
        Ok(encoder.into_bytes())
    }

    /// Write `value` and everything inside it, or throw at the first value
    /// with no wire form, a collection nested past `MAX_NESTING_DEPTH`
    /// included.
    fn write(
        &self,
        ctx: &Ctx<'js>,
        encoder: &mut Encoder,
        value: &JsValue<'js>,
        depth: usize,
    ) -> Result<()> {
        if depth > MAX_NESTING_DEPTH {
            return Err(Exception::throw_range(
                ctx,
                "value nests too deeply to cross to the host",
            ));
        }
        if value.is_undefined() || value.is_null() {
            return wire(ctx, encoder.write_nil());
        }
        if let Some(flag) = value.as_bool() {
            return wire(ctx, encoder.write_bool(flag));
        }
        if let Some(int) = value.as_int() {
            return wire(ctx, encoder.write_sint(int.into()));
        }
        if let Some(float) = value.as_float() {
            // A JavaScript number has no integer type of its own, so one with
            // no fractional part that a double holds exactly crosses as an
            // Integer.
            return wire(
                ctx,
                if float.fract() == 0.0 && float.abs() <= MAX_SAFE_INTEGER as f64 {
                    encoder.write_sint(float as i64)
                } else {
                    encoder.write_f64(float)
                },
            );
        }
        if let Some(text) = value.as_string() {
            return wire(ctx, encoder.write_str(&text.to_string()?));
        }
        if let Some(big) = value.as_big_int() {
            return wire(ctx, encoder.write_sint(big.clone().to_i64()?));
        }
        if let Some(symbol) = value.as_symbol() {
            let name: Option<String> = symbol.description()?.get()?;
            return wire(ctx, encoder.write_sym(&name.unwrap_or_default()));
        }
        if value.is_function() {
            return Err(Exception::throw_type(
                ctx,
                "a function cannot cross to the host",
            ));
        }
        let Some(object) = value.as_object() else {
            let kind = value.type_name();
            return Err(Exception::throw_type(
                ctx,
                &format!("a {kind} cannot cross to the host"),
            ));
        };
        let id: JsValue = object.get(self.handle_key.clone())?;
        if let Some(id) = id.as_number() {
            return wire(ctx, encoder.write_handle(id as u32));
        }
        if let Some(bytes) = bytes_of(value) {
            return wire(ctx, encoder.write_bin(&bytes));
        }
        if let Some(array) = object.as_array() {
            wire(ctx, encoder.write_array_len(array.len()))?;
            for item in array.iter::<JsValue>() {
                self.write(ctx, encoder, &item?, depth + 1)?;
            }
            return Ok(());
        }
        let pairs = properties(object)?;
        wire(ctx, encoder.write_map_len(pairs.len()))?;
        for (key, item) in &pairs {
            wire(ctx, encoder.write_str(key))?;
            self.write(ctx, encoder, item, depth + 1)?;
        }
        Ok(())
    }

    /// The one value `bytes` hold, as JavaScript sees it.
    pub(crate) fn decode(
        &self,
        ctx: &Ctx<'js>,
        bytes: &[u8],
    ) -> StdResult<JsValue<'js>, ReadError> {
        let js_error = RefCell::new(None);
        let read = read_one(bytes, self.reader(ctx, &js_error));
        settle(read, js_error)
    }

    /// The elements of an array payload, as a block's arguments arrive.
    pub(crate) fn decode_elements(
        &self,
        ctx: &Ctx<'js>,
        bytes: &[u8],
    ) -> StdResult<Vec<JsValue<'js>>, ReadError> {
        let js_error = RefCell::new(None);
        let read = read_one(bytes, Elements(self.reader(ctx, &js_error)));
        settle(read, js_error)
    }

    /// A Run's `[args, kwargs]` frame: the positional arguments, and the
    /// keywords as one object when there are any.
    pub(crate) fn decode_arguments(
        &self,
        ctx: &Ctx<'js>,
        bytes: &[u8],
    ) -> StdResult<(Vec<JsValue<'js>>, Option<Object<'js>>), ReadError> {
        let js_error = RefCell::new(None);
        let read = read_one(bytes, Frame(self.reader(ctx, &js_error)));
        settle(read, js_error)
    }

    fn reader<'a>(
        &'a self,
        ctx: &'a Ctx<'js>,
        js_error: &'a RefCell<Option<rquickjs::Error>>,
    ) -> Reader<'a, 'js> {
        Reader {
            ctx,
            bridge: self,
            js_error,
        }
    }
}

/// The one value `bytes` hold, refusing any bytes after it.
fn read_one<V: Visitor>(bytes: &[u8], visitor: V) -> StdResult<V::Value, WireError> {
    let mut decoder = Decoder::new(bytes);
    let value = decoder.read(visitor)?;
    decoder.end()?;
    Ok(value)
}

/// A read's result, blaming what JavaScript threw before the codec's own
/// refusal, since a throw stops the read with a refusal of its own.
fn settle<T>(
    read: StdResult<T, WireError>,
    js_error: RefCell<Option<rquickjs::Error>>,
) -> StdResult<T, ReadError> {
    match (read, js_error.into_inner()) {
        (_, Some(err)) => Err(ReadError::Js(err)),
        (Ok(value), None) => Ok(value),
        (Err(err), None) => Err(ReadError::Wire(err)),
    }
}

/// Makes JavaScript values straight from the wire bytes. What JavaScript
/// throws on the way is kept aside, since a visitor answers in the codec's
/// errors alone.
#[derive(Clone, Copy)]
struct Reader<'a, 'js> {
    ctx: &'a Ctx<'js>,
    bridge: &'a Bridge<'js>,
    js_error: &'a RefCell<Option<rquickjs::Error>>,
}

impl<'js> Reader<'_, 'js> {
    fn js<T>(self, result: Result<T>) -> StdResult<T, WireError> {
        result.map_err(|err| {
            self.js_error.borrow_mut().get_or_insert(err);
            WireError::Malformed("JavaScript threw while reading the payload")
        })
    }

    fn text(self, text: &str) -> StdResult<JsValue<'js>, WireError> {
        self.js(JsString::from_str(self.ctx.clone(), text).map(JsString::into_value))
    }

    fn integer(self, int: i64) -> StdResult<JsValue<'js>, WireError> {
        if (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&int) {
            Ok(JsValue::new_number(self.ctx.clone(), int as f64))
        } else {
            self.js(BigInt::from_i64(self.ctx.clone(), int).map(BigInt::into_value))
        }
    }
}

impl<'js> Visitor for Reader<'_, 'js> {
    type Value = JsValue<'js>;

    fn visit_unit(self) -> StdResult<JsValue<'js>, WireError> {
        Ok(JsValue::new_null(self.ctx.clone()))
    }
    fn visit_bool(self, value: bool) -> StdResult<JsValue<'js>, WireError> {
        Ok(JsValue::new_bool(self.ctx.clone(), value))
    }
    fn visit_i64(self, value: i64) -> StdResult<JsValue<'js>, WireError> {
        self.integer(value)
    }
    fn visit_u64(self, value: u64) -> StdResult<JsValue<'js>, WireError> {
        // Every integer the decoder hands here is past `i64::MAX`.
        Ok(JsValue::new_float(self.ctx.clone(), value as f64))
    }
    fn visit_f64(self, value: f64) -> StdResult<JsValue<'js>, WireError> {
        Ok(JsValue::new_float(self.ctx.clone(), value))
    }
    fn visit_str(self, text: &str) -> StdResult<JsValue<'js>, WireError> {
        self.text(text)
    }
    fn visit_bytes(self, bytes: &[u8]) -> StdResult<JsValue<'js>, WireError> {
        self.js(TypedArray::<u8>::new(self.ctx.clone(), bytes.to_vec()).map(|a| a.into_value()))
    }
    fn visit_sym(self, name: &str) -> StdResult<JsValue<'js>, WireError> {
        self.text(name)
    }
    fn visit_handle(self, id: u32) -> StdResult<JsValue<'js>, WireError> {
        self.js(self.bridge.handle.call((id,)))
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> StdResult<JsValue<'js>, WireError> {
        let array = self.js(Array::new(self.ctx.clone()))?;
        let mut index = 0;
        while let Some(item) = seq.next_element_seed(self)? {
            self.js(array.set(index, item))?;
            index += 1;
        }
        Ok(array.into_value())
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> StdResult<JsValue<'js>, WireError> {
        let object = self.js(Object::new(self.ctx.clone()))?;
        while let Some(key) = map.next_key_seed(Key(self))? {
            let item = map.next_value_seed(self)?;
            self.js(object.set(key, item))?;
        }
        Ok(object.into_value())
    }
}

/// An object key: JavaScript keys are strings, so a Ruby Symbol or Integer
/// key reads as its name, and any other key throws.
struct Key<'a, 'js>(Reader<'a, 'js>);

impl Key<'_, '_> {
    fn refuse(self) -> StdResult<String, WireError> {
        let err = Exception::throw_type(
            self.0.ctx,
            "a Hash key must be a String, Symbol, or Integer",
        );
        self.0.js(Err(err))
    }
}

impl Visitor for Key<'_, '_> {
    type Value = String;

    fn visit_str(self, text: &str) -> StdResult<String, WireError> {
        Ok(text.to_owned())
    }
    fn visit_sym(self, name: &str) -> StdResult<String, WireError> {
        Ok(name.to_owned())
    }
    fn visit_i64(self, value: i64) -> StdResult<String, WireError> {
        Ok(value.to_string())
    }
    fn visit_u64(self, value: u64) -> StdResult<String, WireError> {
        Ok(value.to_string())
    }
    fn visit_unit(self) -> StdResult<String, WireError> {
        self.refuse()
    }
    fn visit_bool(self, _: bool) -> StdResult<String, WireError> {
        self.refuse()
    }
    fn visit_f64(self, _: f64) -> StdResult<String, WireError> {
        self.refuse()
    }
    fn visit_bytes(self, _: &[u8]) -> StdResult<String, WireError> {
        self.refuse()
    }
    fn visit_handle(self, _: u32) -> StdResult<String, WireError> {
        self.refuse()
    }
    fn visit_seq<A: SeqAccess>(self, _: A) -> StdResult<String, WireError> {
        self.refuse()
    }
    fn visit_map<A: MapAccess>(self, _: A) -> StdResult<String, WireError> {
        self.refuse()
    }
}

/// The elements of an array payload, building no array to hold them.
struct Elements<'a, 'js>(Reader<'a, 'js>);

impl<'js> Visitor for Elements<'_, 'js> {
    type Value = Vec<JsValue<'js>>;

    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> StdResult<Vec<JsValue<'js>>, WireError> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self.0)? {
            items.push(item);
        }
        Ok(items)
    }
}

/// A Run's `[args, kwargs]` frame. A third element is the decoder's to
/// refuse, as it refuses any element a visitor leaves unread.
struct Frame<'a, 'js>(Reader<'a, 'js>);

impl<'js> Visitor for Frame<'_, 'js> {
    type Value = (Vec<JsValue<'js>>, Option<Object<'js>>);

    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> StdResult<Self::Value, WireError> {
        const ARITY: WireError = WireError::Malformed(
            "an invocation payload must be a 2-element array of args and kwargs",
        );
        let args = seq.next_element_seed(Elements(self.0))?.ok_or(ARITY)?;
        let kwargs = seq.next_element_seed(Keywords(self.0))?.ok_or(ARITY)?;
        Ok((args, kwargs))
    }
}

/// The keywords of a Run, whose names the wire carries as Symbols; none
/// at all is no object.
struct Keywords<'a, 'js>(Reader<'a, 'js>);

impl<'js> Visitor for Keywords<'_, 'js> {
    type Value = Option<Object<'js>>;

    fn visit_map<A: MapAccess>(self, mut map: A) -> StdResult<Option<Object<'js>>, WireError> {
        let reader = self.0;
        let mut object = None;
        while let Some(name) = map.next_key_seed(Name)? {
            let item = map.next_value_seed(reader)?;
            let target = match &object {
                Some(target) => target,
                None => object.insert(reader.js(Object::new(reader.ctx.clone()))?),
            };
            reader.js(target.set(name, item))?;
        }
        Ok(object)
    }
}

/// A keyword's name, which the wire carries as a Symbol and nothing else.
struct Name;

impl Visitor for Name {
    type Value = String;

    fn visit_sym(self, name: &str) -> StdResult<String, WireError> {
        Ok(name.to_owned())
    }
}

/// An object's own enumerable properties, read before any is written so a
/// map's length is known.
fn properties<'js>(object: &Object<'js>) -> Result<Vec<(String, JsValue<'js>)>> {
    object.props::<String, JsValue>().collect()
}

/// A write the encoder refused, thrown as the `RangeError` a script can
/// catch.
fn wire<T>(ctx: &Ctx<'_>, result: StdResult<T, WireError>) -> Result<T> {
    result.map_err(|err| Exception::throw_range(ctx, &format!("cannot cross to the host: {err}")))
}

/// The bytes of a Uint8Array or an ArrayBuffer.
pub(crate) fn bytes_of(value: &JsValue<'_>) -> Option<Vec<u8>> {
    if let Ok(array) = TypedArray::<u8>::from_value(value.clone()) {
        // SAFETY: the slice is copied before any JavaScript runs again.
        return unsafe { array.as_bytes() }.map(<[u8]>::to_vec);
    }
    let buffer = ArrayBuffer::from_value(value.clone())?;
    // SAFETY: as above.
    unsafe { buffer.as_bytes() }.map(<[u8]>::to_vec)
}
