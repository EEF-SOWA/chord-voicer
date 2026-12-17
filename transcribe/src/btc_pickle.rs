//! Reader for the legacy, non-zip format emitted by `torch.save`.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Debug)]
pub(crate) struct TensorData {
    pub shape: Vec<usize>,
    pub values: Vec<f32>,
}

#[derive(Clone, Debug)]
enum Value {
    None,
    Bool,
    Int(i64),
    Float(f64),
    String(String),
    Bytes(Vec<u8>),
    Tuple(Vec<Value>),
    List(Rc<RefCell<Vec<Value>>>),
    Dict(Rc<RefCell<Vec<(Value, Value)>>>),
    Global(String, String),
    DType(String),
    ArrayPlaceholder,
    Array {
        shape: Vec<usize>,
        values: Vec<f32>,
    },
    Storage {
        key: String,
        count: usize,
        kind: String,
    },
    Tensor {
        key: String,
        count: usize,
        offset: usize,
        shape: Vec<usize>,
        stride: Vec<usize>,
        kind: String,
    },
    Mark,
}

pub(crate) fn load_legacy(bytes: &[u8]) -> Result<HashMap<String, TensorData>, String> {
    let (magic, mut pos) = parse(bytes, 0)?;
    let (version, next) = parse(bytes, pos)?;
    pos = next;
    let (_sys_info, next) = parse(bytes, pos)?;
    pos = next;
    if !matches!(version, Value::Int(1001)) {
        return Err("unsupported torch legacy serialization version".into());
    }
    let (checkpoint, next) = parse(bytes, pos)?;
    pos = next;
    let (storage_keys, next) = parse(bytes, pos)?;
    pos = next;

    let Some(checkpoint) = dict_entries(&checkpoint) else {
        return Err("checkpoint pickle is not a dict".into());
    };
    let mut tensors = HashMap::new();
    let mut embedded = HashMap::new();
    let mut storages = HashMap::<String, (usize, String)>::new();
    for (name, value) in checkpoint {
        let name = as_string(&name).ok_or("checkpoint key is not a string")?;
        if name == "model" {
            let entries = dict_entries(&value).ok_or("checkpoint model is not a dict")?;
            for (key, value) in entries {
                let key = as_string(&key).ok_or("model tensor name is not a string")?;
                if let Value::Tensor {
                    key: storage,
                    count,
                    kind,
                    ..
                } = &value
                {
                    storages.insert(storage.clone(), (*count, kind.clone()));
                }
                if matches!(value, Value::Tensor { .. }) {
                    tensors.insert(key, value);
                }
            }
        } else if matches!(value, Value::Tensor { .. }) {
            if let Value::Tensor {
                key, count, kind, ..
            } = &value
            {
                storages.insert(key.clone(), (*count, kind.clone()));
            }
            tensors.insert(name, value);
        } else if let Value::Array { shape, values } = value {
            embedded.insert(name, TensorData { shape, values });
        } else if let Value::Float(value) = value {
            embedded.insert(
                name,
                TensorData {
                    shape: Vec::new(),
                    values: vec![value as f32],
                },
            );
        }
    }

    let keys = list_or_tuple(&storage_keys).ok_or("storage keys pickle is not a list")?;
    let mut raw = HashMap::<String, Vec<f32>>::new();
    for key in keys {
        let key = as_string(&key).ok_or("storage key is not a string")?;
        let (expected_count, kind) = storages
            .get(&key)
            .ok_or_else(|| format!("storage {key} is not referenced by a tensor"))?;
        let count = read_u64(bytes, &mut pos)? as usize;
        if count < *expected_count {
            return Err(format!("storage {key} is shorter than its tensor view"));
        }
        let width = match kind.as_str() {
            "FloatStorage" => 4,
            "DoubleStorage" => 8,
            other => return Err(format!("unsupported checkpoint storage type {other}")),
        };
        let byte_count = count.checked_mul(width).ok_or("storage size overflow")?;
        let data = take(bytes, &mut pos, byte_count)?;
        let values = if width == 4 {
            data.as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        } else {
            data.as_chunks::<8>()
                .0
                .iter()
                .map(|b| f64::from_le_bytes(*b) as f32)
                .collect()
        };
        raw.insert(key, values);
    }

    let mut out = embedded;
    for (name, value) in tensors {
        let Value::Tensor {
            key,
            offset,
            shape,
            stride,
            ..
        } = value
        else {
            unreachable!()
        };
        let storage = raw
            .get(&key)
            .ok_or_else(|| format!("missing storage {key}"))?;
        let n = shape
            .iter()
            .try_fold(1usize, |a, &b| a.checked_mul(b))
            .ok_or("tensor size overflow")?;
        // Checkpoint weights are never broadcast, so a larger shape is a malformed file.
        if n > storage.len() {
            return Err(format!("tensor {name} is larger than storage {key}"));
        }
        let mut values = Vec::with_capacity(n);
        for flat in 0..n {
            let mut rem = flat;
            let mut at = offset;
            for d in (0..shape.len()).rev() {
                at = (rem % shape[d])
                    .checked_mul(stride[d])
                    .and_then(|step| at.checked_add(step))
                    .ok_or_else(|| format!("tensor {name} index overflow"))?;
                rem /= shape[d];
            }
            values.push(
                *storage
                    .get(at)
                    .ok_or_else(|| format!("tensor {name} exceeds storage {key}"))?,
            );
        }
        out.insert(name, TensorData { shape, values });
    }
    let _ = magic;
    Ok(out)
}

