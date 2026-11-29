//! Fuzzes every network message decoder and stream framing; whatever decodes must re-encode to the same bytes.
#![no_main]

use civbb_protocol::{ClientControl, ClientDatagram, Message, ServerControl, ServerDatagram, frame};
use libfuzzer_sys::fuzz_target;

fn check<M: Message + std::fmt::Debug>(data: &[u8]) {
    if let Ok(m) = M::decode(data) {
        assert_eq!(m.encode(), data, "{m:?} is not canonical");
    }
    if let Ok(Some((m, used))) = frame::decode::<M>(data) {
        assert_eq!(frame::encode(&m), &data[..used], "{m:?} frame is not canonical");
    }
}

fuzz_target!(|data: &[u8]| {
    check::<ClientControl>(data);
    check::<ServerControl>(data);
    check::<ClientDatagram>(data);
    check::<ServerDatagram>(data);
});
