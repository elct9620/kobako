//! The magnus bridge for the guest→host dispatch seam.
//!
//! The Ruby-Proc `DispatchHandler` and the frame-scoped `GuestYielder`
//! handle the Proc re-enters the guest through — the one place the
//! dispatch seam touches `magnus`. The Wasm Driver's dispatch path sees
//! only the contract traits.

use core::cell::{Cell, RefCell};
use core::ptr::NonNull;
use std::sync::Arc;

use magnus::value::{Opaque, ReprValue};
use magnus::{
    Error as MagnusError, RModule, RString, Ruby, StaticSymbol, Symbol, Value, method, prelude::*,
};

use kobako_runtime::dispatch::{Answer, DispatchHandler, Exception};
use kobako_runtime::yielder::{UNSUPPORTED_YIELD_MESSAGE, YieldAnswer, Yielder, refuse_oversized};
use kobako_transport::envelope::{
    Call, CallReply, DowncallMessage, Fault, FaultKind, Target, YieldReply,
};

/// The names each side of this seam branches on — one per Reply and
/// Yield Reply arm, and one for a yield refused before it is sent. Neutral
/// Symbols rather than the envelope's tag bytes, the same way
/// `Snapshot#outcome` names its arms: the Envelope is this side's to read,
/// so no byte value of it reaches Ruby.
const ARM_OK: &str = "ok";
const ARM_FAULT: &str = "fault";
const ARM_BREAK: &str = "break";
const ARM_ERROR: &str = "error";
const ARM_UNSUPPORTED: &str = "unsupported";
const ARM_REFUSED: &str = "refused";

pub(super) fn register(kobako: RModule) -> Result<(), MagnusError> {
    let ruby = Ruby::get().expect("Ruby thread");
    let class = crate::define_wrapped::<GuestYielder>(&ruby, kobako, "GuestYielder")?;
    class.define_method("call", method!(GuestYielder::call, 1))?;
    Ok(())
}

/// The Yielders one invocation's open Calls lent, innermost last. A yield
/// re-enters the guest only through the innermost, whatever Call's block
/// it runs, so no Yielder is reached while a later Call holds the guest.
///
/// This is the one place the host↔guest re-entry still costs raw
/// pointers: `magnus`' `funcall` sits between two Rust frames, so the
/// typed `&mut dyn Yielder` cannot cross it and is erased here. Each
/// pointer is pushed before its frame's `funcall` and popped after it, so
/// every pointer on the stack belongs to a frame still on the Rust stack.
///
/// A script nesting its Calls through blocks grows the host's stack along
/// with its own, so running out of it inside another Call is the script's
/// doing and is told apart here.
#[derive(Default)]
pub(super) struct YielderStack {
    yielders: RefCell<Vec<NonNull<dyn Yielder>>>,
    overflowed: Cell<bool>,
}

// SAFETY: every push, pop, and read of the stack runs on a thread holding
// Ruby's GVL: the dispatch frames push and pop it on the fiber driving the
// invocation, and a `GuestYielder` reads it before refusing any other fiber,
// so no two threads reach it at once.
unsafe impl Send for YielderStack {}
unsafe impl Sync for YielderStack {}

