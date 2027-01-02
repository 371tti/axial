//! Deadlines are local to an output. Only the first runnable slot is executed.
use std::{
    cmp::Reverse,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default)]
pub(super) struct Estimate(Option<Duration>);

impl Estimate {
    pub fn observe(&mut self, sample: Duration) {
        self.0 = Some(match self.0 {
            Some(old) if old > sample => {
                old - Duration::from_nanos_u128((old - sample).as_nanos().div_ceil(64))
            }
            _ => sample,
        });
    }

    pub fn prediction(self, margin: Duration) -> Option<Duration> {
        self.0.map(|cost| cost + margin)
    }

    pub fn budget(self, initial_us: u64, margin: Duration) -> Duration {
        self.0.unwrap_or(Duration::from_micros(initial_us)) + margin
    }
}

fn advance(tick: Instant, period: Duration, from: Instant) -> Instant {
    tick + Duration::from_nanos_u128((from - tick).as_nanos().next_multiple_of(period.as_nanos()))
}

#[derive(Clone, Copy)]
pub(super) struct Opportunity {
    pub at: Instant,
    pub nominal: Instant,
    pub period: Duration,
    pub priority: i32,
    pub grid: Option<(Instant, Duration)>,
}

// First nominal tick whose rounded display time is at least 'from'.
// A 15 ms period on a 10 ms display needs 20, 30, 50, ... ms.
fn tick(
    next: Instant,
    period: Duration,
    grid: Option<(Instant, Duration)>,
    from: Instant,
) -> (Instant, Instant) {
    let Some((origin, mode)) = grid else {
        let at = advance(next, period, from);
        return (at, at);
    };
    let previous = advance(origin + mode, mode, from) - mode;
    let nominal = advance(next, period, previous + Duration::from_nanos(1));
    (nominal, advance(origin + mode, mode, nominal))
}

impl Opportunity {
    fn selection(self, output: usize) -> Selection {
        Selection {
            at: self.at,
            output,
            tick: self.nominal,
        }
    }

    pub fn advance_to(&mut self, after: Instant, last: Option<Instant>) {
        // Preparation can move when outputs contend. Once a tick is used,
        // moving it later (or a small vblank correction) cannot grant it again.
        let next = last.map_or(self.nominal, |last| {
            advance(self.nominal, self.period, last + self.period / 2)
        });
        if next == self.nominal && self.at >= after {
            return;
        }
        let display = self.grid.map_or(self.nominal, |(origin, mode)| {
            advance(origin + mode, mode, self.nominal)
        });
        let (nominal, at) = tick(next, self.period, self.grid, display + (after - self.at));
        self.nominal = nominal;
        self.at += at - display;
    }
}

#[derive(Clone, Copy)]
struct Target {
    nominal: Instant,
    submit: Instant,
}

pub(super) struct FrameClock {
    mode: Duration,
    requested: Option<Duration>,
    priority: Option<i32>,
    next: Option<Instant>,
    flip: Option<Instant>,
    pending: Option<Target>,
    planned: Option<Instant>,
    prepare: Estimate,
    delivery: Estimate,
}

impl FrameClock {
    pub fn new(millihz: u32) -> Self {
        Self {
            mode: Duration::from_nanos(1_000_000_000_000 / u64::from(millihz)),
            requested: None,
            priority: Some(0),
            next: None,
            flip: None,
            pending: None,
            planned: None,
            prepare: Estimate::default(),
            delivery: Estimate::default(),
        }
    }

    pub fn configure(&mut self, output: &axial_config::OutputConfig) {
        let period = output
            .sync_period_us
            .map(|us| Duration::from_micros(us.get().into()));
        if self.requested != period || self.priority.is_some() != output.sync {
            let anchor = self
                .flip
                .or_else(|| self.next.map(|next| next - self.period()));
            self.skip();
            self.requested = period;
            self.next = anchor.map(|last| last + self.period());
        }
        self.priority = output.sync.then_some(output.sync_priority);
    }

    pub fn mode_changed(&mut self, millihz: u32) {
        *self = Self {
            requested: self.requested,
            priority: self.priority,
            ..Self::new(millihz)
        };
    }

    pub fn restart(&mut self) {
        self.next = None;
        self.flip = None;
        self.skip();
    }

    pub fn period(&self) -> Duration {
        self.requested.unwrap_or(self.mode).max(self.mode)
    }

