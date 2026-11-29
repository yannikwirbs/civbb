//! Face tracking (ADR 0132): XR_FB_face_tracking2's or XR_HTC_facial_tracking's trackers where the runtime offers
//! one, and each frame's expression weights as the runtime orders them (the client maps them to Unified Expressions).

use std::ptr;

use crate::xr::sys::Handle as _;
use crate::{Result, xr};

/// XR_FB_face_tracking2's default set: `xr::sys::FaceExpression2FB` order.
pub const FB_EXPRESSIONS: usize = 70;
/// XR_HTC_facial_tracking's eye expressions: `xr::sys::EyeExpressionHTC` order.
pub const HTC_EYES: usize = xr::sys::FACIAL_EXPRESSION_EYE_COUNT_HTC;
/// XR_HTC_facial_tracking's lip expressions: `xr::sys::LipExpressionHTC` order.
pub const HTC_LIPS: usize = xr::sys::FACIAL_EXPRESSION_LIP_COUNT_HTC;

/// One frame's face weights, 0 to 1 each, in the runtime's order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    /// XR_FB_face_tracking2 (Quest Pro and Quest 3 through Link); `eyes` is false when the eye-closing and look
    /// weights do not follow the eyes (no eye tracking).
    Fb {
        /// The weights.
        weights: [f32; FB_EXPRESSIONS],
        /// The eyes' weights are valid.
        eyes: bool,
    },
    /// XR_HTC_facial_tracking (Vive Pro Eye, Focus 3 and the facial tracker); each part `None` while its tracker is
    /// missing or inactive.
    Htc {
        /// The eyes' weights.
        eyes: Option<[f32; HTC_EYES]>,
        /// The lips' and jaw's weights.
        lips: Option<[f32; HTC_LIPS]>,
    },
}

/// The face tracker the runtime gave; dropped before the session.
pub(crate) enum Trackers {
    Fb(xr::sys::FaceTracker2FB, xr::raw::FaceTracking2FB),
    Htc {
        eyes: Option<xr::sys::FacialTrackerHTC>,
        lips: Option<xr::sys::FacialTrackerHTC>,
        fp: xr::raw::FacialTrackingHTC,
    },
}

impl Trackers {
    /// The first face tracker `session` creates: FB's visual one, else HTC's eye and lip trackers; `None` when the
    /// extensions are not enabled or the system tracks no face (creation fails).
    pub(crate) fn new(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> Option<Self> {
        if let Some(fp) = instance.exts().fb_face_tracking2 {
            let mut sources = [xr::sys::FaceTrackingDataSource2FB::VISUAL];
            let info = xr::sys::FaceTrackerCreateInfo2FB {
                ty: xr::sys::FaceTrackerCreateInfo2FB::TYPE,
                next: ptr::null(),
                face_expression_set: xr::sys::FaceExpressionSet2FB::DEFAULT,
                requested_data_source_count: 1,
                requested_data_sources: sources.as_mut_ptr(),
            };
            let mut tracker = xr::sys::FaceTracker2FB::NULL;
            // SAFETY: `fp` was loaded for this instance, the session is live, `info` and `sources` outlive the call.
            if unsafe { (fp.create_face_tracker2)(session.as_raw(), &info, &mut tracker) }.into_raw() >= 0 {
                return Some(Trackers::Fb(tracker, fp));
            }
        }
        let fp = instance.exts().htc_facial_tracking?;
        let create = |kind| {
            let info = xr::sys::FacialTrackerCreateInfoHTC {
                ty: xr::sys::FacialTrackerCreateInfoHTC::TYPE,
                next: ptr::null(),
                facial_tracking_type: kind,
            };
            let mut tracker = xr::sys::FacialTrackerHTC::NULL;
            // SAFETY: as above.
            let r = unsafe { (fp.create_facial_tracker)(session.as_raw(), &info, &mut tracker) };
            (r.into_raw() >= 0).then_some(tracker)
        };
        let eyes = create(xr::sys::FacialTrackingTypeHTC::EYE_DEFAULT);
        let lips = create(xr::sys::FacialTrackingTypeHTC::LIP_DEFAULT);
        (eyes.is_some() || lips.is_some()).then_some(Trackers::Htc { eyes, lips, fp })
    }

    /// The weights at `time`; `None` while the runtime reports them invalid.
    pub(crate) fn face(&self, time: xr::Time) -> Result<Option<Face>> {
        match self {
            Trackers::Fb(tracker, fp) => {
                let mut weights = [0.0; FB_EXPRESSIONS];
                let mut confidences = [0.0; 2];
                let info = xr::sys::FaceExpressionInfo2FB {
                    ty: xr::sys::FaceExpressionInfo2FB::TYPE,
                    next: ptr::null(),
                    time,
                };
                let mut out = xr::sys::FaceExpressionWeights2FB {
                    ty: xr::sys::FaceExpressionWeights2FB::TYPE,
                    next: ptr::null_mut(),
                    weight_count: FB_EXPRESSIONS as u32,
                    weights: weights.as_mut_ptr(),
                    confidence_count: confidences.len() as u32,
                    confidences: confidences.as_mut_ptr(),
                    is_valid: false.into(),
                    is_eye_following_blendshapes_valid: false.into(),
                    data_source: xr::sys::FaceTrackingDataSource2FB::VISUAL,
                    time,
                };
                // SAFETY: the tracker is live, `out`'s arrays hold the counts it names and outlive the call.
                check(unsafe { (fp.get_face_expression_weights2)(*tracker, &info, &mut out) })?;
                let eyes = out.is_eye_following_blendshapes_valid.into();
                Ok(bool::from(out.is_valid).then_some(Face::Fb { weights, eyes }))
            }
            Trackers::Htc { eyes, lips, fp } => {
                fn read<const N: usize>(
                    fp: &xr::raw::FacialTrackingHTC,
                    tracker: Option<xr::sys::FacialTrackerHTC>,
                    time: xr::Time,
                ) -> Result<Option<[f32; N]>> {
                    let Some(tracker) = tracker else { return Ok(None) };
                    let mut weights = [0.0; N];
                    let mut out = xr::sys::FacialExpressionsHTC {
                        ty: xr::sys::FacialExpressionsHTC::TYPE,
                        next: ptr::null(),
                        is_active: false.into(),
                        sample_time: time,
                        expression_count: N as u32,
                        expression_weightings: weights.as_mut_ptr(),
                    };
                    // SAFETY: the tracker is live, `weights` holds the count `out` names and outlives the call.
                    check(unsafe { (fp.get_facial_expressions)(tracker, &mut out) })?;
                    Ok(bool::from(out.is_active).then_some(weights))
                }
                let (eyes, lips) = (read(fp, *eyes, time)?, read(fp, *lips, time)?);
                Ok((eyes.is_some() || lips.is_some()).then_some(Face::Htc { eyes, lips }))
            }
        }
    }
}

fn check(r: xr::sys::Result) -> Result<()> {
    if r.into_raw() < 0 { Err(r.into()) } else { Ok(()) }
}

impl Drop for Trackers {
    fn drop(&mut self) {
        match self {
            // SAFETY: each tracker was created by this value and is destroyed once, before its session.
            Trackers::Fb(tracker, fp) => unsafe {
                (fp.destroy_face_tracker2)(*tracker);
            },
            Trackers::Htc { eyes, lips, fp } => {
                for t in [eyes, lips].into_iter().flatten() {
                    // SAFETY: as above.
                    unsafe { (fp.destroy_facial_tracker)(*t) };
                }
            }
        }
    }
}