impl YielderStack {
    /// Lend `yielder` for the frame `run` answers, popping it however
    /// `run` returns.
    fn lend<T>(&self, yielder: &mut dyn Yielder, run: impl FnOnce() -> T) -> T {
        struct Pop<'a>(&'a YielderStack);
        impl Drop for Pop<'_> {
            fn drop(&mut self) {
                self.0.yielders.borrow_mut().pop();
            }
        }
        // SAFETY: the lifetime is erased only for as long as `Pop` keeps
        // the pointer on the stack, which ends before `yielder` does.
        let ptr: NonNull<dyn Yielder> = unsafe {
            std::mem::transmute::<NonNull<dyn Yielder + '_>, NonNull<dyn Yielder + 'static>>(
                NonNull::from(yielder),
            )
        };
        self.yielders.borrow_mut().push(ptr);
        let _pop = Pop(self);
        run()
    }

    fn innermost(&self) -> Option<NonNull<dyn Yielder>> {
        self.yielders.borrow().last().copied()
    }

    /// Note `error` where it ran out of stack in a Call another still holds
    /// open.
    fn note(&self, ruby: &Ruby, error: &MagnusError) {
        if is_stack_overflow(ruby, error) && self.innermost().is_some() {
            self.overflowed.set(true);
        }
    }

    /// The `SystemStackError` in `error` where nested Calls used up the
    /// host's stack; `None` for any other end.
    pub(super) fn overflow_of(
        &self,
        ruby: &Ruby,
        error: &MagnusError,
    ) -> Option<magnus::Exception> {
        if !self.overflowed.get() || !is_stack_overflow(ruby, error) {
            return None;
        }
        magnus::Exception::from_value(error.value()?)
    }
}

fn is_stack_overflow(ruby: &Ruby, error: &MagnusError) -> bool {
    error.is_kind_of(ruby.exception_sys_stack_error())
}

/// Frame-scoped Ruby handle that lets the dispatch `Proc` run the block
/// one Call carried. The bridge builds one per `upcall` frame,
/// hands it to the `Proc` as the last argument, and `invalidate`s it the
/// instant the `Proc` returns. A guest block stashed and called after that
/// frame raises `LocalJumpError`, as a Ruby block called past the frame it
/// belongs to does, before `call` reaches a frame pointer no longer on the
/// stack.
///
/// The guest's Store is re-entered for the fiber that drives the
/// invocation, and only for it, on the guest's own thread where its frames
/// stand: the open dispatch frames are that fiber's. A
/// block run from any other fiber, including one on another thread, is
/// refused before it reaches the guest.
///
/// It holds **no Ruby `Value`**, so GC has nothing to trace through it —
/// it needs no `mark`. The driving fiber is kept as the number its runs know
/// it by.
#[magnus::wrap(class = "Kobako::GuestYielder", free_immediately, size)]
struct GuestYielder {
    frame: u32,
    yielder_stack: Arc<YielderStack>,
    live: Cell<bool>,
    fiber: Option<crate::run::FiberId>,
    /// The run whose guest frames the block re-enters, on that guest's own
    /// thread.
    block_run: crate::run::BlockRun,
}

// SAFETY: magnus requires `Send + Sync` on wrapped types. `call` runs only
// on a thread holding Ruby's GVL, as `YielderStack` reads require, and refuses
// every fiber but the one driving the invocation before it re-enters the
// guest.
unsafe impl Send for GuestYielder {}
unsafe impl Sync for GuestYielder {}

impl GuestYielder {
    fn new(frame: u32, yielder_stack: Arc<YielderStack>) -> Self {
        Self {
            frame,
            yielder_stack,
            live: Cell::new(true),
            fiber: crate::run::fiber_id(),
            block_run: crate::run::BlockRun::current(),
        }
    }

    /// Runs the instant the dispatch frame's `funcall` returns, so a guest
    /// block stashed beyond its frame raises instead of re-entering.
    fn invalidate(&self) {
        self.live.set(false);
    }