    pub fn presented(&mut self, at: Instant) {
        self.flip = Some(at);
        if self.period() == self.mode || self.next.is_none() {
            let next = at + self.period();
            if let Some(prev) = self.next.replace(next)
                && let Some(target) = &mut self.pending
            {
                // Reservations made before the flip follow the measured phase.
                let lead = target.nominal - target.submit;
                target.nominal = next + (target.nominal - prev);
                target.submit = target.nominal - lead;
            }
        }
    }

    pub fn complete(&mut self, submitted: Instant, delivered: Instant, headless: bool) {
        self.delivery.observe(delivered - submitted);
        if headless && self.next.is_none() {
            self.next = Some(delivered + self.period());
        }
    }

    // Preserve the nominal cadence across contention and vblank rounding.
    // Only a new request can skip a missed deadline.
    fn target(&self, now: Instant, margin: Duration) -> Option<Target> {
        self.priority?;
        if let Some(target) = self.pending {
            return Some(target);
        }
        let next = self.next?;
        let lead = self.delivery.budget(1400, margin);
        let (nominal, display) = tick(next, self.period(), self.grid(), now + lead);
        Some(Target {
            nominal,
            submit: display - lead,
        })
    }

    fn grid(&self) -> Option<(Instant, Duration)> {
        // Native mode already tracks the last measured vblank directly.
        self.flip
            .filter(|_| self.period() != self.mode)
            .map(|at| (at, self.mode))
    }

    pub fn opportunity(&self, now: Instant, margin: Duration) -> Option<Opportunity> {
        let target = self.target(now, margin)?;
        Some(Opportunity {
            at: self
                .planned
                .unwrap_or_else(|| target.submit - self.prepare.budget(400, margin)),
            nominal: target.nominal,
            priority: self.priority?,
            period: self.period(),
            grid: self.grid(),
        })
    }

    pub fn request(&mut self, index: usize, now: Instant, margin: Duration) -> Slot {
        let cpu = self.prepare.budget(400, margin);
        self.pending = self.target(now, margin);
        Slot {
            index,
            priority: self.priority,
            submit: self.pending.map_or(now + cpu, |t| t.submit),
            cpu,
            gpu: self.delivery.budget(1400, margin),
        }
    }

    pub fn planned(&mut self, at: Option<Instant>) {
        self.planned = at;
    }

    pub fn skip(&mut self) {
        self.planned = None;
        self.pending = None;
    }

