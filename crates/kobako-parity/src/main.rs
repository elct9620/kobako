//! The Rust half of the Ruby↔Rust differential parity harness.
//!
//! `test/parity/` sends one declarative scenario per length-prefixed
//! frame (the `CargoOracle` protocol); this bin assembles the same
//! Sandbox the Ruby executor assembles, runs the scenario's
//! invocations through the SDK, and answers with the **raw**
//! observables — status, tagged value, captures, usage — one object
//! per invocation. All normalization (what is compared, what is
//! diagnostic-only) lives on the Ruby side, so the two frontends'
//! outputs stay directly diffable.

mod frame;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use kobako_codec::msgpack::{from_slice, to_vec};
use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use kobako::filesystem::Tmpfs;
use kobako::msgpack::{Arguments, RunArg, Value, ValueReceiver};
use kobako::{
    Access, Backend, Error, Execution, Extension, Fault, FaultKind, Filesystem, Handles, Lifetime,
    Options, Profile, Receiver, RunPayload, Sandbox, Yielder, egress,
};

/// The scenario's opaque host objects by declared label, shared by the
/// stub behaviors (allocation), the run-argument auto-wrap, and the
/// observable tagger (identity lookup via `Arc::ptr_eq`).
type Opaques = Vec<(String, Arc<dyn Receiver>)>;

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();
    while let Some(scenario) = frame::read(&mut input).expect("the harness must send whole frames")
    {
        let outcome = match run_scenario(&scenario) {
            Ok(observables) => frame::write(&mut output, observables.to_string().as_bytes(), false),
            Err(message) => frame::write(&mut output, message.as_bytes(), true),
        };
        outcome.expect("harness closed the pipe mid-frame");
    }
}

fn run_scenario(frame: &[u8]) -> Result<Json, String> {
    let scenario: Json =
        serde_json::from_slice(frame).map_err(|err| format!("malformed scenario JSON: {err}"))?;
    let wasm_path = scenario["wasm_path"]
        .as_str()
        .ok_or("scenario must carry wasm_path")?;
    let mut sandbox = Sandbox::new(wasm_path, parse_options(&scenario["options"])?)
        .map_err(|err| format!("Sandbox construction failed: {err}"))?;

    let mut opaques: Opaques = Vec::new();
    for service in scenario["services"].as_array().unwrap_or(&Vec::new()) {
        bind_service(&mut sandbox, service, &mut opaques)?;
    }
    for preload in scenario["preloads"].as_array().unwrap_or(&Vec::new()) {
        apply_preload(&mut sandbox, preload)?;
    }
    for flag in scenario["flags"].as_array().unwrap_or(&Vec::new()) {
        apply_flag(&mut sandbox, flag)?;
    }
    for extension in scenario["extensions"].as_array().unwrap_or(&Vec::new()) {
        install_extension(&mut sandbox, extension)?;
    }
    for mount in scenario["mounts"].as_array().unwrap_or(&Vec::new()) {
        apply_mount(&mut sandbox, mount)?;
    }
    for egress in scenario["egresses"].as_array().unwrap_or(&Vec::new()) {
        apply_egress(&mut sandbox, egress)?;
    }

    let invocations = scenario["invocations"]
        .as_array()
        .ok_or("scenario must carry invocations")?;
    let mut observables = Vec::with_capacity(invocations.len());
    for invocation in invocations {
        observables.push(observe(&mut sandbox, invocation, &mut opaques)?);
    }
    Ok(Json::Array(observables))
}

/// Whether the guest recognises a flag is an invocation-time observable,
/// so setting one here never fails on a well-formed scenario.
fn apply_flag(sandbox: &mut Sandbox, flag: &Json) -> Result<(), String> {
    let name = flag["name"].as_str().ok_or("flag must carry name")?;
    let value = flag["value"].as_str().ok_or("flag must carry value")?;
    if flag["advisory"]
        .as_bool()
        .ok_or("flag must carry advisory")?
    {
        sandbox.flag_advisory(name, value)
    } else {
        sandbox.flag(name, value)
    }
    .map_err(|err| format!("flag failed: {err}"))
}

