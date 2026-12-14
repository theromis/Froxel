//! Math, array, and string functions for scripts beyond the first set in
//! `execute`.
//!
//! Numbers may be integers or floats. `min`, `max`, `clamp`, and `pow` keep
//! an integer result when every argument is an integer.

use rhai::{Array, Dynamic, Engine, EvalAltResult, ImmutableString, FLOAT, INT};

use super::{runtime, MAX_ARRAY};

type Fallible<T> = Result<T, Box<EvalAltResult>>;

pub(super) fn register(engine: &mut Engine) {
    strings(engine);
    engine.register_fn("PI", || std::f64::consts::PI);
    engine.register_fn("to_float", |value: FLOAT| value);
    engine.register_fn("to_int", |value: INT| value);

    engine.register_fn("sqrt", |value: Dynamic| -> Fallible<FLOAT> {
        let value = float(&value, "sqrt")?;
        if value < 0.0 {
            return Err(runtime("sqrt of a negative number"));
        }
        Ok(value.sqrt())
    });
    engine.register_fn("tan", |value: Dynamic| -> Fallible<FLOAT> {
        Ok(float(&value, "tan")?.tan())
    });
    engine.register_fn("atan", |value: Dynamic| -> Fallible<FLOAT> {
        Ok(float(&value, "atan")?.atan())
    });
    engine.register_fn("atan", |y: Dynamic, x: Dynamic| -> Fallible<FLOAT> {
        Ok(float(&y, "atan")?.atan2(float(&x, "atan")?))
    });
    engine.register_fn("atan2", |y: Dynamic, x: Dynamic| -> Fallible<FLOAT> {
        Ok(float(&y, "atan2")?.atan2(float(&x, "atan2")?))
    });
    engine.register_fn("asin", |value: Dynamic| -> Fallible<FLOAT> {
        unit(float(&value, "asin")?, "asin").map(FLOAT::asin)
    });
    engine.register_fn("acos", |value: Dynamic| -> Fallible<FLOAT> {
        unit(float(&value, "acos")?, "acos").map(FLOAT::acos)
    });
    // The float forms of these are registered in `execute`.
    engine.register_fn("sin", |value: INT| (value as FLOAT).sin());
    engine.register_fn("cos", |value: INT| (value as FLOAT).cos());
    engine.register_fn("floor", |value: INT| value);
    engine.register_fn("ceil", |value: FLOAT| value.ceil());
    engine.register_fn("ceil", |value: INT| value);
    engine.register_fn("round", |value: FLOAT| value.round());
    engine.register_fn("round", |value: INT| value);

    engine.register_fn("min", |a: Dynamic, b: Dynamic| -> Fallible<Dynamic> {
        pair(&a, &b, "min", |a, b| a.min(b), |a, b| a.min(b))
    });
    engine.register_fn("max", |a: Dynamic, b: Dynamic| -> Fallible<Dynamic> {
        pair(&a, &b, "max", |a, b| a.max(b), |a, b| a.max(b))
    });
    engine.register_fn(
        "clamp",
        |value: Dynamic, lo: Dynamic, hi: Dynamic| -> Fallible<Dynamic> {
            if let (Ok(v), Ok(l), Ok(h)) = (value.as_int(), lo.as_int(), hi.as_int()) {
                if l > h {
                    return Err(runtime("clamp range is empty"));
                }
                return Ok(Dynamic::from_int(v.clamp(l, h)));
            }
            let (v, l, h) = (
                float(&value, "clamp")?,
                float(&lo, "clamp")?,
                float(&hi, "clamp")?,
            );
            if l.partial_cmp(&(h)).is_none_or(|order| order.is_gt()) {
                return Err(runtime("clamp range is empty"));
            }
            Ok(Dynamic::from_float(v.clamp(l, h)))
        },
    );
    engine.register_fn("pow", |base: Dynamic, exp: Dynamic| -> Fallible<Dynamic> {
        if let (Ok(b), Ok(e)) = (base.as_int(), exp.as_int()) {
            if e >= 0 {
                let e = u32::try_from(e).map_err(|_| runtime("pow overflows an integer"))?;
                return b
                    .checked_pow(e)
                    .map(Dynamic::from_int)
                    .ok_or_else(|| runtime("pow overflows an integer"));
            }
        }
        Ok(Dynamic::from_float(
            float(&base, "pow")?.powf(float(&exp, "pow")?),
        ))
    });

    engine.register_fn(
        "push",
        |array: &mut Array, value: Dynamic| -> Fallible<()> {
            grow(array)?;
            array.push(value);
            Ok(())
        },
    );
    engine.register_fn("pop", |array: &mut Array| {
        array.pop().unwrap_or(Dynamic::UNIT)
    });
    engine.register_fn(
        "insert",
        |array: &mut Array, index: INT, value: Dynamic| -> Fallible<()> {
            grow(array)?;
            array.insert(position(array.len(), index), value);
            Ok(())
        },
    );
    engine.register_fn("remove", |array: &mut Array, index: INT| {
        let len = array.len() as INT;
        let index = if index < 0 { index + len } else { index };
        if (0..len).contains(&index) {
            array.remove(index as usize)
        } else {
            Dynamic::UNIT
        }
    });
}

