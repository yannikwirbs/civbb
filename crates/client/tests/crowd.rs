//! What a world's scripts see of players and do to the local one (ADR 0299).

use civbb_client::vr::Haptics;
use civbb_script_host::Limits;
use civbb_xr::Pulse;

use crate::scripts::{module, runtime, scripted, scripts, until};

#[test]
fn a_script_s_pulse_shakes_the_controller() {
    let wasm = module(
        &["pulse"],
        r#"(func (export "update")
             (call $pulse (i32.const 2) (f32.const 9) (f32.const 0.5) (f32.const -3))
             (call $pulse (i32.const 3) (f32.const 1) (f32.const 1) (f32.const 1)))"#,
    );
    let world = scripted(civbb_corpus::world(), wasm, Limits::default());
    let mut vr = runtime(&world);
    vr.world.init_resource::<Haptics>();
    until(&mut vr, 0.1, |r| r.world.resource::<Haptics>().0[1].is_some());
    let expected = Pulse {
        seconds: 1.0,
        frequency: 0.0,
        amplitude: 0.5,
    };
    assert_eq!(vr.world.resource::<Haptics>().0, [None, Some(expected)]);

    // Without controllers there is nothing to shake, and nothing is missing from what is shown.
    let mut desktop = runtime(&world);
    until(&mut desktop, 0.1, |r| scripts(r).ready());
    for _ in 0..20 {
        desktop.step(0.1);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(scripts(&desktop).unshown().is_empty());
    assert_eq!(scripts(&desktop).trouble(), None);
}