/// A scenario's egress entry holds endpoints only, the one role both
/// frontends build from plain data.
fn apply_egress(sandbox: &mut Sandbox, egress: &Json) -> Result<(), String> {
    let name = egress["name"].as_str().ok_or("egress must carry name")?;
    let mut entry = egress::Builder::default();
    for endpoint in egress["endpoints"]
        .as_array()
        .ok_or("egress must carry endpoints")?
    {
        entry.endpoint(to_endpoint(endpoint)?);
    }
    sandbox
        .egress(name, Arc::new(entry))
        .map_err(|err| format!("egress failed: {err}"))
}

fn to_endpoint(endpoint: &Json) -> Result<egress::Endpoint, String> {
    let host = endpoint["host"]
        .as_str()
        .ok_or("endpoint must carry host")?;
    let port = endpoint["port"]
        .as_u64()
        .and_then(|port| u16::try_from(port).ok())
        .ok_or("endpoint must carry a port")?;
    let protocol = match endpoint["protocol"].as_str() {
        Some("tcp") => egress::Protocol::Tcp,
        Some("udp") => egress::Protocol::Udp,
        Some("http") => egress::Protocol::Http,
        other => {
            return Err(format!(
                "endpoint protocol must be tcp, udp, or http, got {other:?}"
            ));
        }
    };
    let addresses = endpoint["addresses"]
        .as_array()
        .ok_or("endpoint must carry addresses")?
        .iter()
        .map(|set| match set.as_str() {
            Some("public") => Ok(egress::Addresses::Public),
            Some("private") => Ok(egress::Addresses::Private),
            Some("local") => Ok(egress::Addresses::Local),
            other => Err(format!(
                "endpoint address set must be public, private, or local, got {other:?}"
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    egress::Endpoint::new(host, port)
        .map(|endpoint| endpoint.with_protocol(protocol).with_addresses(addresses))
        .map_err(|err| format!("endpoint failed: {err}"))
}

/// A scenario mounts a Tmpfs seeded from its files, the one kind both
/// frontends build from plain data.
fn apply_mount(sandbox: &mut Sandbox, mount: &Json) -> Result<(), String> {
    let at = mount["at"].as_str().ok_or("mount must carry at")?;
    let files = mount["files"]
        .as_object()
        .ok_or("mount must carry files")?
        .iter()
        .map(|(path, contents)| {
            (
                path.clone(),
                contents.as_str().unwrap_or_default().to_string(),
            )
        });
    let access = match mount["access"].as_str() {
        Some("read") => Access::Read,
        Some("read_write") => Access::ReadWrite,
        other => {
            return Err(format!(
                "mount access must be read or read_write, got {other:?}"
            ));
        }
    };
    let filesystem = Filesystem::new(files.collect::<Tmpfs>())
        .map_err(|err| format!("mount failed: {err:?}"))?;
    sandbox
        .mount(at, filesystem, access)
        .map_err(|err| format!("mount failed: {err}"))
}

/// Snippet failures are invocation-time observables (replay), so a
/// preload here never fails on a well-formed scenario.
fn apply_preload(sandbox: &mut Sandbox, preload: &Json) -> Result<(), String> {
    match preload["kind"].as_str() {
        Some("source") => {
            let name = preload["name"]
                .as_str()
                .ok_or("source preload must carry name")?;
            let code = preload["code"]
                .as_str()
                .ok_or("source preload must carry code")?;
            sandbox.preload(name, code)
        }
        Some("bytecode") => {
            let hex = preload["hex"]
                .as_str()
                .ok_or("bytecode preload must carry hex")?;
            sandbox.preload_binary(unhex(hex)?)
        }
        other => return Err(format!("unknown preload kind {other:?}")),
    }
    .map_err(|err| format!("preload failed: {err}"))
}

/// depends_on stays empty: the dependency assertion is per-frontend setup
/// surface, not a differential observable.
fn install_extension(sandbox: &mut Sandbox, extension: &Json) -> Result<(), String> {
    let name = extension["name"]
        .as_str()
        .ok_or("extension must carry name")?
        .to_string();
    let source = extension["source"]
        .as_str()
        .ok_or("extension must carry source")?
        .to_string();
    let backend = match extension.get("backend") {
        None | Some(Json::Null) => None,
        Some(spec) => {
            spec["path"].as_str().ok_or("backend must carry path")?;
            lifetime(spec)?; // validate the backend shape at install
            Some(spec.clone())
        }
    };
    sandbox
        .install(Arc::new(DeclaresFromScenario {
            name,
            source,
            backend,
        }))
        .map_err(|err| format!("install failed: {err}"))
}

/// A scenario-driven Extension. `backend` rebuilds a fresh `Backend` on
/// each call so a `per_invocation` lifetime resolves a fresh stub,
/// mirroring the Ruby executor's `-> { Stubs.build(...) }`.
struct DeclaresFromScenario {
    name: String,
    source: String,
    backend: Option<Json>,
}

impl Extension for DeclaresFromScenario {
    fn name(&self) -> &str {
        &self.name
    }

    fn source(&self) -> &str {
        &self.source
    }

    fn backend(&self) -> Option<Backend> {
        self.backend.as_ref().map(|spec| Backend {
            path: spec["path"]
                .as_str()
                .expect("backend path validated at install")
                .to_string(),
            lifetime: lifetime(spec).expect("lifetime validated at install"),
        })
    }
}

/// `per_invocation` rebuilds a fresh stub each invocation, so a stateful
/// `counter` resets between invocations.
fn lifetime(backend: &Json) -> Result<Lifetime, String> {
    match backend["lifetime"].as_str() {
        Some("fixed") => Ok(Lifetime::Static(
            backend_stub(&backend["methods"])?.into_receiver(),
        )),
        Some("per_invocation") => {
            let methods = backend["methods"].clone();
            backend_stub(&methods)?; // validate; the closure rebuilds
            Ok(Lifetime::PerInvocation(Arc::new(move || {
                backend_stub(&methods)
                    .expect("methods validated at install")
                    .into_receiver() as Arc<dyn Receiver>
            })))
        }
        other => Err(format!("unknown lifetime {other:?}")),
    }
}

/// opaque / read_label need the shared capability registry, so they are not
/// backend behaviors.
fn backend_stub(methods: &Json) -> Result<AnswersFromScenario, String> {
    let mut discard = Vec::new();
    let mut behaviors = HashMap::new();
    if let Some(entries) = methods.as_object() {
        for (name, behavior) in entries {
            behaviors.insert(name.clone(), parse_behavior(behavior, &mut discard)?);
        }
    }
    Ok(AnswersFromScenario {
        methods: behaviors,
        exposed_methods: None,
    })
}

fn parse_options(json: &Json) -> Result<Options, String> {
    let mut options = Options::default();
    let size = |key: &str| json[key].as_u64().and_then(|n| usize::try_from(n).ok());
    let limits = &mut options.limits;
    limits.timeout = json["timeout_ms"]
        .as_u64()
        .map(Duration::from_millis)
        .or(limits.timeout);
    limits.memory_limit = size("memory_limit").or(limits.memory_limit);
    limits.stdout_limit = size("stdout_limit").or(limits.stdout_limit);
    limits.stderr_limit = size("stderr_limit").or(limits.stderr_limit);
    limits.open_file_limit = size("open_file_limit").or(limits.open_file_limit);
    if let Some(profile) = json["profile"].as_str() {
        options.profile = match profile {
            "hermetic" => Profile::Hermetic,
            "permissive" => Profile::Permissive,
            other => return Err(format!("unknown profile {other:?}")),
        };
    }
    Ok(options)
}

fn bind_service(
    sandbox: &mut Sandbox,
    service: &Json,
    opaques: &mut Opaques,
) -> Result<(), String> {
    let path = service["name"].as_str().ok_or("service must carry name")?;
    if service["fillable"].as_bool() == Some(true) {
        return sandbox
            .bind_fillable(path)
            .map_err(|err| format!("bind_fillable failed: {err}"));
    }
    let mut methods = HashMap::new();
    if let Some(entries) = service["methods"].as_object() {
        for (name, behavior) in entries {
            methods.insert(name.clone(), parse_behavior(behavior, opaques)?);
        }
    }
    let exposed_methods = match service["exposed"].as_array() {
        Some(names) => Some(
            names
                .iter()
                .map(|name| {
                    name.as_str()
                        .map(str::to_string)
                        .ok_or("exposed entries must be strings")
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None => None,
    };
    sandbox
        .bind(
            path,
            AnswersFromScenario {
                methods,
                exposed_methods,
            }
            .into_receiver(),
        )
        .map_err(|err| format!("bind failed: {err}"))
}

/// The closed stub-behavior set both executors interpret identically;
/// it grows append-only alongside the scenario corpus. Fault kinds are
/// deliberately absent from the DSL: `undefined` / `argument` faults
/// must arise from the same conditions on both sides (a method the
/// stub does not have, a call shape it does not take), never from a
/// stub declaration.
enum Behavior {
    /// Return the first positional argument (or nil).
    Echo,
    /// Like `Echo`, but the declared signature takes no keyword
    /// arguments: kwargs on the wire are a parameter binding failure,
    /// mirroring the Ruby stub's positional-only lambda.
    EchoPositional,
    /// Return a constant tagged value.
    Value(Value),
    /// The receiver itself fails (the Ruby stub raises; this side
    /// surfaces it as the SDK's receiver failure).
    Raise(String),
    /// Yield each positional argument to the guest block and return
    /// the array of block results.
    YieldEach,
    /// Like `YieldEach`, but past any yield that fails, then failing as
    /// the first that did.
    YieldAll,
    /// Yield a string of this many bytes, made on the host, and return
    /// the block's result.
    YieldSized(usize),
    /// Hand the guest a labeled opaque host object as a capability
    /// Handle — the same instance on every call, so identity is
    /// observable.
    Opaque(Arc<dyn Receiver>),
    /// Answer with the label of the opaque object a (possibly
    /// Array-nested) Handle argument resolves to.
    ReadLabel,
    /// A per-instance counter returning 1, 2, 3, ... on successive calls;
    /// stateful, so a `per_invocation` backend that rebuilds it resets to 1
    /// while a `fixed` backend keeps counting.
    Counter(AtomicI64),
}

fn parse_behavior(behavior: &Json, opaques: &mut Opaques) -> Result<Behavior, String> {
    match behavior["behavior"].as_str() {
        Some("echo") => Ok(Behavior::Echo),
        Some("echo_positional") => Ok(Behavior::EchoPositional),
        Some("value") => Ok(Behavior::Value(untag_value(&behavior["value"])?)),
        Some("raise") => {
            // The Ruby stub raises a RuntimeError and its dispatcher
            // folds the fault message as "<class>: <message>"; produce
            // the same wording so a guest that rescues and reads
            // `e.message` observes identically.
            let message = behavior["message"].as_str().unwrap_or("stub failure");
            Ok(Behavior::Raise(format!("RuntimeError: {message}")))
        }
        Some("yield_each") => Ok(Behavior::YieldEach),
        Some("yield_all") => Ok(Behavior::YieldAll),
        Some("yield_sized") => behavior["size"]
            .as_u64()
            .and_then(|size| usize::try_from(size).ok())
            .map(Behavior::YieldSized)
            .ok_or_else(|| "yield_sized behavior must carry size".into()),
        Some("opaque") => {
            let label = behavior["label"]
                .as_str()
                .ok_or("opaque behavior must carry label")?;
            Ok(Behavior::Opaque(register_opaque(opaques, label)))
        }
        Some("read_label") => Ok(Behavior::ReadLabel),
        Some("counter") => Ok(Behavior::Counter(AtomicI64::new(0))),
        other => Err(format!("unknown stub behavior {other:?}")),
    }
}

/// Registered so the tagger can recover its identity from a resolved
/// Handle.
fn register_opaque(opaques: &mut Opaques, label: &str) -> Arc<dyn Receiver> {
    let object: Arc<dyn Receiver> = (AnswersLabel {
        label: label.to_string(),
    })
    .into_receiver();
    opaques.push((label.to_string(), object.clone()));
    object
}

/// A deliberately non-wire host object with a scenario-declared
/// identity; its only Service surface is `label`, mirroring the Ruby
/// executor's `Parity::AnswersLabel` struct.
struct AnswersLabel {
    label: String,
}

impl ValueReceiver for AnswersLabel {
    fn call(
        &self,
        method: &str,
        _args: &[Value],
        _kwargs: &[(String, Value)],
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Value, Fault> {
        match method {
            "label" => Ok(Value::Str(self.label.clone())),
            _ => Err(Fault::new(
                FaultKind::Undefined,
                format!("method :{method} is not a Service method"),
            )),
        }
    }
}

/// A bound receiver whose behavior is fully described by the scenario.
/// An `exposed` list is the scenario's respond_to_guest? narrowing —
/// absent means the surface stays unchanged.
struct AnswersFromScenario {
    methods: HashMap<String, Behavior>,
    exposed_methods: Option<Vec<String>>,
}

impl ValueReceiver for AnswersFromScenario {
    fn call(
        &self,
        method: &str,
        args: &[Value],
        kwargs: &[(String, Value)],
        block: Option<&mut Yielder<'_>>,
        handles: &Handles<'_>,
    ) -> Result<Value, Fault> {
        match self.methods.get(method) {
            Some(Behavior::Echo) => Ok(args.first().cloned().unwrap_or(Value::Nil)),
            Some(Behavior::EchoPositional) => {
                if kwargs.is_empty() {
                    Ok(args.first().cloned().unwrap_or(Value::Nil))
                } else {
                    // Ruby's binding failure counts the kwargs as one
                    // trailing positional hash; mirror the wording.
                    Err(Fault::new(
                        FaultKind::Argument,
                        format!(
                            "wrong number of arguments (given {}, expected 0..1)",
                            args.len() + 1
                        ),
                    ))
                }
            }
            Some(Behavior::Value(value)) => Ok(value.clone()),
            Some(Behavior::Raise(message)) => Err(Fault::new(FaultKind::Runtime, message.clone())),
            Some(Behavior::YieldEach) => yield_each(args, block),
            Some(Behavior::YieldAll) => yield_all(args, block),
            Some(Behavior::YieldSized(size)) => {
                let block = block.ok_or_else(no_block)?;
                Ok(block.call_values(&[Value::Str("x".repeat(*size))])?)
            }
            Some(Behavior::Opaque(object)) => Ok(Value::Handle(handles.alloc(object.clone())?)),
            Some(Behavior::ReadLabel) => read_label(args, handles),
            Some(Behavior::Counter(count)) => {
                Ok(Value::Int(count.fetch_add(1, Ordering::Relaxed) + 1))
            }
            None => Err(Fault::new(
                FaultKind::Undefined,
                format!("method :{method} is not a Service method"),
            )),
        }
    }

    fn responds_to_guest(&self, method: &str) -> bool {
        self.exposed_methods
            .as_ref()
            .is_none_or(|names| names.iter().any(|name| name == method))
    }
}

/// Mirrors the Ruby stub reading `arg.label` off the restored object the
/// dispatcher handed it.
fn read_label(args: &[Value], handles: &Handles<'_>) -> Result<Value, Fault> {
    let mut arg = args
        .first()
        .ok_or_else(|| Fault::new(FaultKind::Runtime, "read_label needs an argument"))?;
    while let Value::Array(items) = arg {
        arg = items
            .first()
            .ok_or_else(|| Fault::new(FaultKind::Runtime, "read_label got an empty Array"))?;
    }
    // A Handle is an id wherever it travels; this schema spells one as
    // `Value::Handle`, so reading it out is a destructure and the table
    // takes it from there.
    let Value::Handle(id) = arg else {
        return Err(Fault::new(
            FaultKind::Runtime,
            "read_label needs a live Handle",
        ));
    };
    let object = handles
        .resolve(*id)
        .ok_or_else(|| Fault::new(FaultKind::Runtime, "read_label needs a live Handle"))?;
    // Reaching another Receiver means speaking its schema: every stub
    // here stands at the value seam, so encode the empty argument payload and
    // decode what it answers with.
    let payload = to_vec(&Arguments::default())
        .map_err(|err| Fault::new(FaultKind::Runtime, err.to_string()))?;
    let body = object.call("label", &payload, None, handles)?;
    from_slice::<Value>(&body).map_err(|err| Fault::new(FaultKind::Runtime, err.to_string()))
}

/// A call without a block mirrors the Ruby stub's `nil.call` crash — a
/// runtime fault, never a stub-declared one.
fn no_block() -> Fault {
    Fault::new(
        FaultKind::Runtime,
        "NoMethodError: undefined method 'call' for nil",
    )
}

fn yield_each(args: &[Value], block: Option<&mut Yielder<'_>>) -> Result<Value, Fault> {
    let block = block.ok_or_else(no_block)?;
    let mut out = Vec::with_capacity(args.len());
    for arg in args {
        out.push(block.call_values(std::slice::from_ref(arg))?);
    }
    Ok(Value::Array(out))
}

fn yield_all(args: &[Value], block: Option<&mut Yielder<'_>>) -> Result<Value, Fault> {
    let block = block.ok_or_else(no_block)?;
    let answers: Vec<_> = args
        .iter()
        .map(|arg| block.call_values(std::slice::from_ref(arg)))
        .collect();
    let values: Result<Vec<Value>, _> = answers.into_iter().collect();
    Ok(Value::Array(values?))
}

/// `late_bind` runs no guest, so it has no Execution and reports the empty
/// readout.
fn observe(
    sandbox: &mut Sandbox,
    invocation: &Json,
    opaques: &mut Opaques,
) -> Result<Json, String> {
    let mut observable = Map::new();
    let execution: Option<Execution> = match invocation["verb"].as_str() {
        Some("eval") | Some("run") => match run_verb(sandbox, invocation, opaques)? {
            Ok(execution) => {
                match execution.value() {
                    Ok(value) => {
                        let tagged_value = tag_value(&value, &execution, opaques);
                        observable.insert("status".into(), json!("ok"));
                        observable.insert("value".into(), tagged_value);
                    }
                    Err(error) => write_failure(&mut observable, &error),
                }
                Some(execution)
            }
            // The guest never started, so there is no Execution to observe.
            Err(error) => {
                write_failure(&mut observable, &error);
                None
            }
        },
        Some("late_bind") => {
            match late_bind(sandbox, invocation)? {
                Ok(_nil) => {
                    observable.insert("status".into(), json!("ok"));
                    observable.insert("value".into(), json!({ "t": "nil" }));
                }
                Err(error) => write_failure(&mut observable, &error),
            }
            None
        }
        other => return Err(format!("unknown invocation verb {other:?}")),
    };
    write_observables(&mut observable, execution.as_ref());
    Ok(Json::Object(observable))
}

/// The outer `Err` is a malformed scenario, not an invocation failure.
fn run_verb(
    sandbox: &mut Sandbox,
    invocation: &Json,
    opaques: &mut Opaques,
) -> Result<Result<Execution, Error>, String> {
    match invocation["verb"].as_str() {
        Some("eval") => {
            let source = invocation["source"]
                .as_str()
                .ok_or("eval invocation must carry source")?;
            Ok(match invocation["overrides"].as_array() {
                Some(overrides) => {
                    let stubs = override_stubs(overrides, opaques)?;
                    sandbox.eval_with(source, move |ctx| {
                        for (path, object) in stubs {
                            ctx.bind(&path, object)?;
                        }
                        Ok(())
                    })
                }
                None => sandbox.eval(source),
            })
        }
        Some("run") => {
            let target = invocation["target"]
                .as_str()
                .ok_or("run invocation must carry target")?;
            let args = match invocation["args"].as_array() {
                Some(tagged_values) => tagged_values
                    .iter()
                    .map(|tag| untag_run_arg(tag, opaques))
                    .collect::<Result<_, _>>()?,
                None => Vec::new(),
            };
            let kwargs = match invocation["kwargs"].as_object() {
                Some(tagged_values) => tagged_values
                    .iter()
                    .map(|(key, tag)| Ok((key.clone(), untag_run_arg(tag, opaques)?)))
                    .collect::<Result<_, String>>()?,
                None => Vec::new(),
            };
            Ok(match invocation["overrides"].as_array() {
                Some(overrides) => {
                    let stubs = override_stubs(overrides, opaques)?;
                    sandbox.run_with(target, RunPayload::from_values(args, kwargs), move |ctx| {
                        for (path, object) in stubs {
                            ctx.bind(&path, object)?;
                        }
                        Ok(())
                    })
                }
                None => sandbox.run(target, RunPayload::from_values(args, kwargs)),
            })
        }
        other => Err(format!("unknown invocation verb {other:?}")),
    }
}

fn write_failure(observable: &mut Map<String, Json>, error: &Error) {
    let (status, failure) = classify(error);
    observable.insert("status".into(), json!(status));
    if let Error::Exit(code) = error {
        observable.insert("exit_status".into(), json!(code));
    }
    if let Some(failure) = failure {
        // The observable key stays `class`: it is the cross-frontend
        // comparison key the Ruby executor writes from `error.klass`.
        observable.insert("class".into(), json!(failure.name));
        observable.insert("message".into(), json!(failure.message));
    }
}

fn write_observables(observable: &mut Map<String, Json>, execution: Option<&Execution>) {
    let (stdout_hex, stderr_hex, stdout_truncated, stderr_truncated, usage) = match execution {
        Some(execution) => {
            let usage = execution.usage();
            (
                hex(execution.stdout()),
                hex(execution.stderr()),
                execution.stdout_truncated(),
                execution.stderr_truncated(),
                json!({
                    "wall_time": usage.wall_time,
                    "memory_peak": usage.memory_peak,
                    "cpu_time": usage.cpu_time,
                    "delays": {
                        "io": delay(usage.delays.io),
                        "lock": delay(usage.delays.lock),
                    },
                }),
            )
        }
        None => (String::new(), String::new(), false, false, Json::Null),
    };
    observable.insert("stdout_hex".into(), json!(stdout_hex));
    observable.insert("stderr_hex".into(), json!(stderr_hex));
    observable.insert("stdout_truncated".into(), json!(stdout_truncated));
    observable.insert("stderr_truncated".into(), json!(stderr_truncated));
    observable.insert("usage".into(), usage);
}

/// The per-invocation override stubs an `eval_with` closure binds, one entry
/// per overridden path.
type OverrideStubs = Vec<(String, Arc<dyn Receiver>)>;

/// Mirrors the Ruby executor's `ctx.bind` override.
fn override_stubs(overrides: &[Json], opaques: &mut Opaques) -> Result<OverrideStubs, String> {
    overrides
        .iter()
        .map(|spec| {
            let path = spec["path"]
                .as_str()
                .ok_or("override must carry path")?
                .to_string();
            let mut methods = HashMap::new();
            if let Some(entries) = spec["methods"].as_object() {
                for (name, behavior) in entries {
                    methods.insert(name.clone(), parse_behavior(behavior, opaques)?);
                }
            }
            let stub: Arc<dyn Receiver> = (AnswersFromScenario {
                methods,
                exposed_methods: None,
            })
            .into_receiver();
            Ok((path, stub))
        })
        .collect()
}

/// A registration arriving after the first invocation: the seal
/// refusal is the observable; a successful bind observes as ok.
fn late_bind(sandbox: &mut Sandbox, invocation: &Json) -> Result<Result<Value, Error>, String> {
    let path = invocation["name"]
        .as_str()
        .ok_or("late_bind invocation must carry name")?;
    let stub = AnswersFromScenario {
        methods: HashMap::new(),
        exposed_methods: None,
    };
    Ok(sandbox
        .bind(path, stub.into_receiver())
        .map(|()| Value::Nil))
}

/// The wildcard arm answers a status the Ruby executor never produces, so
/// an SDK error variant this runner does not yet classify surfaces as a
/// loud parity mismatch instead of a silent bucket.
fn classify(error: &Error) -> (&'static str, Option<&kobako::Failure>) {
    match error {
        Error::Timeout(_) | Error::CpuTimeout(_) => ("timeout", None),
        Error::MemoryLimit(_) => ("memory_limit", None),
        Error::Trap(_) => ("trap", None),
        Error::Sandbox(failure) => ("sandbox", Some(failure)),
        Error::Bytecode(failure) => ("bytecode", Some(failure)),
        Error::UnsupportedFlag(failure) => ("unsupported_flag", Some(failure)),
        Error::Service(failure) => ("service", Some(failure)),
        Error::Exit(_) => ("exit", None),
        Error::Setup(_) => ("setup", None),
        Error::Sealed(_) => ("sealed", None),
        Error::Argument { .. } => ("argument", None),
        _ => ("unclassified_error_variant", None),
    }
}

/// Tagged JSON form of a wire `Value` — lossless (ints ride as
/// strings, bytes as hex, map order preserved) so both executors
/// render byte-identical tags. A Handle tags as the identity of the
/// host object it resolves to — the Ruby executor sees the restored
/// object itself, so a raw id would never compare.
fn tag_value(value: &Value, execution: &Execution, opaques: &Opaques) -> Json {
    match value {
        Value::Nil => json!({"t": "nil"}),
        Value::Bool(b) => json!({"t": "bool", "v": b}),
        Value::Int(n) => json!({"t": "int", "v": n.to_string()}),
        Value::UInt(n) => json!({"t": "int", "v": n.to_string()}),
        Value::Float(f) => json!({"t": "float", "v": f}),
        Value::Str(s) => json!({"t": "str", "v": s}),
        Value::Bin(bytes) => json!({"t": "bin", "hex": hex(bytes)}),
        Value::Sym(name) => json!({"t": "sym", "v": name}),
        Value::Array(items) => {
            json!({"t": "array", "v": items.iter().map(|v| tag_value(v, execution, opaques)).collect::<Vec<_>>()})
        }
        Value::Map(pairs) => json!({
            "t": "map",
            "v": pairs
                .iter()
                .map(|(k, v)| json!([tag_value(k, execution, opaques), tag_value(v, execution, opaques)]))
                .collect::<Vec<_>>(),
        }),
        Value::Handle(_) => {
            json!({"t": "opaque", "label": handle_label(value, execution, opaques)})
        }
    }
}

/// Resolves against the invocation's own `Execution`, which owns the
/// Handle table its result stands in.
fn handle_label(value: &Value, execution: &Execution, opaques: &Opaques) -> Option<String> {
    let Value::Handle(id) = value else {
        return None;
    };
    let receiver = execution.resolve(*id)?;
    opaques
        .iter()
        .find(|(_, object)| Arc::ptr_eq(object, &receiver))
        .map(|(label, _)| label.clone())
}

fn untag_run_arg(tagged_value: &Json, opaques: &mut Opaques) -> Result<RunArg, String> {
    if tagged_value["t"].as_str() == Some("opaque") {
        let label = tagged_value["label"]
            .as_str()
            .ok_or_else(|| format!("malformed tagged value: {tagged_value}"))?;
        return Ok(RunArg::Object(register_opaque(opaques, label)));
    }
    untag_value(tagged_value).map(RunArg::Value)
}

/// Tagged JSON back to a wire `Value` (stub constants in scenarios).
fn untag_value(tagged_value: &Json) -> Result<Value, String> {
    let err = || format!("malformed tagged value: {tagged_value}");
    match tagged_value["t"].as_str().ok_or_else(err)? {
        "nil" => Ok(Value::Nil),
        "bool" => Ok(Value::Bool(tagged_value["v"].as_bool().ok_or_else(err)?)),
        "int" => {
            // The tag rides both signed and unsigned wire ints as one
            // decimal string; accept the full range back.
            let digits = tagged_value["v"].as_str().ok_or_else(err)?;
            digits
                .parse()
                .map(Value::Int)
                .or_else(|_| digits.parse().map(Value::UInt))
                .map_err(|_| err())
        }
        "float" => Ok(Value::Float(tagged_value["v"].as_f64().ok_or_else(err)?)),
        "str" => Ok(Value::Str(
            tagged_value["v"].as_str().ok_or_else(err)?.into(),
        )),
        "bin" => Ok(Value::Bin(unhex(
            tagged_value["hex"].as_str().ok_or_else(err)?,
        )?)),
        "sym" => Ok(Value::Sym(
            tagged_value["v"].as_str().ok_or_else(err)?.into(),
        )),
        "array" => {
            let items = tagged_value["v"].as_array().ok_or_else(err)?;
            Ok(Value::Array(
                items.iter().map(untag_value).collect::<Result<_, _>>()?,
            ))
        }
        "map" => {
            let pairs = tagged_value["v"].as_array().ok_or_else(err)?;
            let mut entries = Vec::with_capacity(pairs.len());
            for pair in pairs {
                let kv = pair.as_array().filter(|kv| kv.len() == 2).ok_or_else(err)?;
                entries.push((untag_value(&kv[0])?, untag_value(&kv[1])?));
            }
            Ok(Value::Map(entries))
        }
        _ => Err(err()),
    }
}

fn delay(delay: kobako::Delay) -> Json {
    json!({ "count": delay.count, "total": delay.total })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("hex payload must have even length".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}
