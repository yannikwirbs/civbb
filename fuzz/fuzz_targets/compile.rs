//! Fuzzes the compiler stages on whatever the glTF importer accepts: prune, atlas, merge, lod, collapse and the audio
//! stage must not panic, and must leave a valid avatar (texture compression is Basis Universal on decoded images; not
//! here).
#![no_main]

use civbb_format::audio::check_clips;
use civbb_format::{Caps, validate};
use civbb_pipeline::{Limits, atlas, collapse, encode_clips, import, lod, merge, prune};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(mut im) = import(data, &Limits::default(), |_| None) else {
        return;
    };
    prune(&mut im.avatar);
    if atlas(&mut im, 4096).is_err() {
        return;
    }
    merge(&mut im.avatar);
    lod(&mut im.avatar);
    collapse(&mut im.avatar);
    let caps = Caps {
        audio_seconds: 1,
        ..Caps::default()
    };
    let (_, clips) = encode_clips(&mut im, &caps);
    im.blobs.extend(clips);
    let blobs = &im.blobs;
    let clip = |id| blobs.get(&id).map(Vec::as_slice);
    if let Err(e) = check_clips(&im.avatar.audio, &caps, clip) {
        panic!("the audio stage made an invalid clip: {e}");
    }
    if let Err(errors) = validate(&im.avatar, &Caps::default(), |id| blobs.contains_key(&id)) {
        panic!("the stages made an invalid avatar: {errors:?}");
    }
});
