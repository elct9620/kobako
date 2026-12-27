# Test Verdicts

How a test in kobako is judged while it is written: what its verdict may rest on. [`convention.md`](convention.md) names a test and words its message; this decides whether its red and its green mean anything. Every rule applies to Ruby and Rust tests alike.

| Question | Section |
|---|---|
| what a verdict may rest on | Structural Verdicts |
| which conditions a test does not control | Premises |
| why a test may skip | Skips |
| what a wait owes its reader | Waits |
| how each proof is run | Proofs |

## Structural Verdicts

A verdict is structural when only a broken promise changes it. A new test owes two proofs before it lands.

```
            ┌─ break the promise ───────────────────────▶ red
new test ───┤
            └─ keep the promise, change the conditions ──▶ green
```

A quiet machine hides the second proof. A verdict that passed once there may rest on the machine: its load, its collector, its operating system.

## Premises

A premise is a condition the test does not control. Each has a ground a verdict may stand on, and one it may not.

| Premise | A verdict rests on | Never on |
|---|---|---|
| time | a count or a handshake | an elapsed bound, a fixed sleep |
| a measured interval | bounds inside the side it compares | bounds around the accounted call |
| collection | objects held before the reading | what a collector freed by then |
| a promise to collect | a bounded retry from another frame | one collection |
| a background thread | its settled state, awaited first | the gap between two lines |
| a process-wide amount | a child process the test owns | the suite's own process |
| a chance arrival | a pause point that places it | repeated runs |
| a reading the host may not give | its absence, read as absent | a zero |
| a value the host shapes | the widest each platform gives, fed in | what this host gave |
| a host port | one the test holds to the verdict; port 1 for a refusal | one it let go of, or one guessed beside its own |
| one port over two sockets | the next number once the second is taken | the second dropped in silence |
| a TCP peer | a Mock pair the test holds | a real listener, unless the host's path is the subject |

A deadline stays as a backstop: reaching it means the other side jammed, and it never decides a pass.

## Skips

A skip says why the test did not run here and when it runs again. Two reasons hold.

| A skip's reason | The skip names | The test returns |
|---|---|---|
| the environment does not support it | what the environment lacks | never |
| it does not work for now | the defect, and the versions that have it | by the skip's own condition, once those versions pass |

A build product missing locally skips there and fails under CI. A skip with any other reason is a hole in the suite, and skips stay few.

## Waits

A failure states what decides the next step, so a wait reports what never happened.

| A wait | Owes |
|---|---|
| on another thread | an upper bound, and the event it waited for |
| on a child process | the child's standard error in the failure |
| on a subject that can end | its own end as soon as the subject ends |

## Proofs

Each proof has a way to run it. A soak repeats the tests a change touched, many at once.

| Proof | Run |
|---|---|
| red | break the promise by hand, then run the test |
| green, here | `rake "test:soak[<files>]"` |
| green, on Linux | `rake "test:soak:linux[<files>]"` |

A soak meets a failure that one run in twenty-five shows. A rarer one needs a pause point, since no count of runs places it.

A push soaks the tests it changed on its own host, briefly, since the remote closes a connection left idle. A pull request soaks them on Linux, under Ruby 3.3, 4.0, and 4.1, and on Windows. Both hold for a failure, never for a test that did not end in time.
