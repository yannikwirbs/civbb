//! Shared buffers handed out in ranges of elements: first fit, freed ranges merge with their free neighbours, and a
//! full pool moves to larger buffers with a copy on the GPU (ADR 0163).

use ash::vk;

use crate::{Buffer, Context, Error, MemoryLocation, Result};

/// Which elements `0..capacity` are taken.
#[derive(Debug, Default)]
struct Ranges {
    capacity: u32,
    used: u32,
    /// First element and length of each free range, ascending; no two touch.
    free: Vec<(u32, u32)>,
}

impl Ranges {
    /// Takes the first `n` elements in a row that are free; 0 for none.
    fn alloc(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        let i = self.free.iter().position(|&(_, len)| len >= n)?;
        let (first, len) = self.free[i];
        if len == n {
            self.free.remove(i);
        } else {
            self.free[i] = (first + n, len - n);
        }
        self.used += n;
        Some(first)
    }

    /// Gives back what [`Ranges::alloc`] returned for `n`.
    ///
    /// # Panics
    ///
    /// If part of it is free already or it is not in the pool.
    fn free(&mut self, first: u32, n: u32) {
        if n == 0 {
            return;
        }
        let i = self.free.partition_point(|&(f, _)| f < first);
        let before = i.checked_sub(1).map(|b| self.free[b]);
        let after = self.free.get(i).copied();
        assert!(
            before.is_none_or(|(f, len)| f + len <= first)
                && after.is_none_or(|(f, _)| first + n <= f)
                && first + n <= self.capacity,
            "range {first}+{n} freed twice"
        );
        let joins_before = before.is_some_and(|(f, len)| f + len == first);
        let joins_after = after.is_some_and(|(f, _)| first + n == f);
        match (joins_before, joins_after) {
            (true, true) => {
                self.free[i - 1].1 += n + self.free[i].1;
                self.free.remove(i);
            }
            (true, false) => self.free[i - 1].1 += n,
            (false, true) => self.free[i] = (first, n + self.free[i].1),
            (false, false) => self.free.insert(i, (first, n)),
        }
        self.used -= n;
    }

    /// Drops the free elements at the end; whether there were any.
    fn trim(&mut self) -> bool {
        let last = self.free.pop_if(|&mut (first, len)| first + len == self.capacity);
        if let Some((first, _)) = last {
            self.capacity = first;
        }
        last.is_some()
    }

    /// Adds free elements at the end, up to `capacity` in total.
    fn grow(&mut self, capacity: u32) {
        let (old, n) = (self.capacity, capacity - self.capacity);
        self.capacity = capacity;
        self.used += n;
        self.free(old, n);
    }
}