/// Containers one pickle may build. BTC's checkpoint needs a few per tensor; the cap also bounds
/// nesting, so dropping a hostile deeply nested value cannot overflow the stack.
const MAX_CONTAINERS: usize = 20_000;

// shortcut: memo reads deep-copy tuples, so a crafted pickle can still grow exponentially;
// only the developer-run btc_convert reads pickles, switch Tuple to Rc if that changes.
fn parse(bytes: &[u8], start: usize) -> Result<(Value, usize), String> {
    let mut pos = start;
    let mut stack = Vec::<Value>::new();
    let mut memo = HashMap::<u32, Value>::new();
    let mut containers = 0usize;
    loop {
        let op = *bytes.get(pos).ok_or("pickle ended before STOP")?;
        pos += 1;
        if matches!(op, b'}' | b']' | b')' | b'd' | b'l' | b't' | 0x85..=0x87) {
            containers += 1;
            if containers > MAX_CONTAINERS {
                return Err("pickle has too many containers".into());
            }
        }
        match op {
            b'.' => return Ok((pop(&mut stack)?, pos)),
            0x80 => {
                let _ = take(bytes, &mut pos, 1)?;
            }
            0x95 => {
                let _ = take(bytes, &mut pos, 8)?;
            }
            b'(' => stack.push(Value::Mark),
            b'N' => stack.push(Value::None),
            0x88 | 0x89 => stack.push(Value::Bool),
            b'K' => stack.push(Value::Int(take(bytes, &mut pos, 1)?[0] as i64)),
            b'M' => stack.push(Value::Int(u16::from_le_bytes(
                take(bytes, &mut pos, 2)?.try_into().unwrap(),
            ) as i64)),
            b'J' => stack.push(Value::Int(i32::from_le_bytes(
                take(bytes, &mut pos, 4)?.try_into().unwrap(),
            ) as i64)),
            0x8a => {
                let n = take(bytes, &mut pos, 1)?[0] as usize;
                stack.push(Value::Int(read_signed_long(take(bytes, &mut pos, n)?)));
            }
            0x8b => {
                let n = u32::from_le_bytes(take(bytes, &mut pos, 4)?.try_into().unwrap()) as usize;
                stack.push(Value::Int(read_signed_long(take(bytes, &mut pos, n)?)));
            }
            b'G' => {
                let value = f64::from_be_bytes(take(bytes, &mut pos, 8)?.try_into().unwrap());
                stack.push(Value::Float(value));
            }
            b'F' => {
                let value = read_line(bytes, &mut pos)?
                    .parse::<f64>()
                    .map_err(|_| "bad pickle float")?;
                stack.push(Value::Float(value));
            }
            b'I' => {
                let s = read_line(bytes, &mut pos)?;
                stack.push(match s.as_str() {
                    "00" | "01" => Value::Bool,
                    _ => Value::Int(s.parse().map_err(|_| "bad pickle int")?),
                });
            }
            b'L' => {
                let s = read_line(bytes, &mut pos)?;
                stack.push(Value::Int(
                    s.trim_end_matches('L')
                        .parse()
                        .map_err(|_| "bad pickle long")?,
                ));
            }
            b'X' => {
                let n = u32::from_le_bytes(take(bytes, &mut pos, 4)?.try_into().unwrap()) as usize;
                stack.push(Value::String(
                    String::from_utf8(take(bytes, &mut pos, n)?.to_vec())
                        .map_err(|_| "non-utf8 pickle string")?,
                ));
            }
            0x8c => {
                let n = take(bytes, &mut pos, 1)?[0] as usize;
                stack.push(Value::String(
                    String::from_utf8(take(bytes, &mut pos, n)?.to_vec())
                        .map_err(|_| "non-utf8 pickle string")?,
                ));
            }
            0x8d => {
                let n = u64::from_le_bytes(take(bytes, &mut pos, 8)?.try_into().unwrap()) as usize;
                stack.push(Value::String(
                    String::from_utf8(take(bytes, &mut pos, n)?.to_vec())
                        .map_err(|_| "non-utf8 pickle string")?,
                ));
            }
            b'T' => {
                let n = u32::from_le_bytes(take(bytes, &mut pos, 4)?.try_into().unwrap()) as usize;
                stack.push(Value::Bytes(take(bytes, &mut pos, n)?.to_vec()));
            }
            b'U' => {
                let n = take(bytes, &mut pos, 1)?[0] as usize;
                stack.push(Value::Bytes(take(bytes, &mut pos, n)?.to_vec()));
            }
            b'C' => {
                let n = take(bytes, &mut pos, 1)?[0] as usize;
                stack.push(Value::Bytes(take(bytes, &mut pos, n)?.to_vec()));
            }
            0x8e => {
                let n = u64::from_le_bytes(take(bytes, &mut pos, 8)?.try_into().unwrap()) as usize;
                stack.push(Value::Bytes(take(bytes, &mut pos, n)?.to_vec()));
            }
            b'c' => {
                let module = read_line(bytes, &mut pos)?;
                let name = read_line(bytes, &mut pos)?;
                stack.push(Value::Global(module, name));
            }
            b'}' => stack.push(Value::Dict(Rc::new(RefCell::new(Vec::new())))),
            b']' => stack.push(Value::List(Rc::new(RefCell::new(Vec::new())))),
            b')' => stack.push(Value::Tuple(Vec::new())),
            b'd' => {
                let items = take_mark(&mut stack)?;
                stack.push(make_dict(items)?);
            }
            b'l' => {
                let items = take_mark(&mut stack)?;
                stack.push(Value::List(Rc::new(RefCell::new(items))));
            }
            b't' => {
                let items = take_mark(&mut stack)?;
                stack.push(Value::Tuple(items));
            }
            0x85..=0x87 => {
                let n = (op - 0x84) as usize;
                if stack.len() < n {
                    return Err("pickle tuple stack underflow".into());
                }
                let tuple = stack.split_off(stack.len() - n);
                stack.push(Value::Tuple(tuple));
            }
            b'q' => {
                let i = take(bytes, &mut pos, 1)?[0] as u32;
                memo.insert(
                    i,
                    stack.last().ok_or("pickle memo stack underflow")?.clone(),
                );
            }
            b'r' => {
                let i = u32::from_le_bytes(take(bytes, &mut pos, 4)?.try_into().unwrap());
                memo.insert(
                    i,
                    stack.last().ok_or("pickle memo stack underflow")?.clone(),
                );
            }
            0x94 => {
                let i = memo.len() as u32;
                memo.insert(
                    i,
                    stack.last().ok_or("pickle memo stack underflow")?.clone(),
                );
            }
            b'h' => {
                let i = take(bytes, &mut pos, 1)?[0] as u32;
                stack.push(memo.get(&i).ok_or("missing pickle memo entry")?.clone());
            }
            b'j' => {
                let i = u32::from_le_bytes(take(bytes, &mut pos, 4)?.try_into().unwrap());
                stack.push(memo.get(&i).ok_or("missing pickle memo entry")?.clone());
            }
            b'R' => {
                let args = pop(&mut stack)?;
                let callable = pop(&mut stack)?;
                stack.push(reduce(callable, args)?);
            }
            b'Q' => {
                let id = pop(&mut stack)?;
                stack.push(persistent(id)?);
            }
            b'P' => {
                let id = read_line(bytes, &mut pos)?;
                stack.push(Value::String(id));
            }
            b'u' => {
                let items = take_mark(&mut stack)?;
                let dict = pop(&mut stack)?;
                let Value::Dict(dict) = dict else {
                    return Err("SETITEMS target is not a dict".into());
                };
                if items.len() % 2 != 0 {
                    return Err("odd SETITEMS item count".into());
                }
                let mut entries = dict.borrow_mut();
                entries.extend(
                    items
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|[k, v]| (k.clone(), v.clone())),
                );
                stack.push(Value::Dict(dict.clone()));
            }
            b's' => {
                let value = pop(&mut stack)?;
                let key = pop(&mut stack)?;
                let dict = pop(&mut stack)?;
                let Value::Dict(dict) = dict else {
                    return Err("SETITEM target is not a dict".into());
                };
                dict.borrow_mut().push((key, value));
                stack.push(Value::Dict(dict));
            }
            b'e' => {
                let items = take_mark(&mut stack)?;
                let list = pop(&mut stack)?;
                let Value::List(list) = list else {
                    return Err("APPENDS target is not a list".into());
                };
                list.borrow_mut().extend(items);
                stack.push(Value::List(list));
            }
            b'a' => {
                let item = pop(&mut stack)?;
                let list = pop(&mut stack)?;
                let Value::List(list) = list else {
                    return Err("APPEND target is not a list".into());
                };
                list.borrow_mut().push(item);
                stack.push(Value::List(list));
            }
            b'b' => {
                let state = pop(&mut stack)?;
                if matches!(stack.last(), Some(Value::ArrayPlaceholder)) {
                    *stack.last_mut().unwrap() = array_from_state(state)?;
                }
            }
            b'0' => {
                let _ = pop(&mut stack)?;
            }
            b'1' => {
                let _ = take_mark(&mut stack)?;
            }
            b'2' => stack.push(stack.last().ok_or("pickle DUP stack underflow")?.clone()),
            other => {
                return Err(format!(
                    "unsupported pickle opcode 0x{other:02x} at {}",
                    pos - 1
                ));
            }
        }
    }
}