    /// The arm is named here off the decoded Yield Reply, or off the refusal
    /// of arguments the block cannot receive, so the host `Transport::Yielder`
    /// decodes only a payload.
    fn call(&self, args: RString) -> Result<ReplyFields, MagnusError> {
        let ruby = Ruby::get().expect("Ruby handle unavailable in the block bridge");
        let innermost = self.yielder_stack.innermost().filter(|_| self.live.get());
        let Some(mut ptr) = innermost else {
            return Err(MagnusError::new(
                ruby.exception_local_jump_error(),
                "guest block invoked after host dispatch frame returned",
            ));
        };
        if crate::run::fiber_id() != self.fiber {
            return Err(MagnusError::new(
                ruby.exception_thread_error(),
                "guest block called from a thread or fiber other than its invocation's",
            ));
        }
        if let Some(error) = self.block_run.ended_by() {
            return Err(error);
        }
        let request =
            DowncallMessage::yield_to(self.frame, |message| crate::append_to(args, message));
        if let Err(reason) = refuse_oversized(&request) {
            return Ok((ruby.sym_new(ARM_REFUSED), ruby.str_new(&reason), None, None));
        }
        // SAFETY: this frame is live, so the innermost frame — this one or
        // a later Call — is still on the Rust stack with its Yielder lent.
        // Only the innermost frame's Ruby code runs, so no other borrow of
        // that Yielder is live; the borrow ends with this method.
        let yielder: &mut dyn Yielder = unsafe { ptr.as_mut() };
        let answer = self.block_run.reenter(|mailboxes| {
            crate::caller::run_on_guest_stack(mailboxes, move || yielder.yield_to_block(request))
        });
        // What the block's run holds raises in the yielding service, as Ruby
        // passes a `throw` or an interrupt through the frames between it and
        // its target, a block that answered before it noticed included: the
        // service's own Ruby would lose where a pending `throw` or kill goes.
        if let Some(pending_error) = self.block_run.end() {
            return Err(pending_error.into_error());
        }
        let YieldAnswer { reply, seq } =
            answer.map_err(|trap| crate::errors::from_trap(&ruby, &trap))?;
        Ok(match reply {
            YieldReply::Ok(body) => (ruby.sym_new(ARM_OK), ruby.str_from_slice(&body), None, None),
            YieldReply::Break => (
                ruby.sym_new(ARM_BREAK),
                ruby.str_from_slice(&[]),
                None,
                None,
            ),
            YieldReply::Error(record) => (
                ruby.sym_new(ARM_ERROR),
                ruby.str_new(&record.message),
                Some(record.name),
                Some(seq),
            ),
            YieldReply::Unsupported(_) => (
                ruby.sym_new(ARM_UNSUPPORTED),
                ruby.str_new(UNSUPPORTED_YIELD_MESSAGE),
                None,
                None,
            ),
        })
    }
}

/// What a yield hands Ruby: the arm, its body, and for a block that failed
/// the class it raised under and the yield it failed.
type ReplyFields = (StaticSymbol, RString, Option<String>, Option<u32>);

/// What the dispatch Proc answers: the arm, its body, the fault's category,
/// the yield a block's fault names, and the exception behind a fault.
type ProcAnswer = (
    Symbol,
    RString,
    Option<RString>,
    Option<u32>,
    Option<magnus::Exception>,
);

/// The Answer the Proc's arm names. The ok arm carries payload bytes the
/// codec owns; the fault arm carries the Fault's own fields, which the
/// envelope types — so Ruby names a category rather than encoding one —
/// beside the exception behind it, which only the run's trace carries. A
/// block exit carries nothing, since nothing of it crosses. An arm or
/// category outside the closed set cannot come from the public API, so it
/// fails the dispatch rather than degrading.
fn answer_of(ruby: &Ruby, (arm, body, kind, seq, raised_exception): ProcAnswer) -> Option<Answer> {
    match arm.name().ok()?.as_ref() {
        ARM_OK => Some(Answer::new(CallReply::Ok(crate::copy_into(body)))),
        ARM_BREAK => Some(Answer::new(CallReply::Break)),
        ARM_FAULT => {
            let exception = super::exception_of(ruby, &MagnusError::from(raised_exception?))?;
            Some(Answer::with_exception(
                CallReply::Fault(Fault {
                    seq,
                    ..Fault::new(
                        FaultKind::from_name(&kind?.to_string().ok()?)?,
                        body.to_string().ok()?,
                    )
                }),
                exception,
            ))
        }
        _ => None,
    }
}

