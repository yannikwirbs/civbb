//! Fuzzes bounded CBOR decoding of a document, avatar or item, followed by validation, and the check of an audio clip's blob.
#![no_main]

use civbb_format::audio::OpusClip;
use civbb_format::{Caps, Document, cbor, validate};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(clip) = OpusClip::parse(data) {
        let packets: Vec<Vec<u8>> = clip.packets().map(<[u8]>::to_vec).collect();
        let written = OpusClip::write(clip.channels, clip.pre_skip, clip.samples, &packets);
        assert_eq!(written.as_deref(), Ok(data));
    }
    if let Ok(a) = cbor::from_slice::<Document>(data, 16 << 20, 256 << 20) {
        let _ = validate(&a, &Caps::of(a.kind()), |_| true);
    }
});