fn reduce(callable: Value, args: Value) -> Result<Value, String> {
    let Value::Global(module, name) = callable else {
        return Err("unsupported pickle REDUCE callable".into());
    };
    if module == "collections" && name == "OrderedDict" {
        return Ok(Value::Dict(Rc::new(RefCell::new(Vec::new()))));
    }
    let Value::Tuple(args) = args else {
        return Err("pickle REDUCE args are not a tuple".into());
    };
    if module == "numpy" && name == "dtype" {
        let code = args
            .first()
            .and_then(as_string)
            .ok_or("numpy dtype has no code")?;
        return Ok(Value::DType(code));
    }
    if module == "_codecs" && name == "encode" {
        let text = args
            .first()
            .and_then(as_string)
            .ok_or("encoded pickle bytes have no text")?;
        let encoding = args
            .get(1)
            .and_then(as_string)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let bytes = if encoding == "latin1" || encoding == "latin-1" {
            text.chars()
                .map(|c| u8::try_from(c as u32).map_err(|_| "invalid latin1 pickle byte"))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            text.into_bytes()
        };
        return Ok(Value::Bytes(bytes));
    }
    if (module == "numpy.core.multiarray" || module == "numpy._core.multiarray") && name == "scalar"
    {
        let Some(Value::DType(kind)) = args.first() else {
            return Err("numpy scalar has no dtype".into());
        };
        let Some(Value::Bytes(data)) = args.get(1) else {
            return Err("numpy scalar has no raw data".into());
        };
        let value = match kind.trim_start_matches(['<', '>', '|', '=']) {
            "i8" => Value::Int(i64::from_le_bytes(
                data.as_slice().try_into().map_err(|_| "bad numpy i8")?,
            )),
            "i4" => Value::Int(i32::from_le_bytes(
                data.as_slice().try_into().map_err(|_| "bad numpy i4")?,
            ) as i64),
            "u8" => Value::Int(
                u64::from_le_bytes(data.as_slice().try_into().map_err(|_| "bad numpy u8")?)
                    .min(i64::MAX as u64) as i64,
            ),
            "u4" => Value::Int(u32::from_le_bytes(
                data.as_slice().try_into().map_err(|_| "bad numpy u4")?,
            ) as i64),
            "f4" | "float32" => {
                let raw: [u8; 4] = data.as_slice().try_into().map_err(|_| "bad numpy f4")?;
                Value::Float(if kind.starts_with('>') {
                    f32::from_be_bytes(raw) as f64
                } else {
                    f32::from_le_bytes(raw) as f64
                })
            }
            "f8" | "float64" => {
                let raw: [u8; 8] = data.as_slice().try_into().map_err(|_| "bad numpy f8")?;
                Value::Float(if kind.starts_with('>') {
                    f64::from_be_bytes(raw)
                } else {
                    f64::from_le_bytes(raw)
                })
            }
            _ => return Err(format!("unsupported numpy scalar dtype {kind}")),
        };
        return Ok(value);
    }
    if (module == "numpy.core.multiarray" || module == "numpy._core.multiarray")
        && name == "_reconstruct"
    {
        return Ok(Value::ArrayPlaceholder);
    }
    if module == "torch._utils" && (name == "_rebuild_tensor_v2" || name == "_rebuild_tensor") {
        let Some(Value::Storage { key, count, kind }) = args.first() else {
            return Err("tensor pickle has no storage".into());
        };
        let offset = as_usize(args.get(1)).ok_or("tensor pickle has bad storage offset")?;
        let shape = integer_tuple(args.get(2)).ok_or("tensor pickle has bad shape")?;
        let stride = integer_tuple(args.get(3)).ok_or("tensor pickle has bad stride")?;
        if shape.len() != stride.len() {
            return Err("tensor shape/stride ranks differ".into());
        }
        return Ok(Value::Tensor {
            key: key.clone(),
            count: *count,
            offset,
            shape,
            stride,
            kind: kind.clone(),
        });
    }
    Err(format!("unsupported pickle REDUCE {module}.{name}"))
}

