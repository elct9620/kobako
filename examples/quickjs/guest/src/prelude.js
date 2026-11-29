// The JavaScript half of the guest, evaluated once per invocation before any
// snippet or script. It receives the native bridges and returns the factories
// the Rust half builds Services and Handles with.
//
// Everything a script may reach is installed here: `Kobako` with the error
// classes a Service call throws, `console`, and `fs`. Nothing else of the
// host is reachable except the bound Services themselves.
(function (native, HANDLE) {
  "use strict";

  // The classes a Service call throws, named as the Ruby host names them so an
  // uncaught one is attributed to the Service rather than to the script.
  class ServiceError extends Error {}
  class NoServiceError extends ServiceError {}
  class ServiceArgumentError extends ServiceError {}
  class TransportError extends Error {}
  class UnsupportedError extends Error {}
  const named = [
    [ServiceError, "Kobako::ServiceError"],
    [NoServiceError, "Kobako::NoServiceError"],
    [ServiceArgumentError, "Kobako::ServiceArgumentError"],
    [TransportError, "Kobako::Transport::Error"],
    [UnsupportedError, "Kobako::UnsupportedError"],
  ];
  for (const [klass, name] of named) {
    Object.defineProperty(klass.prototype, "name", { value: name });
  }
  const FAULTS = {
    runtime: ServiceError,
    undefined: NoServiceError,
    argument: ServiceArgumentError,
    internal: TransportError,
  };

  // The exception the last block threw. A Service that does not rescue it
  // answers with a block fault, and the call rethrows this very object.
  let blockError;

  function asBlock(fn) {
    return function (...args) {
      blockError = undefined;
      try {
        return fn(...args);
      } catch (error) {
        blockError = error;
        throw error;
      }
    };
  }

  // Every Service and Handle proxy, which reads as a null-prototype object
  // but is never a plain one.
  const references = new WeakSet();

  // Keyword arguments ride only through `method.callKwargs(...args, kwargs)`,
  // as Pyodide calls Python: a plain object passed positionally stays a Hash.
  function isPlainObject(value) {
    if (value === null || typeof value !== "object" || references.has(value)) return false;
    const prototype = Object.getPrototypeOf(value);
    return prototype === Object.prototype || prototype === null;
  }

  // One round trip to the host. A trailing function is the call's block: a
  // function cannot cross the wire, so it can mean nothing else there.
  function call(kind, target, method, args, withKwargs) {
    const block = typeof args[args.length - 1] === "function" ? asBlock(args.pop()) : undefined;
    let kwargs;
    if (withKwargs) {
      kwargs = args.pop();
      if (!isPlainObject(kwargs)) throw new TypeError("callKwargs takes its keyword arguments as a plain object, last");
    }
    const [status, value, message] = native.call(kind, target, method, args, block, kwargs);
    switch (status) {
      case "ok":
        return value;
      case "fault":
        if (value === "block" && blockError !== undefined) throw blockError;
        throw new (FAULTS[value] || ServiceError)(message);
      case "unsupported":
        throw new UnsupportedError(message);
      default:
        throw new TransportError(message);
    }
  }

  // A Service or a Handle: every property read names a method on the host
  // object, except what the proxy itself holds and `then`, so returning one
  // from an async function never mistakes it for a Promise.
  function reference(kind, target) {
    const own = Object.create(null);
    const methods = new Map();
    const proxy = new Proxy(own, {
      get(holder, name) {
        if (name === HANDLE) return kind === 1 ? target : undefined;
        if (typeof name !== "string" || name === "then") return undefined;
        if (name in holder) return holder[name];
        let method = methods.get(name);
        if (method === undefined) {
          method = (...args) => call(kind, target, name, args, false);
          method.callKwargs = (...args) => call(kind, target, name, args, true);
          methods.set(name, method);
        }
        return method;
      },
    });
    references.add(proxy);
    return proxy;
  }

  // `console` writes to the guest's stdout and stderr, which the host
  // captures per invocation.
  function format(value) {
    if (typeof value === "string") return value;
    try {
      const json = JSON.stringify(value);
      return json === undefined ? String(value) : json;
    } catch (_) {
      return String(value);
    }
  }
  const write = (fd) => (...args) => native.write(fd, args.map(format).join(" ") + "\n");
  globalThis.console = {
    log: write(1),
    info: write(1),
    warn: write(2),
    error: write(2),
  };

  // `fs` follows Node's synchronous calls and the errors they throw. The guest
  // reaches only what a Mount grants; every refusal arrives as its errno.
  function fsCall(syscall, path, result) {
    const [ok, value, message] = result;
    if (ok) return value;
    throw Object.assign(new Error(`${value}: ${message}, ${syscall} '${path}'`), { code: value, syscall, path });
  }
  globalThis.fs = {
    // Text when an encoding is named, otherwise the bytes as a Uint8Array.
    readFileSync(path, options) {
      const encoding = typeof options === "string" ? options : options && options.encoding;
      const text = encoding === "utf8" || encoding === "utf-8";
      return fsCall("open", path, native.readFile(String(path), text));
    },
    // A string is written as UTF-8; a Uint8Array or ArrayBuffer as its bytes.
    writeFileSync(path, data) {
      fsCall("open", path, native.writeFile(String(path), data));
    },
  };

  globalThis.Kobako = Object.freeze({
    ServiceError,
    NoServiceError,
    ServiceArgumentError,
    TransportError,
    UnsupportedError,
  });

  return {
    service: (path) => reference(0, path),
    handle: (id) => reference(1, id),
  };
})