/// The Ruby-Proc bridge: a `DispatchHandler` backed by the per-invocation
/// dispatch `Proc` handed to `Runtime#eval`, `#run`, or `#main` as a call argument.
/// This is the one place the dispatch seam touches `magnus`; the wasm
/// runtime sees only the trait. The Proc stays GC-rooted as a live argument
/// on the Ruby stack for the synchronous call; this struct holds an
/// `Opaque` copy of the same handle.
pub(super) struct RubyDispatchHandler {
    on_dispatch: Opaque<Value>,
    yielder_stack: Arc<YielderStack>,
}

impl RubyDispatchHandler {
    pub(super) fn new(on_dispatch: Opaque<Value>, yielder_stack: Arc<YielderStack>) -> Self {
        Self {
            on_dispatch,
            yielder_stack,
        }
    }
}

impl DispatchHandler for RubyDispatchHandler {
    /// Ruby decodes only the payload, through the codec it already owns,
    /// which keeps a large payload's strings shared with the buffer rather
    /// than copied. The Proc folds every `StandardError` a Service raises into
    /// the Reply's fault arm, so whatever escapes it is held for the host and
    /// answered as an error carrying it for the run's trace, ending the
    /// invocation.
    fn dispatch(
        &self,
        call: Call<'_>,
        yielder: &mut dyn Yielder,
    ) -> Result<Answer, Option<Exception>> {
        // The guest's thread hands the whole callback to the Fiber that called
        // the invocation, which holds the GVL, before any Ruby
        // VALUE is touched; `None` once that caller is gone.
        crate::gvl::reenter(|| {
            // A run with what ends it pending calls no Service: that came
            // before the call, as an interrupt Ruby takes before a method
            // starts.
            if crate::run::pending() {
                return Err(None);
            }
            // `Ruby::get()` is available here, on the run's caller.
            // Panicking with `expect` localises the violation rather than
            // letting a nonsense error propagate.
            let ruby = Ruby::get().expect("Ruby handle unavailable in the upcall");
            let proc_value: Value = ruby.get_inner(self.on_dispatch);
            // The target crosses in one slot, already discriminated: a
            // String for a bound constant's path, an Integer for a Handle
            // id. Ruby branches on the class it received rather than on a
            // separate tag.
            let target: Value = match call.target {
                Target::Path(path) => ruby.str_new(path).as_value(),
                Target::Handle(id) => ruby.integer_from_u64(u64::from(id)).as_value(),
            };
            // Hand the Proc a frame-scoped yielder object as its last arg and
            // invalidate it the instant the Proc returns, so a guest block that
            // escapes the dispatch frame never re-enters the guest.
            let guest_yielder = ruby.obj_wrap(GuestYielder::new(
                yielder.frame(),
                self.yielder_stack.clone(),
            ));
            let answer: Result<ProcAnswer, magnus::Error> =
                self.yielder_stack.lend(yielder, || {
                    proc_value.funcall(
                        "call",
                        (
                            target,
                            ruby.str_new(call.method),
                            call.block_given,
                            ruby.str_from_slice(call.payload),
                            guest_yielder,
                        ),
                    )
                });
            guest_yielder.invalidate();
            // The Proc folds every StandardError a Service raises into a
            // fault, so what escapes it was never the Service's: an interrupt
            // landing before the Proc's own rescue, or the host's own
            // exception. Either is left pending for the host.
            match answer {
                Ok(answer) => answer_of(&ruby, answer).ok_or(None),
                Err(error) => {
                    self.yielder_stack.note(&ruby, &error);
                    // Set first, as reading its message may be interrupted too.
                    crate::run::set_pending(error.clone());
                    Err(super::exception_of(&ruby, &error))
                }
            }
        })
        .unwrap_or(Err(None))
    }