    pub fn submitted(&mut self, prepared: Duration) {
        self.prepare.observe(prepared);
        self.planned = None;
        if let Some(target) = self.pending.take() {
            self.next = Some(target.nominal + self.period());
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Slot {
    pub index: usize,
    pub priority: Option<i32>,
    submit: Instant,
    cpu: Duration,
    gpu: Duration,
}

impl Slot {
    pub fn start(self) -> Instant {
        self.submit - self.cpu
    }
    fn end(self) -> Instant {
        self.submit + self.gpu
    }
}

// Stable ties retain the caller's rotating order. Backfill a priority group
// from its last deadline, then insert into the time-ordered prefix in place.
pub(super) fn plan(now: Instant, jobs: &mut [Slot]) {
    jobs.sort_by_key(|s| (Reverse(s.priority), s.priority.map(|_| (s.end(), s.submit))));
    for group in jobs.chunk_by_mut(|a, b| a.priority == b.priority) {
        if group[0].priority.is_some() {
            let mut next = None;
            for job in group.iter_mut().rev() {
                if let Some(start) = next {
                    job.submit = job.submit.min(start - job.gpu);
                }
                next = Some(job.start());
            }
        }
    }
    let top = jobs.first().and_then(|s| s.priority);
    for i in 0..jobs.len() {
        let job = jobs[i];
        let mut earliest = now + job.cpu;
        let mut before = None;
        let mut pos = 0;
        // The highest rank was already packed in order. Lower ranks can use gaps.
        if i > 0 && (top == job.priority || jobs[i - 1].end() <= job.start()) {
            earliest = jobs[i - 1].end() + job.cpu;
            pos = i;
        } else {
            for other in &jobs[..i] {
                let limit = other.start() - job.gpu;
                if earliest <= limit {
                    if job.submit <= limit {
                        break;
                    }
                    before = Some((pos, limit));
                }
                earliest = other.end() + job.cpu;
                pos += 1;
            }
        }
        let after = earliest.max(job.submit);
        let (index, submit) = before
            .filter(|&(_, at)| job.submit - at <= after - job.submit)
            .unwrap_or((pos, after));
        jobs[i].submit = submit;
        jobs[index..=i].rotate_right(1);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Selection {
    pub at: Instant,
    pub output: usize,
    pub tick: Instant,
}

pub(super) type Clocks = smallvec::SmallVec<[(usize, Opportunity); 2]>;
pub(super) type Ticks = smallvec::SmallVec<[(usize, Instant); 2]>;

// Group by the nominal cadence. Adjusting a frame's preparation time cannot
// grant a second callback for a tick that was already included in a group.
pub(super) fn shared(mut clocks: Clocks, after: Instant, previous: &Ticks) -> (Selection, Ticks) {
    let priority = clocks
        .iter()
        .map(|(_, c)| c.priority)
        .max()
        .expect("Shared frame callback selection requires at least one synchronized output");
    // Both lists follow viewport registration order, including after hotplug.
    // Intersect them once rather than scanning all previous ticks per output.
    let mut previous = previous.iter().peekable();
    clocks.retain(|(_, c)| c.priority == priority);
    for (id, c) in &mut clocks {
        while previous.next_if(|(i, _)| *i < *id).is_some() {}
        let last = previous.peek().filter(|(i, _)| *i == *id).map(|(_, t)| *t);
        c.advance_to(after, last);
    }
    let &(owner, fast) = clocks
        .iter()
        .min_by_key(|(id, c)| (c.period, c.nominal, *id))
        .expect("Priority filtering must retain at least one frame callback owner");
    let mut target = fast.selection(owner);
    let mut ticks = Ticks::new();
    let half = fast.period / 2;
    let group = fast.nominal - half..fast.nominal + half;
    for (id, c) in clocks {
        if group.contains(&c.nominal) {
            if c.at < target.at {
                target = c.selection(id);
            }
            ticks.push((id, c.nominal));
        }
    }
    (target, ticks)
}

#[derive(Clone, Copy)]
pub(super) struct Timer {
    pub target: Selection,
    pub priority: i32,
    pub lead: Duration,
    pub at: Instant,
}

/// The initial time is the earliest permitted notification. Placement updates
/// it in place and leaves the caller's payload untouched.
pub(super) struct Callback<T> {
    pub plan: Timer,
    pub previous: Option<Timer>,
    pub payload: T,
}

pub(super) fn place<T>(
    mode: axial_config::ClientScheduling,
    now: Instant,
    jobs: &[Slot],
    callbacks: &mut [Callback<T>],
) {
    use axial_config::ClientScheduling::{Batch, Hybrid, Immediate};
    if mode == Immediate {
        return;
    }
    callbacks.sort_unstable_by_key(|c| (c.plan.target, Reverse(c.plan.priority)));
    let mut jobs = jobs.iter().peekable();
    let mut free = now;
    for group in callbacks.chunk_by_mut(|a, b| a.plan.target == b.plan.target) {
        let q = group[0].plan.target.at;
        while let Some(job) = jobs.next_if(|job| job.start() < q) {
            free = free.max(job.end());
        }
        // Delivering one rank does not shorten the plan for the others.
        // Replan on a new participant, priority, estimate or conflicting reservation.
        if group.iter().all(|c| {
            c.previous.is_some_and(|t| {
                t.target == c.plan.target
                    && t.priority == c.plan.priority
                    && t.lead == c.plan.lead
                    && t.at >= free.max(c.plan.at)
            })
        }) {
            for c in group {
                c.plan = c
                    .previous
                    .expect("All callbacks in a reused group have a previous plan");
            }
            continue;
        }
        if mode == Batch {
            let at = group.iter().fold(q, |at, c| at.min(q - c.plan.lead));
            if at >= free && group.iter().all(|c| at >= c.plan.at) {
                for c in group {
                    c.plan.at = at;
                }
                continue;
            }
        } else {
            let mut finish = q;
            let mut fits = true;
            for (r, rank) in group
                .chunk_by_mut(|a, b| a.plan.priority == b.plan.priority)
                .enumerate()
            {
                let mut width = Duration::ZERO;
                for c in rank {
                    width = width.max(c.plan.lead);
                    let at = finish - c.plan.lead;
                    fits &= at >= free.max(c.plan.at);
                    c.plan.at = c.plan.at.max(at);
                }
                if mode == Hybrid {
                    width = Duration::from_nanos_u128(width.as_nanos().unbounded_shr(r as u32));
                }
                finish -= width;
            }
            if fits {
                continue;
            }
        }
        // No partial placement. Every proposed time was <= Q - lead, so
        // max also restores each participant's original eligibility bound.
        for c in group {
            c.plan.at = c.plan.at.max(q - c.plan.lead);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Duration as D;

    #[test]
    fn shared_surface_uses_one_tick_and_ignores_lower_priority_views() {
        let start = Instant::now();
        let at = |us| start + Duration::from_micros(us);
        let output = |nominal, q, period, priority| Opportunity {
            nominal: at(nominal),
            at: at(q),
            period: Duration::from_micros(period),
            priority,
            grid: None,
        };
        let fast = output(18180, 16180, 6060, 0);
        let mut slow = output(16667, 14667, 16667, 1);
        let clocks = |a, b| smallvec::smallvec![(0, a), (1, b)];
        let expected = Selection {
            at: at(14667),
            output: 1,
            tick: at(16667),
        };
        let (q, ticks) = shared(clocks(fast, slow), start, &Ticks::new());
        assert_eq!(q, expected);
        assert_eq!(ticks.as_slice(), &[(1, at(16667))]);
        slow.priority = 0;
        let (q, ticks) = shared(clocks(fast, slow), start, &Ticks::new());
        assert_eq!(q, expected);
        assert_eq!(ticks.as_slice(), &[(0, at(18180)), (1, at(16667))]);
        // A plan moved later after a grant. Neither output can send it twice.
        slow.at = at(15000);
        let (next, _) = shared(clocks(fast, slow), q.at, &ticks);
        assert_eq!(next.at, at(22240));
        // Output 0 left the group. Output 1 must still skip its own used tick.
        let (next, _) = shared(smallvec::smallvec![(1, slow)], q.at, &ticks);
        assert_eq!(next.at, at(31667));
    }

    fn callback(now: Instant, output: usize, priority: i32, us: u64) -> Callback<()> {
        let q = now + D::from_millis(10);
        Callback {
            plan: Timer {
                target: Selection {
                    at: q,
                    output,
                    tick: q,
                },
                priority,
                lead: D::from_micros(us),
                at: now,
            },
            previous: None,
            payload: (),
        }
    }

    #[test]
    fn callback_ranks_share_finish_times_and_never_shift_output_reservations() {
        use axial_config::ClientScheduling::*;
        let now = Instant::now();
        let us = D::from_micros;
        // Deliberately interleave two outputs. Equal ranks have unequal costs.
        let run = |mode, jobs: &[Slot]| {
            let mut requests = [
                (0, 1, 2000),
                (1, 0, 3000),
                (0, 3, 2000),
                (0, 2, 2000),
                (0, 2, 1000),
                (0, 0, 2000),
            ]
            .map(|(output, priority, lead)| callback(now, output, priority, lead));
            place(mode, now, jobs, &mut requests);
            requests.sort_unstable_by_key(|c| {
                let p = c.plan;
                (p.target, Reverse(p.priority), Reverse(p.lead))
            });
            requests.map(|c| (c.plan.at - now).as_micros())
        };
        assert_eq!(run(Spread, &[]), [8000, 6000, 7000, 4000, 2000, 7000]);
        assert_eq!(run(Batch, &[]), [8000, 8000, 8000, 8000, 8000, 7000]);
        assert_eq!(run(Hybrid, &[]), [8000, 6000, 7000, 5000, 4500, 7000]);
        let busy = Slot {
            index: 2,
            priority: Some(1),
            submit: now + us(4000),
            cpu: us(300),
            gpu: us(1000),
        };
        for mode in [Spread, Hybrid] {
            assert_eq!(run(mode, &[busy]), [8000, 8000, 9000, 8000, 8000, 7000]);
        }
    }

    #[test]
    fn hybrid_keeps_the_gap_after_an_intermediate_rank_has_been_notified() {
        use axial_config::ClientScheduling::Hybrid;
        let now = Instant::now();
        let mut requests =
            [(2, 2000), (1, 3000), (0, 500)].map(|(priority, us)| callback(now, 0, priority, us));
        place(Hybrid, now, &[], &mut requests);
        let [mut high, middle, mut low] = requests;
        assert_eq!(middle.plan.at, now + D::from_millis(5));
        for c in [&mut high, &mut low] {
            c.previous = Some(c.plan);
            c.plan.at = now;
        }
        let mut remaining = [high, low];
        place(Hybrid, middle.plan.at, &[], &mut remaining);
        assert_eq!(remaining[1].plan.at, now + D::from_millis(6));
    }

    #[test]
    fn mixed_refresh_protects_targets_and_only_shifts_overlaps() {
        let origin = Instant::now();
        let at = |us| origin + D::from_micros(us);
        let slot = |index, priority, target, cost| Slot {
            index,
            priority: Some(priority),
            submit: at(target),
            cpu: D::ZERO,
            gpu: D::from_micros(cost),
        };
        let check = |now, a: Slot, b: Slot, expected: [(usize, u64); 2]| {
            for mut jobs in [[a, b], [b, a]] {
                plan(at(now), &mut jobs);
                let mut slots = jobs.iter();
                for (index, time) in expected {
                    let s = slots.next().expect("scheduled output");
                    assert_eq!((s.index, s.submit), (index, at(time)));
                }
                assert!(jobs[0].start() >= at(now) && jobs[0].end() <= jobs[1].start());
            }
        };
        let fast = |p| slot(0, p, 15680, 2500);
        let slow = |p| slot(1, p, 14170, 2500);
        for p in [0, 1] {
            check(13000, fast(p), slow(0), [(1, 13180), (0, 15680)]);
        }
        check(14000, fast(0), slow(0), [(1, 14000), (0, 16500)]);
        check(14000, fast(1), slow(0), [(0, 15680), (1, 18180)]);
        check(14000, fast(0), slow(1), [(1, 14170), (0, 16670)]);
        check(16000, fast(1), slow(0), [(0, 16000), (1, 18500)]);
        check(
            0,
            slot(0, 0, 2000, 4000),
            slot(1, 0, 3000, 1000),
            [(1, 1000), (0, 2000)],
        );
        // A short transfer still cannot fit when its CPU preparation overlaps.
        let mut low = slot(1, 0, 14000, 1500);
        low.cpu = D::from_micros(500);
        check(14000, fast(1), low, [(0, 15680), (1, 18680)]);
    }

    #[test]
    fn early_flip_corrects_an_already_reserved_next_frame() {
        let start = Instant::now();
        let at = |us| start + D::from_micros(us);
        let mut clock = FrameClock::new(100_000);
        let margin = D::from_micros(100);
        clock.presented(start);
        assert_eq!(clock.request(0, start, margin).submit, at(8500));
        clock.submitted(D::from_micros(200));
        assert_eq!(clock.request(0, at(9000), margin).submit, at(18500));
        clock.presented(at(9999));
        assert_eq!(clock.request(0, at(9999), margin).submit, at(18499));
        clock.submitted(D::from_micros(200));
        assert_eq!(clock.request(0, at(19000), margin).submit, at(28499));
    }

    #[test]
    fn slow_cadence_rounds_each_tick_without_losing_phase_or_stalling_on_reload() {
        let start = Instant::now();
        let at = |us| start + D::from_micros(us);
        let margin = D::from_micros(100);
        let mut clock = FrameClock::new(100_000);
        clock.presented(start);
        let mut config = axial_config::OutputConfig::new("test".into());
        config.sync = false;
        clock.configure(&config);
        assert!(clock.opportunity(start, margin).is_none());
        config.sync = true;
        config.sync_period_us = std::num::NonZeroU32::new(15000);
        clock.configure(&config);
        assert_eq!(clock.request(0, at(16000), margin).submit, at(18500));
        // A late wake must service a pending frame, not wait for another.
        assert_eq!(clock.request(0, at(19000), margin).submit, at(18500));
        let mut q = clock
            .opportunity(at(19000), margin)
            .expect("pending target");
        assert_eq!(q.at, at(18000));
        q.advance_to(at(18001), None);
        assert_eq!(q.at, at(28000));
        q.advance_to(at(28001), None);
        assert_eq!(q.at, at(48000));
        clock.submitted(D::from_micros(200));
        clock.presented(at(20000));
        assert_eq!(clock.request(0, at(20000), margin).submit, at(28500));
    }
}
