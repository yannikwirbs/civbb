//! The imports a module may use, `civbb:world@0`: the one table they are linked, checked and written down from (ADR 0278).

use civbb_format::math::{Quat, Vec3};
use wasmtime::{Caller, Extern, Linker};

use crate::actor::{Ctx, Fault};
use crate::components::{Key, NAMES, SHAPES, TEXT_UNITS, Type};
use crate::sync::{EVENT_UNITS, STATE_BYTES, Within};
use crate::{AssetKind, Components, Deed, Input, Kind, Property, Recipient, Value};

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

/// Copies `text` as UTF-16 units to `ptr` in the module's memory.
fn put_text(memory: &mut [u8], name: &str, ptr: i32, text: &str) -> wasmtime::Result<()> {
    let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let start = ptr as u32 as usize;
    if !start.is_multiple_of(2) {
        return fault(format!("{name}: string at the odd address {start}"));
    }
    put_bytes(memory, name, ptr, &units)
}

/// Copies `bytes` to `ptr` in the module's memory.
fn put_bytes(memory: &mut [u8], name: &str, ptr: i32, bytes: &[u8]) -> wasmtime::Result<()> {
    let start = ptr as u32 as usize;
    let Some(target) = memory.get_mut(start..).and_then(|m| m.get_mut(..bytes.len())) else {
        return fault(format!(
            "{name}: {} bytes at {start} reach past the memory",
            bytes.len()
        ));
    };
    target.copy_from_slice(bytes);
    Ok(())
}

/// A place of a player; zero and unturned where it is not known.
fn place(c: &Caller<'_, Ctx>, player: i32, number: i32) -> (Vec3, Quat) {
    c.data()
        .players
        .get(player as u32)
        .and_then(|p| p.places.iter().find(|(n, ..)| *n == number as u32))
        .map_or(([0.0; 3], [0.0, 0.0, 0.0, 1.0]), |&(_, at, turn)| (at, turn))
}

/// An asset's handle is its index + 1 with this added, so that none equals an object's.
const ASSET: u32 = 1 << 30;

fn handle(asset: Option<u32>) -> i32 {
    asset.map_or(0, |i| (ASSET + i + 1) as i32)
}

/// The index of the asset of this type a handle names; `None` for 0.
fn asset(c: &Caller<'_, Ctx>, name: &str, handle: i32, kind: AssetKind) -> wasmtime::Result<Option<u32>> {
    if handle == 0 {
        return Ok(None);
    }
    match (handle as u32).checked_sub(ASSET + 1) {
        Some(i) if c.data().scene.components().asset(i) == Some(kind) => Ok(Some(i)),
        _ => fault(format!("{name}: handle {handle} names no {kind:?}")),
    }
}

/// The object a handle names, which has a component of one of these kinds.
fn component(c: &Caller<'_, Ctx>, name: &str, handle: i32, kinds: u32) -> wasmtime::Result<u32> {
    let i = object(c, name, handle)? as u32;
    if !c.data().scene.components().has(i, kinds) {
        return fault(format!("{name}: object {handle} has no such component"));
    }
    Ok(i)
}

/// An object's property, and the type of its value.
fn property(c: &Caller<'_, Ctx>, name: &str, handle: i32, number: i32) -> wasmtime::Result<(u32, Property, Type)> {
    let Some(property) = Property::from_number(number as u32) else {
        return fault(format!("{name}: no property {number}"));
    };
    let i = component(c, name, handle, property.kinds())?;
    Ok((i, property, property.value_type()))
}

fn wrong_type<T>(name: &str, property: Property) -> wasmtime::Result<T> {
    fault(format!("{name}: {property:?} is of another type"))
}

/// The place of an object's blend shape; `None` for a shape there is no room for.
fn shape(c: &Caller<'_, Ctx>, name: &str, handle: i32, index: i32) -> wasmtime::Result<Option<Key>> {
    let i = component(c, name, handle, Kind::SkinnedMeshRenderer.bit())?;
    Ok(((index as u32) < SHAPES).then_some(Key::Shape(i, index as u32)))
}

/// The place of a material's value of the name with this number.
fn material(c: &Caller<'_, Ctx>, name: &str, handle: i32, number: i32) -> wasmtime::Result<Key> {
    let Some(material) = asset(c, name, handle, AssetKind::Material)? else {
        return fault(format!("{name}: no material"));
    };
    // Names are numbered from 1 outside, from 0 inside.
    match (number as u32).checked_sub(1) {
        Some(n) if c.data().scene.components().is_name(n) => Ok(Key::Material(material, n)),
        _ => fault(format!("{name}: {number} is no name's number")),
    }
}