fn array_from_state(state: Value) -> Result<Value, String> {
    let Value::Tuple(parts) = state else {
        return Err("numpy array pickle state is not a tuple".into());
    };
    let shape = integer_tuple(parts.get(1)).ok_or("numpy array has bad shape")?;
    let kind = match parts.get(2) {
        Some(Value::DType(kind)) => kind.as_str(),
        _ => return Err("numpy array has unsupported dtype".into()),
    };
    let raw = match parts.get(4) {
        Some(Value::Bytes(bytes)) => bytes,
        _ => return Err("numpy array has no raw data".into()),
    };
    let count = shape
        .iter()
        .try_fold(1usize, |a, &b| a.checked_mul(b))
        .ok_or("numpy array size overflow")?;
    let values = if kind.ends_with("f4") || kind == "float32" {
        raw.as_chunks::<4>()
            .0
            .iter()
            .take(count)
            .map(|b| {
                if kind.starts_with('>') {
                    f32::from_be_bytes(*b)
                } else {
                    f32::from_le_bytes(*b)
                }
            })
            .collect::<Vec<_>>()
    } else if kind.ends_with("f8") || kind == "float64" {
        raw.as_chunks::<8>()
            .0
            .iter()
            .take(count)
            .map(|b| {
                if kind.starts_with('>') {
                    f64::from_be_bytes(*b) as f32
                } else {
                    f64::from_le_bytes(*b) as f32
                }
            })
            .collect::<Vec<_>>()
    } else {
        return Err(format!("unsupported numpy array dtype {kind}"));
    };
    if values.len() != count {
        return Err("numpy array raw data is too short".into());
    }
    Ok(Value::Array { shape, values })
}

