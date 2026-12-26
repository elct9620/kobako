---- MODULE GroupOrder ----
\* Every lock in its lock group, and every edge "takes To while holding
\* From". TLC checks the ASSUMEs below as it starts: no cycle runs through
\* the locks, and none through the groups, so each group can be checked alone
\* and only the edges between groups together.
\*
\* An edge the code never waits on is left out: a trylock (rename_lock ->
\* rename_mutex, i_rwsem in __d_unalias), and a wait that lets the GVL go first
\* (GVL -> i_rwsem, in_lookup). A lock taken while another of its kind is held
\* is its group's own obligation, kept by the order its Context document sets.
\*
\* The layer_* locks belong to a Filesystem an Overlay stacks on, whose locks
\* come after the Overlay's, as Linux's directory-locking ranks filesystems.
EXTENDS FiniteSets, TLC

Groups == [
  vfs      |-> {"rename_mutex", "i_rwsem", "ovl_lock", "in_lookup",
                "layer_rename_mutex", "layer_i_rwsem", "layer_in_lookup"},
  \* Ruby's own interrupt_lock, under which it calls a run's unblocking function.
  ruby     |-> {"GVL", "interrupt_lock"},
  dcache   |-> {"inode_dentry", "inode_hashtable", "dentry_hashtable",
                "in_lookup_hashtable", "rename_lock", "dentry_state", "lru"},
  lockprim |-> {"rwsem_state"},
  fsi      |-> {"tmpfs_state", "tmpfs_content", "whiteout_times", "pipe_state",
                "OpenRubyFile", "open_fids", "open_dir_fid",
                "ovl_level", "ovl_real", "ovl_unfinished"},
  mem      |-> {"memcg", "ino_ns"},
  \* A task's own state: its deadline, its recorder, and what it paused for.
  sched    |-> {"task_sleepers", "waiter_woken", "wq_waiters", "wq_tasks",
                "task_state"},
  \* The process's caches: the wasmtime ones, the directories Binds keep, and
  \* the descriptors a forked child closes.
  cache    |-> {"module_cache", "instance_pre_cache", "ticker", "fid_cache",
                "CLOSE_ON_FORK"},
  \* An initializer one thread runs while the rest wait for it, as a
  \* OnceLock or LazyLock is; one takes neither the GVL nor a sleeping lock.
  \* One that builds a plain value and takes no lock is left out.
  init     |-> {"platform_once", "mnt_once"},
  netg     |-> {"SharedFile", "exchange_task", "translations", "exchange_place",
                "fields_list"},
  request  |-> {"task_future"},
  \* A request body's buffer is a leaf the guest writes and its future drains.
  \* A host pipe's buffer is a leaf the guest and the reactor both move.
  sock     |-> {"tcp_state", "udp_state", "exchange_state", "request_body",
                "lookup_answer", "bindhash", "open_conn", "tcp_sockets", "host_pipe"},
  mock     |-> {"mock_state"},
  resolv   |-> {"ready_waker", "query_ctx"},
  rleaf    |-> {"CURRENT", "sockets", "repoll", "timers"},
  \* The Rust SDK's own, which the Ruby gem does not link.
  sdk      |-> {"registry", "handle_table"},
  \* A fork's gate, closed from its check to its return. Asking at it is no
  \* edge: a fork never waits for it, and a run waits holding nothing.
  gate     |-> {"fork_gate"},
  \* The runs in progress, which a fork checks and a run enters, and each
  \* run's own: the activation of each run within it, what each of those,
  \* or a Thread outside any run, holds for the host, and the Ruby objects it
  \* pins. A Sandbox counts its runs waiting.
  runs     |-> {"RUNS", "run_escape", "run_activations", "run_pins", "waiting_runs"},
  \* A sampled run's trace, written by its tracepoints, which call nothing
  \* while they hold it.
  trace    |-> {"trace_buffer"}
]

LockSet == UNION {Groups[g] : g \in DOMAIN Groups}
\* What a run or its Sandbox holds for itself, each taken alone.
RunOwn == Groups.runs \ {"RUNS"}
GroupOf(l) == CHOOSE g \in DOMAIN Groups : l \in Groups[g]

E(from, tos) == {<<from, to>> : to \in tos}

