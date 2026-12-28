//! The imports a module may use, `civbb:world@0`: the one table they are linked, checked and written down from (ADR 0278).

use civbb_format::math::{Quat, Vec3};
use wasmtime::{Caller, Extern, Linker};

use crate::Input;
use crate::actor::{Ctx, Fault};

/// The import module's name; the number is the interface's version. 0 may still change.
pub const MODULE: &str = "civbb:world@0";

struct Signature {
    name: &'static str,
    params: &'static [&'static str],
    results: &'static [&'static str],
}

impl Signature {
    fn types(&self) -> String {
        format!("({}) -> ({})", self.params.join(", "), self.results.join(", "))
    }
}

macro_rules! imports {
    ($(fn $name:ident($caller:ident $(, $p:ident: $t:ident)*) -> ($($r:ident),*) $body:block)*) => {
        const SIGNATURES: &[Signature] = &[$(Signature {
            name: stringify!($name),
            params: &[$(stringify!($t)),*],
            results: &[$(stringify!($r)),*],
        }),*];

        pub(crate) fn link(linker: &mut Linker<Ctx>) -> wasmtime::Result<()> {
            $(
                #[allow(unused_mut, unused_variables, unused_parens)]
                linker.func_wrap(
                    MODULE,
                    stringify!($name),
                    |mut $caller: Caller<'_, Ctx> $(, $p: $t)*| -> wasmtime::Result<($($r),*)> { $body },
                )?;
            )*
            Ok(())
        }
    };
}

/// The list of imports, one line per function, sorted by name: `name(i32, f32) -> (f32, f32, f32)`.
pub fn interface() -> String {
    let mut lines: Vec<String> = SIGNATURES
        .iter()
        .map(|s| format!("{}{}\n", s.name, s.types()))
        .collect();
    // `(` sorts before letters and `_`, so a name comes before the ones it begins.
    lines.sort();
    lines.concat()
}

/// The types of the function of this name, as [`interface`] writes them.
pub(crate) fn signature(name: &str) -> Option<String> {
    SIGNATURES.iter().find(|s| s.name == name).map(Signature::types)
}

fn fault<T>(text: String) -> wasmtime::Result<T> {
    Err(wasmtime::Error::new(Fault(text)))
}

/// The object a handle names: its index + 1.
fn object(c: &Caller<'_, Ctx>, name: &str, handle: i32) -> wasmtime::Result<usize> {
    match (handle as u32 as usize).checked_sub(1) {
        Some(i) if i < c.data().scene.len() => Ok(i),
        _ => fault(format!("{name}: handle {handle} names no object")),
    }
}

/// The object's parent and local transform parts.
fn parts(c: &Caller<'_, Ctx>, i: usize) -> crate::Object {
    // `object` checked the index.
    *c.data().scene.object(i as u32).expect("a checked index")
}

/// The UTF-16 units at `ptr` in the module's memory, at most `keep` of them, after all `len` are found inside it.
fn units<'a>(memory: &'a [u8], name: &str, ptr: i32, len: i32, keep: usize) -> wasmtime::Result<&'a [u8]> {
    let (start, len) = (ptr as u32 as u64, len as u32 as u64);
    if start % 2 != 0 {
        return fault(format!("{name}: string at the odd address {start}"));
    }
    let end = start + 2 * len;
    if end > memory.len() as u64 {
        return fault(format!(
            "{name}: string of {len} units at {start} reaches past the memory"
        ));
    }
    let kept = len.min(keep as u64);
    Ok(&memory[start as usize..(start + 2 * kept) as usize])
}

/// Unpaired surrogates, which C# allows, become U+FFFD.
fn text(units: &[u8]) -> String {
    let units = units.as_chunks::<2>().0.iter().map(|u| u16::from_le_bytes(*u));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn memory<'a>(c: &'a mut Caller<'_, Ctx>, name: &str) -> wasmtime::Result<(&'a mut [u8], &'a mut Ctx)> {
    match c.get_export("memory").and_then(Extern::into_memory) {
        Some(memory) => Ok(memory.data_and_store_mut(c)),
        None => fault(format!("{name}: no memory")),
    }
}

