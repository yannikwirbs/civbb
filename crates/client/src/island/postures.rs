//! Where each posture has an avatar's eyes: its animator run once, standing still (ADR 0333).

use std::panic::{AssertUnwindSafe, catch_unwind};

use civbb_anim::constraint::Scratch;
use civbb_anim::defaults::POSE;
use civbb_anim::{Controller, Instance};
use civbb_core::math::{Pose, add, conj, evenly_scaled, length, rotate, scale, sub, world_matrices, world_poses_into};
use civbb_format::math::{Transform, Vec3};

use super::Model;
use crate::player::{FloorPose, Input, Player, Posture};
use crate::station::Station;

/// The length of one step in seconds: the poses held are still or slow, so coarse ones do.
const DT: f32 = 0.1;
/// So many steps, 6 s, the avatar stands before anything counts: some animators do nothing for the first 4 to 5 s.
const WAKES: u32 = 60;
/// So many, 2 s, a posture is taken up before it counts.
const SETTLES: u32 = 20;
/// So many, 8 s, the head is watched: a whole period of a slow idle, whose sway cancels out then.
const WATCHED: u32 = 80;
/// Every so many steps the head is looked at.
const EVERY: u32 = 5;

/// How far from the viewpoint the eyes rest, in avatar space, per posture other than standing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leans {
    /// Crouching.
    pub crouching: Vec3,
    /// Lying prone.
    pub prone: Vec3,
    /// In a seat.
    pub seated: Vec3,
    /// Sitting on the floor.
    pub sitting: Vec3,
    /// Lying on the back.
    pub lying: Vec3,
}

impl Model {
    /// Where the eyes rest in each posture. The first call runs the animator for that, for longer than a frame: whoever
    /// loads the player's own avatar makes it there, off the main thread. An animator that makes it panic has none.
    pub fn leans(&self) -> &Leans {
        self.leans.get_or_init(|| {
            let measured = catch_unwind(AssertUnwindSafe(|| self.measure()));
            measured.ok().flatten().unwrap_or_default()
        })
    }

    /// [`Model::leans`] if they were measured: never waits.
    pub fn leans_known(&self) -> Option<&Leans> {
        self.leans.get()
    }

    /// `None` without an animator, a humanoid head or a viewpoint.
    fn measure(&self) -> Option<Leans> {
        if self.viewpoint[1] <= 0.0 {
            return None;
        }
        let mut run = Run {
            model: self,
            controller: self.controller.as_ref()?,
            head: self.head.as_ref()?.0 as usize,
            locals: self.rest.clone(),
            active: self.active.clone(),
            world: Vec::with_capacity(self.rest.len()),
            scratch: Scratch::default(),
        };
        let still = Player::default();
        let mut standing = Instance::new(run.controller, true);
        run.set(&mut standing, &still);
        run.skip(&mut standing, WAKES);
        // The viewpoint as the head has it, then where the head takes that.
        let viewpoint = self.viewpoint;
        let held = run.mean(&mut standing, |head| rotate(conj(head.rot), sub(viewpoint, head.pos)));
        let mut lean = |player: Player| {
            let mut animator = standing.clone();
            run.set(&mut animator, &player);
            run.skip(&mut animator, SETTLES);
            let eye = run.mean(&mut animator, |head| add(head.pos, rotate(head.rot, held)));
            let lean = sub(eye, viewpoint);
            // Also not for an animator that throws the head away.
            match length(lean) <= 2.0 * viewpoint[1] {
                true => lean,
                false => [0.0; 3],
            }
        };
        let posture = |posture| Player { posture, ..still };
        let floor = |pose| Player {
            floor_pose: Some(pose),
            ..still
        };
        let seat = Station {
            seat: [0.0; 3],
            yaw: 0.0,
            exit: [0.0; 3],
            seated: true,
        };
        Some(Leans {
            crouching: lean(posture(Posture::Crouching)),
            prone: lean(posture(Posture::Prone)),
            seated: lean(Player {
                station: Some(seat),
                ..still
            }),
            sitting: lean(floor(FloorPose::Sitting)),
            lying: lean(floor(FloorPose::Lying)),
        })
    }
}

/// The animator and the constraints of a model alone, and the buffers they write.
struct Run<'a> {
    model: &'a Model,
    controller: &'a Controller,
    head: usize,
    locals: Vec<Transform>,
    active: Vec<bool>,
    world: Vec<Pose>,
    scratch: Scratch,
}

impl Run<'_> {
    /// Gives `animator` what `player` would, standing still.
    fn set(&self, animator: &mut Instance, player: &Player) {
        for (p, v) in player.platform_values(&Input::default(), self.model.viewpoint[1]) {
            animator.set_platform(self.controller, p, v);
        }
        if let Some(e) = self.controller.state.find(POSE) {
            animator.params[e as usize] = FloorPose::value(player.floor_pose);
        }
    }

    fn skip(&self, animator: &mut Instance, steps: u32) {
        for _ in 0..steps {
            animator.update(self.controller, DT);
        }
    }

    /// The mean of what `of` makes of the head, over [`WATCHED`].
    fn mean(&mut self, animator: &mut Instance, of: impl Fn(Pose) -> Vec3) -> Vec3 {
        let times = WATCHED / EVERY;
        let mut sum = [0.0; 3];
        for _ in 0..times {
            self.skip(animator, EVERY);
            sum = add(sum, of(self.head(animator)));
        }
        scale(sum, 1.0 / times as f32)
    }

    /// The head's place in avatar space.
    fn head(&mut self, animator: &Instance) -> Pose {
        let m = self.model;
        self.locals.copy_from_slice(&m.rest);
        self.active.copy_from_slice(&m.active);
        animator.write_nodes(self.controller, &mut self.locals, &mut self.active);
        animator.write_constraints(self.controller, &m.constraints, &mut self.scratch);
        m.constraints.evaluate(&mut self.locals, &mut self.scratch);
        world_poses_into(&m.parents, Pose::IDENTITY, &self.locals, &mut self.world);
        let mut head = self.world[self.head];
        if !evenly_scaled(&self.locals) {
            let matrix = world_matrices(&m.parents, Pose::IDENTITY, &self.locals)[self.head];
            head.pos = [matrix[12], matrix[13], matrix[14]];
        }
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avatar_that_panics_while_measured_has_no_leans() {
        let mut model = Model::new(&civbb_corpus::generate(&civbb_corpus::lean()));
        assert!(model.measure().is_some());
        model.rest.clear();
        assert_eq!(model.leans(), &Leans::default());
        assert!(model.leans_known().is_some());
    }
}