fn persistent(id: Value) -> Result<Value, String> {
    let Value::Tuple(parts) = id else {
        return Err("unsupported pickle persistent id".into());
    };
    if parts.len() < 5 || as_string(&parts[0]).as_deref() != Some("storage") {
        return Err("unsupported torch persistent id".into());
    }
    let kind = match &parts[1] {
        Value::Global(_, name) => name.clone(),
        Value::String(name) => name.clone(),
        _ => return Err("storage persistent id has no type".into()),
    };
    let key = as_string(&parts[2]).ok_or("storage persistent id has no key")?;
    let count = as_usize(parts.get(4)).ok_or("storage persistent id has bad size")?;
    Ok(Value::Storage { key, count, kind })
}

fn dict_entries(value: &Value) -> Option<Vec<(Value, Value)>> {
    if let Value::Dict(entries) = value {
        Some(entries.borrow().clone())
    } else {
        None
    }
}
fn list_or_tuple(value: &Value) -> Option<Vec<Value>> {
    match value {
        Value::List(items) => Some(items.borrow().clone()),
        Value::Tuple(items) => Some(items.clone()),
        _ => None,
    }
}
fn as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Bytes(b) => String::from_utf8(b.clone()).ok(),
        _ => None,
    }
}
fn as_usize(value: Option<&Value>) -> Option<usize> {
    match value {
        Some(Value::Int(n)) if *n >= 0 => usize::try_from(*n).ok(),
        _ => None,
    }
}
fn integer_tuple(value: Option<&Value>) -> Option<Vec<usize>> {
    match value? {
        Value::Tuple(items) => items.iter().map(|v| as_usize(Some(v))).collect(),
        _ => None,
    }
}
fn read_signed_long(data: &[u8]) -> i64 {
    let mut out = [0u8; 8];
    let n = data.len().min(8);
    out[..n].copy_from_slice(&data[..n]);
    if n > 0 && data[n - 1] & 0x80 != 0 {
        out[n..].fill(0xff);
    }
    i64::from_le_bytes(out)
}
fn read_line(bytes: &[u8], pos: &mut usize) -> Result<String, String> {
    let tail = bytes.get(*pos..).ok_or("pickle line out of bounds")?;
    let n = tail
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("unterminated pickle line")?;
    let s = String::from_utf8(tail[..n].to_vec()).map_err(|_| "non-utf8 pickle line")?;
    *pos += n + 1;
    Ok(s)
}
fn take<'a>(bytes: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8], String> {
    let end = pos.checked_add(n).ok_or("pickle offset overflow")?;
    let out = bytes.get(*pos..end).ok_or("pickle data out of bounds")?;
    *pos = end;
    Ok(out)
}
fn read_u64(bytes: &[u8], pos: &mut usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(take(bytes, pos, 8)?.try_into().unwrap()))
}
fn pop(stack: &mut Vec<Value>) -> Result<Value, String> {
    stack.pop().ok_or_else(|| "pickle stack underflow".into())
}
fn take_mark(stack: &mut Vec<Value>) -> Result<Vec<Value>, String> {
    let i = stack
        .iter()
        .rposition(|v| matches!(v, Value::Mark))
        .ok_or("pickle MARK missing")?;
    Ok(stack.split_off(i).into_iter().skip(1).collect())
}
fn make_dict(items: Vec<Value>) -> Result<Value, String> {
    if !items.len().is_multiple_of(2) {
        return Err("odd DICT item count".into());
    }
    Ok(Value::Dict(Rc::new(RefCell::new(
        items
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[k, v]| (k.clone(), v.clone()))
            .collect(),
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_hand_built_legacy_tensor_pickle() {
        let mut bytes = b"\x80\x02K\x00.\x80\x02M\xe9\x03.\x80\x02}q\x00.\x80\x02}q\x00(X\x04\x00\x00\x00meanctorch._utils\n_rebuild_tensor_v2\n((X\x07\x00\x00\x00storagectorch\nFloatStorage\nX\x01\x00\x00\x000X\x03\x00\x00\x00cpuK\x02tQK\x00K\x02\x85K\x01\x85\x89}tRu.\x80\x02](X\x01\x00\x00\x000e.".to_vec();
        bytes.extend(2u64.to_le_bytes());
        bytes.extend(1.25f32.to_le_bytes());
        bytes.extend((-0.5f32).to_le_bytes());
        let tensors = load_legacy(&bytes).unwrap();
        assert_eq!(tensors["mean"].shape, [2]);
        assert_eq!(tensors["mean"].values, [1.25, -0.5]);
    }

    #[test]
    fn rejects_deep_nesting_and_oversized_tensors() {
        // A deep drop needs more stack than a test thread has by default.
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                let mut deep = b"\x80\x02N".to_vec();
                deep.extend(std::iter::repeat_n(0x85u8, MAX_CONTAINERS + 1));
                deep.push(b'.');
                assert!(parse(&deep, 0).is_err());
            })
            .unwrap()
            .join()
            .unwrap();

        // Shape 1000000 over a 2-value storage.
        let mut bytes = b"\x80\x02K\x00.\x80\x02M\xe9\x03.\x80\x02}q\x00.\x80\x02}q\x00(X\x04\x00\x00\x00meanctorch._utils\n_rebuild_tensor_v2\n((X\x07\x00\x00\x00storagectorch\nFloatStorage\nX\x01\x00\x00\x000X\x03\x00\x00\x00cpuK\x02tQK\x00J\x40\x42\x0f\x00\x85K\x00\x85\x89}tRu.\x80\x02](X\x01\x00\x00\x000e.".to_vec();
        bytes.extend(2u64.to_le_bytes());
        bytes.extend([0u8; 8]);
        let err = load_legacy(&bytes).unwrap_err();
        assert!(err.contains("larger than storage"), "{err}");
    }
}