/// A button's or axis's name.
fn input_name(c: &mut Caller<'_, Ctx>, name: &str, ptr: i32, len: i32) -> wasmtime::Result<String> {
    let (memory, ctx) = memory(c, name)?;
    if len as u32 as usize > ctx.string_units {
        return fault(format!(
            "{name}: a name of {} units, more than {}",
            len as u32, ctx.string_units
        ));
    }
    Ok(text(units(memory, name, ptr, len, ctx.string_units)?))
}

fn vec3(v: Vec3) -> (f32, f32, f32) {
    (v[0], v[1], v[2])
}

fn quat(q: Quat) -> (f32, f32, f32, f32) {
    (q[0], q[1], q[2], q[3])
}

/// splitmix64.
fn random(state: &mut u64) -> u32 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 32) as u32
}

imports! {
    fn time_delta(c) -> (f32) { Ok(c.data().frame.delta) }
    fn time_since_load(c) -> (f32) { Ok(c.data().frame.since_load) }
    fn random(c) -> (i32) { Ok(random(&mut c.data_mut().random) as i32) }

    fn local_position(c, h: i32) -> (f32, f32, f32) {
        let i = object(&c, "local_position", h)?;
        Ok(vec3(parts(&c, i).local.translation))
    }
    fn set_local_position(c, h: i32, x: f32, y: f32, z: f32) -> () {
        let i = object(&c, "set_local_position", h)?;
        let scene = &mut c.data_mut().scene;
        if scene.put_translation(i, [x, y, z]) { scene.mark(i); }
        Ok(())
    }
    fn local_rotation(c, h: i32) -> (f32, f32, f32, f32) {
        let i = object(&c, "local_rotation", h)?;
        Ok(quat(parts(&c, i).local.rotation))
    }
    fn set_local_rotation(c, h: i32, x: f32, y: f32, z: f32, w: f32) -> () {
        let i = object(&c, "set_local_rotation", h)?;
        let scene = &mut c.data_mut().scene;
        if scene.put_rotation(i, [x, y, z, w]) { scene.mark(i); }
        Ok(())
    }
    fn local_scale(c, h: i32) -> (f32, f32, f32) {
        let i = object(&c, "local_scale", h)?;
        Ok(vec3(parts(&c, i).local.scale))
    }
    fn set_local_scale(c, h: i32, x: f32, y: f32, z: f32) -> () {
        let i = object(&c, "set_local_scale", h)?;
        let scene = &mut c.data_mut().scene;
        if scene.put_scale(i, [x, y, z]) { scene.mark(i); }
        Ok(())
    }
    fn position(c, h: i32) -> (f32, f32, f32) {
        let i = object(&c, "position", h)?;
        let o = parts(&c, i);
        Ok(vec3(c.data().scene.point_up(o.parent, o.local.translation)))
    }
    fn set_position(c, h: i32, x: f32, y: f32, z: f32) -> () {
        let i = object(&c, "set_position", h)?;
        let parent = parts(&c, i).parent;
        let scene = &mut c.data_mut().scene;
        let local = scene.point_down(parent, [x, y, z]);
        // A value that is not finite is refused even where a zero scale would turn it into one.
        if [x, y, z].iter().all(|v| v.is_finite()) && scene.put_translation(i, local) { scene.mark(i); }
        Ok(())
    }
    fn rotation(c, h: i32) -> (f32, f32, f32, f32) {
        let i = object(&c, "rotation", h)?;
        let o = parts(&c, i);
        Ok(quat(c.data().scene.rotation_up(o.parent, o.local.rotation)))
    }
    fn set_rotation(c, h: i32, x: f32, y: f32, z: f32, w: f32) -> () {
        let i = object(&c, "set_rotation", h)?;
        let parent = parts(&c, i).parent;
        let scene = &mut c.data_mut().scene;
        let local = scene.rotation_down(parent, [x, y, z, w]);
        if scene.put_rotation(i, local) { scene.mark(i); }
        Ok(())
    }

    fn point_to_world(c, h: i32, x: f32, y: f32, z: f32) -> (f32, f32, f32) {
        let i = object(&c, "point_to_world", h)?;
        Ok(vec3(c.data().scene.point_up(Some(i as u32), [x, y, z])))
    }
    fn point_to_local(c, h: i32, x: f32, y: f32, z: f32) -> (f32, f32, f32) {
        let i = object(&c, "point_to_local", h)?;
        Ok(vec3(c.data().scene.point_down(Some(i as u32), [x, y, z])))
    }
    fn vector_to_world(c, h: i32, x: f32, y: f32, z: f32) -> (f32, f32, f32) {
        let i = object(&c, "vector_to_world", h)?;
        Ok(vec3(c.data().scene.vector_up(Some(i as u32), [x, y, z])))
    }
    fn vector_to_local(c, h: i32, x: f32, y: f32, z: f32) -> (f32, f32, f32) {
        let i = object(&c, "vector_to_local", h)?;
        Ok(vec3(c.data().scene.vector_down(Some(i as u32), [x, y, z])))
    }

    fn parent(c, h: i32) -> (i32) {
        let i = object(&c, "parent", h)?;
        Ok(parts(&c, i).parent.map_or(0, |p| p as i32 + 1))
    }
    fn active(c, h: i32) -> (i32) {
        let i = object(&c, "active", h)?;
        Ok(i32::from(parts(&c, i).active))
    }
    fn set_active(c, h: i32, on: i32) -> () {
        let i = object(&c, "set_active", h)?;
        let scene = &mut c.data_mut().scene;
        scene.set_active(i as u32, on != 0);
        scene.mark(i);
        Ok(())
    }
    fn active_in_scene(c, h: i32) -> (i32) {
        let i = object(&c, "active_in_scene", h)?;
        Ok(i32::from(c.data().scene.active_in_scene(i)))
    }

    fn key(c, code: i32) -> (i32) { Ok(Input::state(c.data().frame.input.keys.get(&code))) }
    fn button(c, ptr: i32, len: i32) -> (i32) {
        let name = input_name(&mut c, "button", ptr, len)?;
        Ok(Input::state(c.data().frame.input.buttons.get(&name)))
    }
    fn axis(c, ptr: i32, len: i32) -> (f32) {
        let name = input_name(&mut c, "axis", ptr, len)?;
        let value = c.data().frame.input.axes.get(&name).copied().unwrap_or(0.0);
        Ok(if value.is_finite() { value } else { 0.0 })
    }

    fn log(c, ptr: i32, len: i32) -> () {
        let (memory, ctx) = memory(&mut c, "log")?;
        let line = units(memory, "log", ptr, len, ctx.string_units)?;
        if ctx.log.lines.len() < ctx.log_lines {
            ctx.log.lines.push(text(line));
        } else {
            ctx.log.dropped += 1;
        }
        Ok(())
    }

    fn math_sin(c, x: f64) -> (f64) { Ok(x.sin()) }
    fn math_cos(c, x: f64) -> (f64) { Ok(x.cos()) }
    fn math_tan(c, x: f64) -> (f64) { Ok(x.tan()) }
    fn math_asin(c, x: f64) -> (f64) { Ok(x.asin()) }
    fn math_acos(c, x: f64) -> (f64) { Ok(x.acos()) }
    fn math_atan(c, x: f64) -> (f64) { Ok(x.atan()) }
    fn math_atan2(c, y: f64, x: f64) -> (f64) { Ok(y.atan2(x)) }
    fn math_exp(c, x: f64) -> (f64) { Ok(x.exp()) }
    fn math_log(c, x: f64) -> (f64) { Ok(x.ln()) }
    fn math_log10(c, x: f64) -> (f64) { Ok(x.log10()) }
    fn math_pow(c, x: f64, y: f64) -> (f64) { Ok(x.powf(y)) }
}