    fn abandoned(&self) -> bool {
        crate::run::pending()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use kobako_runtime::error::Trap;
    use rb_sys_test_helpers::ruby_test;

    use super::*;
    use crate::testing::{self, Pause};

    /// The guest runs a block, its caller waiting for the answer.
    static AS_A_BLOCK_RUNS: Pause = Pause::new();

    /// A guest whose block answers only once its run has an interrupt pending.
    struct AnswersOncePending;

    impl Yielder for AnswersOncePending {
        fn frame(&self) -> u32 {
            0
        }

        fn yield_to_block(&mut self, _: DowncallMessage) -> Result<YieldAnswer, Trap> {
            AS_A_BLOCK_RUNS.reach();
            let ends = Instant::now() + testing::MAX_WAIT;
            while !crate::run::pending() {
                assert!(Instant::now() < ends, "the interrupt never became pending");
                std::thread::yield_now();
            }
            Ok(YieldAnswer {
                reply: YieldReply::Break,
                seq: 0,
            })
        }
    }

    /// What a Service's yield raised, or `None` where it answered.
    fn raised_at_a_yield(ruby: &Ruby, release: bool) -> Option<String> {
        let (raised, _, _) = crate::caller::run(ruby, release, &Arc::default(), || {
            Ok(|| {
                crate::gvl::reenter(|| {
                    let yielder_stack = Arc::<YielderStack>::default();
                    let guest_yielder = GuestYielder::new(0, yielder_stack.clone());
                    let args = Ruby::get().expect("a callback holds the GVL").str_new("");
                    yielder_stack
                        .lend(&mut AnswersOncePending, || guest_yielder.call(args))
                        .err()
                        .map(|error| error.to_string())
                })
                .flatten()
            })
        })
        .expect("a run whose guest only yields ends");
        raised
    }

    // @behavior S-343
    #[ruby_test]
    fn an_interrupt_landing_as_a_yielded_block_answers_is_raised_at_the_yield() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let holding = testing::interrupted_at(&ruby, &AS_A_BLOCK_RUNS, |ruby| {
            raised_at_a_yield(ruby, false)
        });
        let releasing = testing::interrupted_at(&ruby, &AS_A_BLOCK_RUNS, |ruby| {
            raised_at_a_yield(ruby, true)
        });
        for (gvl, raised) in [(":hold", holding), (":release", releasing)] {
            let raised = raised.and_then(Option::<String>::try_convert);
            assert_eq!(
                raised.ok().flatten().as_deref(),
                Some("late"),
                "a Thread#raise into a Thread running Sandbox#eval with gvl: {gvl}, landing as the \
                 block a Service yields to answers, must raise at that yield, not let the Service go on"
            );
        }
    }

    // @behavior S-344
    #[ruby_test]
    fn a_run_with_an_interrupt_pending_calls_no_service() {
        let ruby = Ruby::get().unwrap();
        register(testing::kobako(&ruby)).unwrap();
        let service: Value = ruby
            .eval("$served = false; ->(*) { $served = true; raise }")
            .unwrap();
        let handler =
            RubyDispatchHandler::new(Opaque::from(service), Arc::<YielderStack>::default());
        let (_, pending_error, _) = crate::caller::run(&ruby, false, &Arc::default(), || {
            Ok(move || {
                crate::gvl::reenter(|| {
                    let ruby = Ruby::get().expect("a callback holds the GVL");
                    crate::run::set_pending(MagnusError::new(ruby.exception_interrupt(), "stop"));
                });
                let call = Call {
                    target: Target::Path("Host::Service"),
                    method: "call",
                    block_given: false,
                    payload: &[],
                };
                handler.dispatch(call, &mut AnswersOncePending).is_ok()
            })
        })
        .expect("a run whose guest only calls ends");
        let served: bool = ruby.eval("$served").unwrap();
        assert!(
            pending_error.is_some() && !served,
            "a Service called as Sandbox#eval has an Interrupt pending must never run, and the \
             Interrupt must stay pending for the host"
        );
    }
}