/// `range(from, to, step)`: `from` up to `to`, `to` excluded, by `step`; a
/// negative step counts down.
#[derive(Clone)]
pub(super) struct StepRange {
    from: INT,
    to: INT,
    step: INT,
}

impl Iterator for StepRange {
    type Item = INT;

    fn next(&mut self) -> Option<INT> {
        let more = if self.step > 0 {
            self.from < self.to
        } else {
            self.from > self.to
        };
        if !more {
            return None;
        }
        let value = self.from;
        self.from = self.from.checked_add(self.step).unwrap_or(self.to);
        Some(value)
    }
}

/// Loops over integer ranges: `a..b`, `a..=b`, `range(a, b)`, and
/// `range(a, b, step)`. Rhai builds `a..=b` as an inclusive range, which
/// needs its own iterator.
pub(super) fn ranges(engine: &mut Engine) {
    engine.register_iterator::<std::ops::Range<INT>>();
    engine.register_iterator::<std::ops::RangeInclusive<INT>>();
    engine.register_iterator::<StepRange>();
    engine.register_fn("range", |from: INT, to: INT| from..to);
    engine.register_fn(
        "range",
        |from: INT, to: INT, step: INT| -> Fallible<StepRange> {
            if step == 0 {
                return Err(runtime("range step must not be 0"));
            }
            Ok(StepRange { from, to, step })
        },
    );
}

fn unit(value: FLOAT, function: &str) -> Fallible<FLOAT> {
    if !(-1.0..=1.0).contains(&value) {
        return Err(runtime(format!("{function} expects a number in -1..=1")));
    }
    Ok(value)
}

fn float(value: &Dynamic, function: &str) -> Fallible<FLOAT> {
    value
        .as_float()
        .or_else(|_| value.as_int().map(|int| int as FLOAT))
        .map_err(|_| runtime(format!("{function} expects numbers")))
}

fn pair(
    a: &Dynamic,
    b: &Dynamic,
    function: &str,
    ints: fn(INT, INT) -> INT,
    floats: fn(FLOAT, FLOAT) -> FLOAT,
) -> Fallible<Dynamic> {
    if let (Ok(a), Ok(b)) = (a.as_int(), b.as_int()) {
        return Ok(Dynamic::from_int(ints(a, b)));
    }
    Ok(Dynamic::from_float(floats(
        float(a, function)?,
        float(b, function)?,
    )))
}

fn grow(array: &Array) -> Fallible<()> {
    if array.len() >= MAX_ARRAY {
        return Err(runtime(format!(
            "an array holds at most {MAX_ARRAY} entries"
        )));
    }
    Ok(())
}

/// Where `insert` puts a value: a negative index counts from the end, and an
/// index past either end clamps to it.
fn position(len: usize, index: INT) -> usize {
    let len = len as INT;
    let index = if index < 0 { index + len } else { index };
    index.clamp(0, len) as usize
}

/// `to_string`, `len`, and `+` and `+=` between a string and a number or a
/// bool, so `"ledge_" + 4` names a marker. A float prints as string
/// interpolation prints it (`1.0`, `2.5`).
fn strings(engine: &mut Engine) {
    fn float_text(value: FLOAT) -> String {
        Dynamic::from_float(value).to_string()
    }
    engine.register_fn("to_string", |value: INT| value.to_string());
    engine.register_fn("to_string", float_text);
    engine.register_fn("to_string", |value: bool| value.to_string());
    engine.register_fn("to_string", |value: char| value.to_string());
    engine.register_fn("to_string", |value: ImmutableString| value);
    engine.register_fn("len", |text: &mut ImmutableString| {
        text.chars().count() as INT
    });
    engine.register_fn("+", |text: ImmutableString, value: INT| {
        format!("{text}{value}")
    });
    engine.register_fn("+", |value: INT, text: ImmutableString| {
        format!("{value}{text}")
    });
    engine.register_fn("+", |text: ImmutableString, value: FLOAT| {
        format!("{text}{}", float_text(value))
    });
    engine.register_fn("+", |value: FLOAT, text: ImmutableString| {
        format!("{}{text}", float_text(value))
    });
    engine.register_fn("+", |text: ImmutableString, value: bool| {
        format!("{text}{value}")
    });
    engine.register_fn("+", |value: bool, text: ImmutableString| {
        format!("{value}{text}")
    });
    engine.register_fn("+=", |text: &mut ImmutableString, value: INT| {
        *text = format!("{text}{value}").into();
    });
    engine.register_fn("+=", |text: &mut ImmutableString, value: FLOAT| {
        *text = format!("{text}{}", float_text(value)).into();
    });
    engine.register_fn("+=", |text: &mut ImmutableString, value: bool| {
        *text = format!("{text}{value}").into();
    });
}
