//! Threads a host lends matter (`Crew`), which a step shares its work
//! among. Matter spawns none of its own, as a browser's Web Workers are
//! the host's to spawn: the host hands it a way to. What threads find is
//! the same however many there are, as long as what jobs side by side
//! write is apart (`Part`) and what is added to one place is added in one
//! order (`Colours` in lib.rs).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/** A job: by number, each run once, on whichever thread takes it. */
type Job<'a> = dyn Fn(usize) + Sync + 'a;

/**
 * What the threads share: the job posted, how many numbers it has, and
 * which it is of those posted (`posted`), that a thread takes each once;
 * how many threads are at it; whether the crew is let go of. Each thread
 * takes the job's numbers from `next` till none is left. Who waits for
 * any of that to change looks a while, then sleeps till told (`wait`).
 */
struct Inner {
    job: Mutex<Option<(&'static Job<'static>, usize, u64)>>,
    changed: Condvar,
    posted: AtomicU64,
    busy: AtomicUsize,
    ended: AtomicBool,
    next: AtomicUsize,
}

/**
 * How long who waits looks before it sleeps, in spins: a step's jobs
 * follow each other microseconds apart, and a thread asleep takes tens
 * of them to wake.
 */
const SPINS: u32 = 1 << 14;

/** Threads to share work among, the caller one of them; none but it if alone. */
#[derive(Clone)]
pub struct Crew {
    inner: Option<Arc<Ending>>,
    width: usize,
}

impl Crew {
    /** The caller alone. */
    pub fn alone() -> Crew {
        Crew { inner: None, width: 1 }
    }

    /** The caller and `threads - 1` more, each spawned by `spawn`, which end once the crew is let go of. */
    pub fn new(threads: usize, spawn: impl Fn(Box<dyn FnOnce() + Send>)) -> Crew {
        if threads <= 1 {
            return Crew::alone();
        }
        let inner = Arc::new(Inner {
            job: Mutex::new(None),
            changed: Condvar::new(),
            posted: AtomicU64::new(0),
            busy: AtomicUsize::new(0),
            ended: AtomicBool::new(false),
            next: AtomicUsize::new(0),
        });
        for _ in 1..threads {
            let inner = inner.clone();
            spawn(Box::new(move || inner.work()));
        }
        Crew { inner: Some(Arc::new(Ending(inner))), width: threads }
    }

    /** `job` of each number below `n`, once, on any of the threads; back once all are done. */
    pub fn each(&self, n: usize, job: impl Fn(usize) + Sync) {
        let Some(Ending(inner)) = self.inner.as_deref().filter(|_| n > 1) else {
            (0..n).for_each(job);
            return;
        };
        let job: &Job<'_> = &job;
        // SAFETY: the job is taken down before this returns, and then waited for till no thread is at it; a thread
        // takes it only while it is posted, and is at it till it is done with it. A job that panics aborts (`run`),
        // so this never unwinds while it is posted.
        let job: &'static Job = unsafe { std::mem::transmute::<&Job<'_>, &'static Job<'static>>(job) };
        {
            let mut posted = inner.lock();
            inner.next.store(0, Ordering::Relaxed);
            *posted = Some((job, n, inner.posted.fetch_add(1, Ordering::Relaxed) + 1));
        }
        inner.changed.notify_all();
        inner.run(job, n);
        *inner.lock() = None;
        inner.wait(|| inner.busy.load(Ordering::Acquire) == 0);
    }

    /**
     * `f` of runs of the numbers below `n`, each on any thread: a few runs
     * to a thread, that they come out even, each `least` long at least,
     * that a run is worth a thread's taking.
     */
    pub fn runs(&self, n: usize, least: usize, f: impl Fn(std::ops::Range<usize>) + Sync) {
        let run = n.div_ceil(4 * self.width).max(least).max(1);
        self.each(n.div_ceil(run), |k| f(k * run..((k + 1) * run).min(n)));
    }

    /** `f` of each number below `n`, collected in order. */
    pub fn map<T: Send + Default + Clone>(&self, n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
        let mut out = vec![T::default(); n];
        self.fill(&mut out, |i, o| *o = f(i));
        out
    }

    /** Of each of `out`, `f` of its number, changing it. */
    pub fn fill<T: Send>(&self, out: &mut [T], f: impl Fn(usize, &mut T) + Sync) {
        let part = Part::new(out);
        self.runs(part.len, 64, |run| {
            let mut out = part.again();
            for i in run {
                f(i, out.at(i));
            }
        });
    }
}

/** What ends the threads once the last crew of them is let go of. */
struct Ending(Arc<Inner>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.ended.store(true, Ordering::Relaxed);
        self.0.tell();
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Option<(&'static Job<'static>, usize, u64)>> {
        self.job.lock().expect("the crew")
    }

    /** Back once `ready`: looked for a while, then slept for till told it may be (`tell`). */
    fn wait(&self, ready: impl Fn() -> bool) {
        for _ in 0..SPINS {
            if ready() {
                return;
            }
            std::hint::spin_loop();
        }
        let mut job = self.lock();
        while !ready() {
            job = self.changed.wait(job).expect("the crew");
        }
    }

    /** Tells who waits that what it waits for may be ready: under the lock, so one about to sleep hears it. */
    fn tell(&self) {
        drop(self.lock());
        self.changed.notify_all();
    }

    /** Numbers of `job` taken till none is left; if any of them panics, everything ends: a job is lent, and must not be left. */
    fn run(&self, job: &Job<'_>, n: usize) {
        struct Abort;
        impl Drop for Abort {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    std::process::abort();
                }
            }
        }
        let _abort = Abort;
        loop {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            job(i);
        }
    }

    /** A thread's: each job as it is posted, till the crew is let go of. */
    fn work(&self) {
        let mut seen = 0;
        loop {
            self.wait(|| self.ended.load(Ordering::Relaxed) || self.posted.load(Ordering::Relaxed) != seen);
            if self.ended.load(Ordering::Relaxed) {
                return;
            }
            // Taken under the lock, as the caller takes it down under it before it waits for no thread to be at it.
            let taken = {
                let job = self.lock();
                seen = job.map_or(self.posted.load(Ordering::Relaxed), |(.., posted)| posted);
                job.inspect(|_| _ = self.busy.fetch_add(1, Ordering::Relaxed))
            };
            if let Some((job, n, _)) = taken {
                self.run(job, n);
                self.busy.fetch_sub(1, Ordering::Release);
                self.tell();
            }
        }
    }
}

/**
 * What jobs side by side write into, each where no other job reads or
 * writes meanwhile, each by a handle of its own (`again`): a handle
 * lends one place at a time.
 */
pub(crate) struct Part<'a, T> {
    at: *mut T,
    len: usize,
    of: std::marker::PhantomData<&'a mut [T]>,
}

// SAFETY: the jobs that share it each write where no other is (see `again`'s callers).
unsafe impl<T: Send> Sync for Part<'_, T> {}

impl<'a, T> Part<'a, T> {
    pub fn new(out: &'a mut [T]) -> Part<'a, T> {
        Part { at: out.as_mut_ptr(), len: out.len(), of: std::marker::PhantomData }
    }

    /** A handle for another job, which reads and writes only where no other job writes meanwhile. */
    pub fn again(&self) -> Part<'a, T> {
        Part { at: self.at, len: self.len, of: std::marker::PhantomData }
    }

    pub fn at(&mut self, i: usize) -> &mut T {
        assert!(i < self.len, "within the part");
        // SAFETY: within it; no other job writes at `i` (see `again`), and this handle lends one place at a time.
        unsafe { &mut *self.at.add(i) }
    }
}