fn components<'a>(c: &'a Caller<'_, Ctx>) -> &'a Components {
    c.data().scene.components()
}

fn write(c: &mut Caller<'_, Ctx>, key: Key, value: Value) {
    c.data_mut().scene.components_mut().write(key, value);
}

fn deed(c: &mut Caller<'_, Ctx>, deed: Deed) {
    c.data_mut().scene.components_mut().deed(deed);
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

    fn component(c, h: i32, kinds: i32) -> (i32) {
        let i = object(&c, "component", h)?;
        Ok(if components(&c).has(i as u32, kinds as u32) { h } else { 0 })
    }
    fn asset_kind(c, h: i32) -> (i32) {
        if h == 0 {
            return Ok(0);
        }
        let index = (h as u32).checked_sub(ASSET + 1);
        let Some(kind) = index.and_then(|i| components(&c).asset(i)) else {
            return fault(format!("asset_kind: handle {h} names no asset"));
        };
        // the numbers are part of the interface
        Ok(match kind {
            AssetKind::Material => 1,
            AssetKind::Mesh => 2,
            AssetKind::Texture => 3,
            AssetKind::Clip => 4,
        })
    }
    fn get_number(c, h: i32, p: i32) -> (f32) {
        let (i, property, Type::Number(default)) = property(&c, "get_number", h, p)? else {
            return fault(format!("get_number: property {p} is no number"));
        };
        Ok(match components(&c).value(Key::Property(i, property)) {
            Some(Value::Number(n)) => n,
            _ => default,
        })
    }
    fn set_number(c, h: i32, p: i32, n: f32) -> () {
        let (i, property, kind) = property(&c, "set_number", h, p)?;
        let Type::Number(_) = kind else { return wrong_type("set_number", property) };
        if property.is_hosts() {
            return fault(format!("set_number: {property:?} is read-only"));
        }
        write(&mut c, Key::Property(i, property), Value::Number(n));
        Ok(())
    }
    fn get_vector(c, h: i32, p: i32) -> (f32, f32, f32) {
        let (i, property, kind) = property(&c, "get_vector", h, p)?;
        let Type::Vector(default) = kind else { return wrong_type("get_vector", property) };
        Ok(vec3(match components(&c).value(Key::Property(i, property)) {
            Some(Value::Vector(v)) => v,
            _ => [default; 3],
        }))
    }
    fn set_vector(c, h: i32, p: i32, x: f32, y: f32, z: f32) -> () {
        let (i, property, kind) = property(&c, "set_vector", h, p)?;
        let Type::Vector(_) = kind else { return wrong_type("set_vector", property) };
        write(&mut c, Key::Property(i, property), Value::Vector([x, y, z]));
        Ok(())
    }
    fn get_asset(c, h: i32, p: i32) -> (i32) {
        let (i, property, kind) = property(&c, "get_asset", h, p)?;
        let Type::Asset(_) = kind else { return wrong_type("get_asset", property) };
        Ok(match components(&c).value(Key::Property(i, property)) {
            Some(Value::Asset(a)) => handle(a),
            _ => 0,
        })
    }
    fn set_asset(c, h: i32, p: i32, value: i32) -> () {
        let (i, property, kind) = property(&c, "set_asset", h, p)?;
        let Type::Asset(kind) = kind else { return wrong_type("set_asset", property) };
        let value = asset(&c, "set_asset", value, kind)?;
        write(&mut c, Key::Property(i, property), Value::Asset(value));
        Ok(())
    }
    fn text_length(c, h: i32, p: i32) -> (i32) {
        let (i, property, kind) = property(&c, "text_length", h, p)?;
        let Type::Text = kind else { return wrong_type("text_length", property) };
        Ok(components(&c).text(i, property).encode_utf16().count() as i32)
    }
    fn get_text(c, h: i32, p: i32, ptr: i32) -> () {
        let (i, property, kind) = property(&c, "get_text", h, p)?;
        let Type::Text = kind else { return wrong_type("get_text", property) };
        let (memory, ctx) = memory(&mut c, "get_text")?;
        put_text(memory, "get_text", ptr, ctx.scene.components().text(i, property))
    }
    fn set_text(c, h: i32, p: i32, ptr: i32, len: i32) -> () {
        let (i, property, kind) = property(&c, "set_text", h, p)?;
        let Type::Text = kind else { return wrong_type("set_text", property) };
        if len as u32 as usize > TEXT_UNITS {
            return fault(format!("set_text: a text of {} units, more than {TEXT_UNITS}", len as u32));
        }
        let (memory, _) = memory(&mut c, "set_text")?;
        let value = text(units(memory, "set_text", ptr, len, TEXT_UNITS)?);
        write(&mut c, Key::Property(i, property), Value::Text(value));
        Ok(())
    }
    fn blend_shape(c, h: i32, index: i32) -> (f32) {
        let key = shape(&c, "blend_shape", h, index)?;
        Ok(match key.and_then(|k| components(&c).value(k)) {
            Some(Value::Number(n)) => n,
            _ => 0.0,
        })
    }
    fn set_blend_shape(c, h: i32, index: i32, weight: f32) -> () {
        if let Some(key) = shape(&c, "set_blend_shape", h, index)? {
            write(&mut c, key, Value::Number(weight));
        }
        Ok(())
    }

    fn name_id(c, ptr: i32, len: i32) -> (i32) {
        let name = input_name(&mut c, "name_id", ptr, len)?;
        match c.data_mut().scene.components_mut().name_number(name) {
            Some(number) => Ok(number as i32 + 1),
            None => fault(format!("name_id: more than {NAMES} names")),
        }
    }
    fn material_number(c, m: i32, name: i32) -> (f32) {
        let key = material(&c, "material_number", m, name)?;
        Ok(match components(&c).value(key) {
            Some(Value::Number(n)) => n,
            _ => 0.0,
        })
    }
    fn set_material_number(c, m: i32, name: i32, n: f32) -> () {
        let key = material(&c, "set_material_number", m, name)?;
        write(&mut c, key, Value::Number(n));
        Ok(())
    }
    fn material_vector(c, m: i32, name: i32) -> (f32, f32, f32, f32) {
        let key = material(&c, "material_vector", m, name)?;
        Ok(quat(match components(&c).value(key) {
            Some(Value::Color(v)) => v,
            _ => [0.0; 4],
        }))
    }
    fn set_material_vector(c, m: i32, name: i32, x: f32, y: f32, z: f32, w: f32) -> () {
        let key = material(&c, "set_material_vector", m, name)?;
        write(&mut c, key, Value::Color([x, y, z, w]));
        Ok(())
    }
    fn material_asset(c, m: i32, name: i32) -> (i32) {
        let key = material(&c, "material_asset", m, name)?;
        Ok(match components(&c).value(key) {
            Some(Value::Asset(a)) => handle(a),
            _ => 0,
        })
    }
    fn set_material_asset(c, m: i32, name: i32, texture: i32) -> () {
        let key = material(&c, "set_material_asset", m, name)?;
        let texture = asset(&c, "set_material_asset", texture, AssetKind::Texture)?;
        write(&mut c, key, Value::Asset(texture));
        Ok(())
    }
    fn set_material_matrix(c, m: i32, name: i32, column: i32, x: f32, y: f32, z: f32, w: f32) -> () {
        let key = material(&c, "set_material_matrix", m, name)?;
        if column as u32 > 3 {
            return fault(format!("set_material_matrix: no column {column}"));
        }
        let mut matrix = match components(&c).value(key) {
            Some(Value::Matrix(matrix)) => matrix,
            _ => [0.0; 16],
        };
        matrix[4 * column as usize..][..4].copy_from_slice(&[x, y, z, w]);
        // What was kept is finite, so this is refused only for these four.
        write(&mut c, key, Value::Matrix(matrix));
        Ok(())
    }

    fn play(c, h: i32) -> () {
        let i = component(&c, "play", h, Kind::AudioSource.bit())?;
        deed(&mut c, Deed::Play(i));
        Ok(())
    }
    fn stop(c, h: i32) -> () {
        let i = component(&c, "stop", h, Kind::AudioSource.bit())?;
        deed(&mut c, Deed::Stop(i));
        Ok(())
    }
    fn play_one_shot(c, h: i32, clip: i32, volume: f32) -> () {
        let object = component(&c, "play_one_shot", h, Kind::AudioSource.bit())?;
        if let Some(clip) = asset(&c, "play_one_shot", clip, AssetKind::Clip)? {
            deed(&mut c, Deed::OneShot { object, clip, volume });
        }
        Ok(())
    }
    fn play_at(c, clip: i32, x: f32, y: f32, z: f32, volume: f32) -> () {
        if let Some(clip) = asset(&c, "play_at", clip, AssetKind::Clip)? {
            deed(&mut c, Deed::PlayAt { clip, at: [x, y, z], volume });
        }
        Ok(())
    }
    fn render_probe(c, h: i32) -> () {
        let i = component(&c, "render_probe", h, Kind::ReflectionProbe.bit())?;
        deed(&mut c, Deed::RenderProbe(i));
        Ok(())
    }
    fn drop(c, h: i32) -> () {
        let i = component(&c, "drop", h, Kind::Pickup.bit())?;
        deed(&mut c, Deed::Drop(i));
        Ok(())
    }

    fn player_count(c) -> (i32) { Ok(c.data().players.count() as i32) }
    fn player_at(c, n: i32) -> (i32) {
        // Below 0 is a huge index, past the end like any other.
        Ok(c.data().players.at(n as u32 as usize).map_or(0, |p| p.number as i32))
    }
    fn player_number(c, p: i32, what: i32) -> (f32) {
        match c.data().players.value(p as u32, what as u32) {
            Some(value) => Ok(value),
            None => fault(format!("player_number: no value {what}")),
        }
    }
    fn set_player_number(c, p: i32, what: i32, value: f32) -> () {
        if !c.data_mut().players.set_value(p as u32, what as u32, value) {
            return fault(format!("set_player_number: no value {what}"));
        }
        Ok(())
    }
    fn player_name_length(c, p: i32) -> (i32) {
        Ok(c.data().players.name(p as u32).encode_utf16().count() as i32)
    }
    fn player_name(c, p: i32, ptr: i32) -> () {
        let (memory, ctx) = memory(&mut c, "player_name")?;
        put_text(memory, "player_name", ptr, ctx.players.name(p as u32))
    }
    fn player_point(c, p: i32, number: i32) -> (f32, f32, f32) { Ok(vec3(place(&c, p, number).0)) }
    fn player_turn(c, p: i32, number: i32) -> (f32, f32, f32, f32) { Ok(quat(place(&c, p, number).1)) }
    fn pulse(c, hand: i32, seconds: f32, amplitude: f32, frequency: f32) -> () {
        if let hand @ (1 | 2) = hand as u32 {
            deed(&mut c, Deed::Pulse { hand, seconds, amplitude, frequency });
        }
        Ok(())
    }
    fn owner(c, h: i32) -> (i32) {
        let i = object(&c, "owner", h)?;
        Ok(c.data().players.owner(i as u32) as i32)
    }
    fn set_owner(c, h: i32, p: i32) -> () {
        let i = object(&c, "set_owner", h)?;
        c.data_mut().players.set_owner(i as u32, p as u32);
        Ok(())
    }

    fn state(c, ptr: i32, len: i32) -> () {
        let (memory, ctx) = memory(&mut c, "state")?;
        let Within::Save(given) = &mut ctx.sync.within else { return fault("state: not in save".into()) };
        let (start, len) = (ptr as u32 as usize, len as u32 as usize);
        if len > STATE_BYTES {
            return fault(format!("state: {len} bytes, more than {STATE_BYTES}"));
        }
        let Some(bytes) = memory.get(start..).and_then(|m| m.get(..len)) else {
            return fault(format!("state: {len} bytes at {start} reach past the memory"));
        };
        *given = Some(bytes.to_vec());
        Ok(())
    }
    fn read_state(c, ptr: i32) -> () {
        let (memory, ctx) = memory(&mut c, "read_state")?;
        match &ctx.sync.within {
            Within::Load(bytes) => put_bytes(memory, "read_state", ptr, bytes),
            Within::Receive(_) if ptr % 2 != 0 => {
                fault(format!("read_state: string at the odd address {}", ptr as u32))
            }
            Within::Receive(units) => put_bytes(memory, "read_state", ptr, units),
            _ => fault("read_state: not in load or receive".into()),
        }
    }
    fn request_state(c, script: i32) -> () {
        c.data_mut().sync.request(script as u32);
        Ok(())
    }
    fn send(c, script: i32, target: i32, ptr: i32, len: i32) -> () {
        let Some(target) = Recipient::from_number(target) else { return fault(format!("send: no target {target}")) };
        if len as u32 as usize > EVENT_UNITS {
            return fault(format!("send: a name of {} units, more than {EVENT_UNITS}", len as u32));
        }
        let (memory, ctx) = memory(&mut c, "send")?;
        let name = text(units(memory, "send", ptr, len, EVENT_UNITS)?);
        ctx.sync.send(&ctx.players, script as u32, target, name);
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
