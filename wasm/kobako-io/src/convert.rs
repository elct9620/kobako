//! The implicit conversions CRuby's `object.c` makes for every IO: a value
//! stands for a String, an Integer, an IO, or an Array through the method
//! that names the conversion, asked only when the value answers it.

use beni::prelude::*;
use beni::{Error, Float, Integer, IntoValue, Mrb, RArray, RString, Symbol, TryConvert, Value};

use crate::errno;

/// An Array's elements, its length asked at each step as CRuby's C loops ask
/// `RARRAY_LEN`, so one an element's own conversion shortens ends there.
pub(crate) struct LiveElements<'a> {
    mrb: &'a Mrb,
    array: RArray,
    index: usize,
}

impl<'a> LiveElements<'a> {
    pub(crate) fn new(mrb: &'a Mrb, array: RArray) -> Self {
        Self {
            mrb,
            array,
            index: 0,
        }
    }
}

impl Iterator for LiveElements<'_> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        if self.index >= self.array.len() {
            return None;
        }
        let element = self.array.entry(self.mrb, self.index.cast_signed()).ok()?;
        self.index += 1;
        Some(element)
    }
}

/// Whether `value` answers `method`, as `respond_to?` does.
pub(crate) fn responds_to(mrb: &Mrb, value: Value, method: &str) -> Result<bool, Error> {
    let name = Symbol::new(mrb, method)?.as_value();
    value.funcall(mrb, c"respond_to?", [name])
}

/// What `value.method` answers when `value` answers `method`, `None` when it
/// does not, as CRuby's `rb_check_funcall` reads it.
pub(crate) fn check_funcall(
    mrb: &Mrb,
    value: Value,
    method: &core::ffi::CStr,
) -> Result<Option<Value>, Error> {
    let name = method.to_str().expect("a method name is ASCII");
    if !responds_to(mrb, value, name)? {
        return Ok(None);
    }
    value.funcall(mrb, method, ()).map(Some)
}

/// `value` as CRuby's `rb_check_string_type` takes it: a String, or what its
/// `to_str` answers, `None` for a value with no `to_str` or whose `to_str`
/// answers `nil`; any other answer raises `TypeError`.
pub(crate) fn check_string_type(mrb: &Mrb, value: Value) -> Result<Option<RString>, Error> {
    if let Some(string) = RString::from_value(value) {
        return Ok(Some(string));
    }
    match check_funcall(mrb, value, c"to_str")?.filter(|string| !string.is_nil()) {
        None => Ok(None),
        Some(string) => RString::from_value(string)
            .map(Some)
            .ok_or_else(|| errno::type_error(mrb, value)),
    }
}

/// `value` as CRuby's `rb_check_array_type` takes it: an Array, or what its
/// `to_ary` answers, by the rule `check_string_type` reads a String by. Only
/// a `to_ary` the guest defines is asked: a proxy for a host object claims to
/// answer every name, and asking it would call the host.
pub(crate) fn check_array_type(mrb: &Mrb, value: Value) -> Result<Option<RArray>, Error> {
    if let Some(array) = RArray::from_value(value) {
        return Ok(Some(array));
    }
    if !value.respond_to(mrb, c"to_ary") {
        return Ok(None);
    }
    check_funcall(mrb, value, c"to_ary")?
        .filter(|array| !array.is_nil())
        .map(|array| RArray::try_convert(array, mrb))
        .transpose()
}

/// `value` as CRuby's `StringValue` takes it: a String, or what its `to_str`
/// answers; anything else raises `TypeError`.
pub(crate) fn string_value_of(mrb: &Mrb, value: Value) -> Result<RString, Error> {
    check_string_type(mrb, value)?.ok_or_else(|| errno::type_error(mrb, value))
}

/// The bytes of `value` as CRuby's `StringValue` takes it.
pub(crate) fn string_bytes_of(mrb: &Mrb, value: Value) -> Result<Vec<u8>, Error> {
    Ok(bytes_of(mrb, string_value_of(mrb, value)?))
}

/// The bytes of `value` as `StringValueCStr` takes them: a NUL inside raises
/// `ArgumentError`.
pub(crate) fn cstr_bytes_of(mrb: &Mrb, value: Value) -> Result<Vec<u8>, Error> {
    Ok(string_value_of(mrb, value)?.to_c_string(mrb)?.into_bytes())
}