Edges ==
  \* vfs: lock_rename, lock_two_directories, lookup under the directory, copy up
     E("rename_mutex", {"i_rwsem", "GVL"})
  \cup E("rename_mutex", {"rename_lock"})
  \cup E("i_rwsem", {"i_rwsem", "in_lookup", "ovl_lock", "GVL", "rwsem_state",
                     "rename_lock",
                     "inode_dentry", "inode_hashtable", "dentry_hashtable",
                     "dentry_state", "lru", "tmpfs_state", "tmpfs_content",
                     "pipe_state", "OpenRubyFile", "fid_cache", "open_fids",
                     "open_dir_fid", "ovl_level", "ovl_real", "ovl_unfinished"})
  \cup E("in_lookup", {"GVL", "inode_dentry", "inode_hashtable", "ovl_lock",
                       "layer_rename_mutex", "layer_i_rwsem", "ovl_level",
                       "fid_cache", "open_fids", "open_dir_fid"})
  \cup E("layer_in_lookup", {"GVL", "inode_dentry", "inode_hashtable"})
  \* A Layer may be a Ruby Filesystem, which copy up reads under ovl_lock.
  \cup E("ovl_lock", {"layer_rename_mutex", "layer_i_rwsem", "ovl_level", "ovl_real",
                      "ovl_unfinished", "tmpfs_content", "GVL"})
  \cup E("layer_rename_mutex", {"layer_i_rwsem"})
  \cup E("layer_i_rwsem", {"layer_i_rwsem", "layer_in_lookup", "inode_dentry", "dentry_hashtable",
                           "tmpfs_state", "tmpfs_content", "GVL"})
  \* dcache: d_splice_alias records an inode under i_lock, then hashes it
  \cup E("inode_dentry", {"dentry_state", "dentry_hashtable"})
  \* fsi: a Tmpfs directory before an entry it holds, which is a tree
  \cup E("tmpfs_state", {"tmpfs_state", "tmpfs_content", "whiteout_times", "dentry_state"})
  \* init: a socket's or pipe's Filesystem built on first use
  \cup E("mnt_once", {"inode_dentry", "dentry_state"})
  \* ruby: what a thread holding the GVL takes without letting it go, as
  \* lookup_fast reads the dentry cache with no directory lock
  \cup E("GVL", {"rwsem_state", "inode_dentry", "dentry_hashtable",
                 "in_lookup_hashtable", "rename_lock", "dentry_state", "lru",
                 "tmpfs_state", "tmpfs_content", "OpenRubyFile", "module_cache",
                 "instance_pre_cache", "ticker", "task_sleepers", "platform_once",
                 "mnt_once", "whiteout_times", "pipe_state", "fid_cache", "open_fids",
                 "open_dir_fid", "ovl_level", "ovl_real", "ovl_unfinished"})
  \cup E("interrupt_lock", {"task_sleepers"})
  \* ruby: a guest under :hold makes every network call with the GVL held
  \cup E("GVL", {"SharedFile", "translations", "fields_list", "request_body",
                 "exchange_task", "task_future", "exchange_state", "exchange_place",
                 "mock_state", "host_pipe"})
  \* ruby: a guest under :hold grows its Store, and a trap ending it reads the
  \* growth refused, with the GVL held, as one run counts as one thread
  \cup E("GVL", {"memcg"})
  \* dcache: d_move, __d_unalias, d_lookup_done, retain_dentry
  \cup E("dentry_hashtable", {"rename_lock", "in_lookup_hashtable", "dentry_state"})
  \cup E("rename_lock", {"dentry_state", "rwsem_state"})
  \cup E("in_lookup_hashtable", {"dentry_state"})
  \cup E("dentry_state", {"lru"})
  \* sched and wait: an interrupt or a wake_up reaching a sleeping waiter
  \cup E("task_sleepers", {"waiter_woken"})
  \cup E("wq_waiters", {"waiter_woken"})
  \* netg: the guest thread's side
  \cup E("SharedFile", {"tcp_state", "udp_state", "exchange_state", "lookup_answer",
                        "wq_waiters", "wq_tasks", "exchange_task", "task_future",
                        "request_body", "pipe_state", "host_pipe"})
  \cup E("exchange_place", {"open_conn"})
  \* request: what a request's future takes as the guest waiting on it polls
  \* it, its body's next part among them
  \cup E("task_future", {"task_future", "tcp_state", "exchange_state", "lookup_answer",
                         "wq_waiters", "wq_tasks", "mock_state", "ready_waker",
                         "CURRENT", "timers", "sockets", "tcp_sockets", "open_conn",
                         "query_ctx", "request_body"})
  \* sock: a socket registering on the reactor, arming the timer that gives a
  \* silent peer up, which asks for a turn at once on a reactor that stopped,
  \* and marking or letting go a host socket a forked child closes
  \cup E("tcp_state", {"CURRENT", "sockets", "timers", "repoll", "mock_state", "bindhash",
                       "open_conn", "CLOSE_ON_FORK"})
  \cup E("udp_state", {"mock_state", "repoll", "sockets", "bindhash", "open_conn"})
  \* sock: a host pipe the guest closes leaves the reactor, and the
  \* descriptors a forked child closes, under its buffer
  \cup E("host_pipe", {"sockets", "CLOSE_ON_FORK"})
  \* cache: a fork holds the descriptors a forked child closes from before it
  \* forks until each side goes on, under the GVL and the gate of a fork Ruby
  \* makes, and takes nothing more
  \cup E("GVL", {"CLOSE_ON_FORK"})
  \cup E("fork_gate", {"CLOSE_ON_FORK"})
  \* mock, resolv: a wake made under the lock reaches the request's wait queue
  \cup E("mock_state", {"wq_waiters", "wq_tasks"})
  \cup E("ready_waker", {"wq_waiters", "wq_tasks"})
  \cup E("query_ctx", {"wq_waiters", "wq_tasks"})
  \* gate: inside its gate a fork may give the GVL up and take it again, and
  \* lets go of the directories Binds keep before it opens
  \cup E("fork_gate", {"GVL", "RUNS", "fid_cache"})
  \* runs: a run enters under the GVL, or stands among those the gate keeps
  \cup E("GVL", {"RUNS"})
  \* runs: a run's caller reads and writes its own state holding the GVL,
  \* and takes nothing while it holds one of them
  \cup E("GVL", {"run_escape", "run_activations"})
  \* runs: a Ruby object a run pins lets go of its pin as it drops, with no
  \* GVL needed, under whichever Filesystem, dentry, or GVL lock its holder
  \* drops under, and takes nothing more
  \cup UNION {E(l, {"run_pins"}) :
              l \in (Groups.vfs \cup Groups.dcache \cup Groups.fsi \cup {"GVL"})}
  \* runs: a wait counts itself as it first sleeps and as it ends, under the
  \* sleeping locks its run holds, and a queued caller under the GVL
  \cup UNION {E(l, {"waiting_runs"}) : l \in (Groups.vfs \cup {"GVL"})}
  \* trace: a frontend writes a run's root holding the GVL, and a guest under
  \* :hold writes its setup and its `sandbox:guest` span with it held
  \cup E("GVL", {"trace_buffer"})
  \* trace: a guest's connect closes its span as it settles under the
  \* socket's state, and its lookup as the answer arrives under the query's
  \* future; a request records what it settled on its span under the
  \* exchange's state
  \cup E("tcp_state", {"trace_buffer"})
  \cup E("exchange_state", {"trace_buffer"})
  \cup E("task_future", {"trace_buffer"})
  \* trace: a callback into a Ruby Filesystem or a Mount's block writes its
  \* span under whichever lock its call holds as it calls out
  \cup UNION {E(l, {"trace_buffer"}) :
              l \in {"rename_mutex", "i_rwsem", "in_lookup", "layer_in_lookup", "ovl_lock",
                     "layer_i_rwsem"}}
  \* cache: a Bind keeps or lets go a directory under whichever Filesystem,
  \* dentry, or GVL lock its call holds, and takes nothing more
  \cup UNION {E(l, {"fid_cache"}) :
              l \in (Groups.vfs \cup Groups.dcache \cup Groups.fsi \cup {"GVL"})}
  \* sched: a run's tracepoints, waits, and pauses read and write their task's
  \* state under whichever lock their caller holds, and take nothing more;
  \* a run's own state is the exception, as a run makes a nested run's task
  \* before it records it among the run's activations
  \cup UNION {E(l, {"task_state"}) : l \in LockSet \ (RunOwn \cup {"task_state"})}
  \* mem: a stat or a listing numbers an entry for a hermetic caller under
  \* whichever lock its Filesystem holds as it lists, and takes nothing more
  \cup UNION {E(l, {"ino_ns"}) : l \in (Groups.vfs \cup Groups.fsi \cup {"GVL"})}

\* Every node an edge of R leads to from X, X itself included.
RECURSIVE Reach(_, _)
Reach(R, X) == LET Y == X \cup {r[2] : r \in {s \in R : s[1] \in X}}
               IN IF Y = X THEN X ELSE Reach(R, Y)

\* No node reaches itself again.
Acyclic(R) == \A r \in R : r[1] \notin Reach(R, {r[2]})

LockEdges == {e \in Edges : e[1] # e[2]}
GroupEdges == {<<GroupOf(e[1]), GroupOf(e[2])>> : e \in Edges} \ {<<g, g>> : g \in DOMAIN Groups}

ASSUME \A g, h \in DOMAIN Groups : g # h => Groups[g] \cap Groups[h] = {}
ASSUME \A e \in Edges : e[1] \in LockSet /\ e[2] \in LockSet
ASSUME Acyclic(LockEdges)
ASSUME Acyclic(GroupEdges)
\* A run's own state, its Sandbox's count, and a task's state take nothing
\* while held.
ASSUME \A e \in Edges : e[1] \notin RunOwn \cup {"task_state"}

VARIABLE checked
Spec == checked = TRUE /\ [][UNCHANGED checked]_checked
====