/// One of a pool's buffers: its name, bytes per element and usage.
pub(crate) type Kind = (&'static str, u64, vk::BufferUsageFlags);

/// Buffers holding the same elements (as rest vertices and their attributes), allocated together.
pub(crate) struct Pool {
    ranges: Ranges,
    kinds: Vec<Kind>,
    buffers: Vec<Buffer>,
    /// Whether the contents outlive a frame, so growing copies them.
    kept: bool,
}

impl Pool {
    /// Buffers of `capacity` elements. `kept`: their contents outlive a frame.
    pub(crate) fn new(ctx: &Context, capacity: u32, kept: bool, kinds: Vec<Kind>) -> Result<Self> {
        let mut ranges = Ranges::default();
        ranges.grow(capacity);
        Ok(Pool {
            buffers: create(ctx, capacity, &kinds)?,
            ranges,
            kinds,
            kept,
        })
    }

    pub(crate) fn buffer(&self, i: usize) -> &Buffer {
        &self.buffers[i]
    }

    /// Elements it has room for.
    pub(crate) fn capacity(&self) -> u32 {
        self.ranges.capacity
    }

    /// Elements taken.
    pub(crate) fn used(&self) -> u32 {
        self.ranges.used
    }

    /// Makes room for `n` more elements in total (not in one range); buffers it outgrows go to `outgrown`.
    pub(crate) fn reserve(&mut self, ctx: &Context, n: u32, outgrown: &mut Vec<Buffer>) -> Result<()> {
        match self.used().checked_add(n) {
            Some(need) if need <= self.capacity() => Ok(()),
            need => self.grow(ctx, need, outgrown),
        }
    }

    /// Takes `n` elements in a row and returns the first, growing when no free range is long enough; buffers it
    /// outgrows go to `outgrown`.
    pub(crate) fn alloc(&mut self, ctx: &Context, n: usize, outgrown: &mut Vec<Buffer>) -> Result<u32> {
        let n = u32::try_from(n).map_err(|_| self.too_large())?;
        if let Some(first) = self.ranges.alloc(n) {
            return Ok(first);
        }
        self.grow(ctx, self.capacity().checked_add(n), outgrown)?;
        Ok(self.ranges.alloc(n).expect("grown by n"))
    }

    /// Gives back what [`Pool::alloc`] returned for `n`.
    pub(crate) fn free(&mut self, first: u32, n: u32) {
        self.ranges.free(first, n);
    }

    /// Moves to buffers of `need` elements (`None` past `u32`), or twice the old ones if that is more and fits.
    fn grow(&mut self, ctx: &Context, need: Option<u32>, outgrown: &mut Vec<Buffer>) -> Result<()> {
        let need = need.ok_or_else(|| self.too_large())?;
        let twice = self.capacity().saturating_mul(2);
        let mut capacity = need.max(twice);
        let mut moved = self.move_to(ctx, capacity, outgrown);
        if need < capacity && matches!(moved, Err(Error::Memory(_))) {
            capacity = need;
            moved = self.move_to(ctx, capacity, outgrown);
        }
        moved?;
        self.ranges.grow(capacity);
        Ok(())
    }

    /// Moves to buffers that end with the last element taken; the old ones go to `outgrown`.
    pub(crate) fn trim(&mut self, ctx: &Context, outgrown: &mut Vec<Buffer>) -> Result<()> {
        let old = self.capacity();
        if self.ranges.trim()
            && let Err(e) = self.move_to(ctx, self.capacity(), outgrown)
        {
            self.ranges.grow(old);
            return Err(e);
        }
        Ok(())
    }

    /// Replaces the buffers by ones of `capacity` elements holding what fits of the old contents.
    fn move_to(&mut self, ctx: &Context, capacity: u32, outgrown: &mut Vec<Buffer>) -> Result<()> {
        let new = create(ctx, capacity, &self.kinds)?;
        if self.kept
            && let Err(e) = copy(ctx, &self.buffers, &new)
        {
            // SAFETY: `one_shot` waited for the copy, or never submitted it.
            new.into_iter().for_each(|b| unsafe { ctx.destroy_buffer(b) });
            return Err(e);
        }
        outgrown.extend(std::mem::replace(&mut self.buffers, new));
        Ok(())
    }

    fn too_large(&self) -> Error {
        Error::Memory(format!("{} past 2^32 elements", self.kinds[0].0))
    }

    /// # Safety
    ///
    /// The GPU no longer uses the buffers.
    pub(crate) unsafe fn destroy(self, ctx: &Context) {
        for b in self.buffers {
            // SAFETY: per the contract.
            unsafe { ctx.destroy_buffer(b) };
        }
    }
}

/// A buffer of `capacity` elements per kind.
fn create(ctx: &Context, capacity: u32, kinds: &[Kind]) -> Result<Vec<Buffer>> {
    let copied = vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST;
    let mut buffers = Vec::with_capacity(kinds.len());
    for &(name, stride, usage) in kinds {
        let size = u64::from(capacity) * stride;
        match ctx.create_buffer(name, size, usage | copied, MemoryLocation::GpuOnly) {
            Ok(b) => buffers.push(b),
            Err(e) => {
                // SAFETY: nothing used them yet.
                buffers.into_iter().for_each(|b| unsafe { ctx.destroy_buffer(b) });
                return Err(e);
            }
        }
    }
    Ok(buffers)
}

/// Copies as much of each of `old` as its `new` holds, after every write submitted so far, and waits for it.
fn copy(ctx: &Context, old: &[Buffer], new: &[Buffer]) -> Result<()> {
    use vk::AccessFlags2 as A;
    use vk::PipelineStageFlags2 as S;
    ctx.one_shot(|d, cmd| {
        let barrier = |src_stage, src, dst_stage, dst| {
            let b = [vk::MemoryBarrier2::default()
                .src_stage_mask(src_stage)
                .src_access_mask(src)
                .dst_stage_mask(dst_stage)
                .dst_access_mask(dst)];
            // SAFETY: `cmd` is recording outside a rendering scope.
            unsafe { d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b)) };
        };
        barrier(S::ALL_COMMANDS, A::MEMORY_WRITE, S::COPY, A::TRANSFER_READ);
        for (old, new) in old.iter().zip(new) {
            let region = [vk::BufferCopy::default().size(old.size.min(new.size))];
            // SAFETY: both buffers are alive and at least that large.
            unsafe { d.cmd_copy_buffer(cmd, old.handle, new.handle, &region) };
        }
        barrier(
            S::COPY,
            A::TRANSFER_WRITE,
            S::ALL_COMMANDS,
            A::MEMORY_READ | A::MEMORY_WRITE,
        );
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(capacity: u32) -> Ranges {
        let mut r = Ranges::default();
        r.grow(capacity);
        r
    }

    #[test]
    fn an_unfragmented_pool_hands_out_ranges_in_order() {
        let mut r = ranges(10);
        assert_eq!([r.alloc(4), r.alloc(0), r.alloc(6)], [Some(0), Some(0), Some(4)]);
        assert_eq!((r.alloc(1), r.used, r.free.len()), (None, 10, 0));
        r.grow(12);
        assert_eq!((r.alloc(2), r.used), (Some(10), 12));
    }

    #[test]
    fn trimming_ends_after_the_last_element_taken() {
        let mut r = ranges(10);
        for _ in 0..3 {
            r.alloc(3);
        }
        r.free(0, 3);
        r.free(6, 3);
        assert!(r.trim());
        assert_eq!((r.capacity, r.used, &r.free[..]), (6, 3, &[(0, 3)][..]));
        assert!(!r.trim(), "a hole before what is taken stays");
        r.grow(8);
        assert_eq!((r.alloc(3), r.alloc(2), r.used), (Some(0), Some(6), 8));
    }

    #[test]
    fn freed_ranges_merge_whatever_the_order() {
        for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let mut r = ranges(9);
            for _ in 0..3 {
                r.alloc(3);
            }
            for i in order {
                r.free(i * 3, 3);
            }
            assert_eq!((&r.free[..], r.used), (&[(0, 9)][..], 0), "{order:?}");
        }
    }

    /// Random takes and frees against a plain map of the elements.
    #[test]
    fn ranges_never_overlap() {
        let mut r = ranges(200);
        let mut taken: Vec<(u32, u32)> = Vec::new();
        let mut owned = [false; 200];
        let mut seed = 1_u32;
        for _ in 0..5000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = seed >> 8;
            if x.is_multiple_of(2) && !taken.is_empty() {
                let (first, n) = taken.swap_remove((x >> 4) as usize % taken.len());
                r.free(first, n);
                owned[first as usize..(first + n) as usize].fill(false);
            } else {
                let n = 1 + (x >> 4) % 30;
                let longest = owned.split(|&o| o).map(<[bool]>::len).max().unwrap_or(0);
                let got = r.alloc(n);
                assert_eq!(
                    got.is_some(),
                    longest >= n as usize,
                    "first fit finds any hole that holds {n}"
                );
                if let Some(first) = got {
                    let slots = &mut owned[first as usize..(first + n) as usize];
                    assert!(!slots.contains(&true));
                    slots.fill(true);
                    taken.push((first, n));
                }
            }
            assert_eq!(r.used as usize, owned.iter().filter(|&&o| o).count());
        }
    }

    #[test]
    #[should_panic(expected = "freed twice")]
    fn a_double_free_panics() {
        let mut r = ranges(8);
        r.alloc(8);
        r.free(2, 4);
        r.free(4, 1);
    }
}