/// The bytes `string` holds, copied out of the VM.
pub(crate) fn bytes_of(mrb: &Mrb, string: RString) -> Vec<u8> {
    // SAFETY: the bytes are copied out before any other mruby call.
    unsafe { string.as_slice(mrb) }.to_vec()
}

/// `value` as text, as CRuby's `rb_obj_as_string` renders what `IO#write`
/// and `puts` take: a String as itself, anything else by its `to_s`, and its
/// default description when that answers no String.
pub(crate) fn obj_as_string(mrb: &Mrb, value: Value) -> Result<RString, Error> {
    if let Some(string) = RString::from_value(value) {
        return Ok(string);
    }
    let text = value.funcall::<_, _, Value>(mrb, c"to_s", ())?;
    match RString::from_value(text) {
        Some(text) => Ok(text),
        None => value.any_to_s(mrb),
    }
}

/// The bytes of `value` as `rb_obj_as_string` renders it.
pub(crate) fn obj_as_bytes(mrb: &Mrb, value: Value) -> Result<Vec<u8>, Error> {
    Ok(bytes_of(mrb, obj_as_string(mrb, value)?))
}

/// The Integer `obj` stands for, as CRuby's `rb_num2long` reads it: an
/// Integer as itself, a Float truncated, NaN, an infinity, or a Float past
/// what an Integer holds raising `RangeError`, and anything else through its
/// `to_int`, as `rb_to_int` asks; one with no `to_int`, or whose `to_int`
/// answers no Integer, raises the `TypeError` mruby's own coercion words.
pub(crate) fn to_int(mrb: &Mrb, obj: Value) -> Result<Integer, Error> {
    if let Some(int) = Integer::from_value(obj) {
        return Ok(int);
    }
    if let Some(float) = Float::from_value(obj).map(Float::to_f64) {
        // `i64::MIN as f64` is exactly -2⁶³, and `i64::MAX as f64` rounds up
        // to 2⁶³, the first value past it.
        if float >= i64::MIN as f64 && float < i64::MAX as f64 {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "no conversion from a float is fallible in std; the range check above \
                          keeps the whole part an i64"
            )]
            let whole = float.trunc() as i64;
            return Integer::try_convert(whole.into_value(mrb), mrb);
        }
        let text = obj
            .funcall::<_, _, Value>(mrb, c"to_s", ())?
            .to_r_string(mrb)?
            .to_string(mrb)?;
        return Err(crate::errno::to_error(
            mrb,
            mrb.exception_range_error(),
            &format!("float {text} out of range of integer"),
        ));
    }
    if !obj.is_nil()
        && let Some(int) = check_funcall(mrb, obj, c"to_int")?.and_then(Integer::from_value)
    {
        return Ok(int);
    }
    Integer::try_convert(obj, mrb)
}

/// `value` as CRuby's `NUM2INT` reads it: `rb_to_int`'s Integer, past C's
/// `int` raising `RangeError` too big above and too small below. It answers
/// the Integer mruby holds as a C `int`.
pub(crate) fn num2int(mrb: &Mrb, value: Value) -> Result<i32, Error> {
    let number = to_int(mrb, value)?.to_i64(mrb)?;
    i32::try_from(number).map_err(|_| out_of_range(mrb, number, "int"))
}

/// `value` as CRuby's `NIL_P(value) ? 0 : NUM2INT(value)` reads an optional
/// int, `nil` or none being 0.
pub(crate) fn num2int_or_zero(mrb: &Mrb, value: Option<Value>) -> Result<i32, Error> {
    match value.filter(|value| !value.is_nil()) {
        Some(value) => num2int(mrb, value),
        None => Ok(0),
    }
}

/// The `RangeError` for `number`, which a C `c_type` does not hold, as
/// CRuby's `check_int` and `rb_num2uint` word it. A C integer's range spans
/// zero, so a number past it is too big when positive, too small when not.
pub(crate) fn out_of_range(mrb: &Mrb, number: i64, c_type: &str) -> Error {
    let side = if number > 0 { "big" } else { "small" };
    errno::to_error(
        mrb,
        mrb.exception_range_error(),
        &format!("integer {number} too {side} to convert to '{c_type}'"),
    )
}
