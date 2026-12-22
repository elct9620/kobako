;; A command: a component exporting `wasi:cli/run` and no downcall, as a WASI
;; 0.2 toolchain builds a program. Past the program name, its first argument's
;; first byte picks what it does.
;;
;;   e  write the second argument, then the standard input, and end well
;;   f  end with a failure
;;   x  exit with status 7
;;   c  call `S#each` with no arguments and write the string it answers
;;
;; It imports no `preamble`. Its WASI names state 0.2.0, an older version than
;; the host's, as a program built by an older toolchain states one. The ABI
;; version is the one in the import name; update it by hand on a bump, same as
;; `minimal_abi_ok.wat`.
(component
  (import "kobako:abi/host@0.6.0" (instance $host
    (export "upcall" (func (param "request" (list u8)) (result (list u8))))))
  (import "wasi:cli/environment@0.2.0" (instance $environment
    (export "get-arguments" (func (result (list string))))))
  (import "wasi:cli/exit@0.2.0" (instance $exit
    (export "exit-with-code" (func (param "status-code" u8)))))
  (import "wasi:io/error@0.2.0" (instance $io_error
    (export "error" (type (sub resource)))))
  (alias export $io_error "error" (type $error))
  (import "wasi:io/streams@0.2.0" (instance $streams
    (export "input-stream" (type $input (sub resource)))
    (export "output-stream" (type $output (sub resource)))
    (alias outer 1 $error (type $outer_error))
    (export "error" (type $error (eq $outer_error)))
    (type $failure (variant (case "last-operation-failed" (own $error)) (case "closed")))
    (export "stream-error" (type $stream_error (eq $failure)))
    (export "[method]input-stream.blocking-read" (func
      (param "self" (borrow $input)) (param "len" u64)
      (result (result (list u8) (error $stream_error)))))
    (export "[method]output-stream.blocking-write-and-flush" (func
      (param "self" (borrow $output)) (param "contents" (list u8))
      (result (result (error $stream_error)))))))
  (alias export $streams "input-stream" (type $input_stream))
  (alias export $streams "output-stream" (type $output_stream))
  (import "wasi:cli/stdin@0.2.0" (instance $stdin
    (alias outer 1 $input_stream (type $outer_input))
    (export "input-stream" (type $input (eq $outer_input)))
    (export "get-stdin" (func (result (own $input))))))
  (import "wasi:cli/stdout@0.2.0" (instance $stdout
    (alias outer 1 $output_stream (type $outer_output))
    (export "output-stream" (type $output (eq $outer_output)))
    (export "get-stdout" (func (result (own $output))))))

  (core module $libc
    (memory (export "memory") 1)
    ;; A bump allocator above the guest's fixed data, aligned to 8.
    (global $next (mut i32) (i32.const 4096))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (global.get $next)
      (global.set $next (i32.and
        (i32.add (i32.add (global.get $next) (local.get 3)) (i32.const 7))
        (i32.const -8)))))
  (core instance $libc (instantiate $libc))

  (core func $upcall (canon lower (func $host "upcall")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core func $arguments (canon lower (func $environment "get-arguments")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core func $exit_with_code (canon lower (func $exit "exit-with-code")))
  (core func $get_stdin (canon lower (func $stdin "get-stdin")))
  (core func $get_stdout (canon lower (func $stdout "get-stdout")))
  (core func $read (canon lower (func $streams "[method]input-stream.blocking-read")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core func $write (canon lower (func $streams "[method]output-stream.blocking-write-and-flush")
    (memory (core memory $libc "memory"))))
  (core instance $host_core
    (export "upcall" (func $upcall))
    (export "arguments" (func $arguments))
    (export "exit" (func $exit_with_code))
    (export "stdin" (func $get_stdin))
    (export "stdout" (func $get_stdout))
    (export "read" (func $read))
    (export "write" (func $write)))

  (core module $guest
    (import "libc" "memory" (memory 1))
    (import "host" "upcall" (func $upcall (param i32 i32 i32)))
    (import "host" "arguments" (func $arguments (param i32)))
    (import "host" "exit" (func $exit (param i32)))
    (import "host" "stdin" (func $stdin (result i32)))
    (import "host" "stdout" (func $stdout (result i32)))
    (import "host" "read" (func $read (param i32 i64 i32)))
    (import "host" "write" (func $write (param i32 i32 i32 i32)))

    ;; A call upcall to `S#each` with no block and no arguments: tag 0x04, then
    ;; kind 0, target "S", method "each", block flag 0, and the payload `[[], {}]`.
    (data (i32.const 64) "\04\00\00\00\00\01S\00\00\00\04each\00\92\90\80")

    (func $print (param $ptr i32) (param $len i32)
      (call $write (call $stdout) (local.get $ptr) (local.get $len) (i32.const 40)))

    ;; Return areas: the arguments at 8, a read at 16, a Reply at 32.
    (func (export "run") (result i32)
      (local $argv i32) (local $mode i32) (local $in i32)
      (call $arguments (i32.const 8))
      (local.set $argv (i32.load (i32.const 8)))
      (local.set $mode (i32.load8_u (i32.load offset=8 (local.get $argv))))
      (if (i32.eq (local.get $mode) (i32.const 0x66)) ;; f
        (then (return (i32.const 1))))
      (if (i32.eq (local.get $mode) (i32.const 0x78)) ;; x
        (then (call $exit (i32.const 7))))
      (if (i32.eq (local.get $mode) (i32.const 0x63)) ;; c
        (then
          (call $upcall (i32.const 64) (i32.const 19) (i32.const 32))
          ;; Past the ok tag and the msgpack marker of a short string.
          (call $print
            (i32.add (i32.load (i32.const 32)) (i32.const 2))
            (i32.sub (i32.load (i32.const 36)) (i32.const 2)))
          (return (i32.const 0))))
      (call $print
        (i32.load offset=16 (local.get $argv))
        (i32.load offset=20 (local.get $argv)))
      (local.set $in (call $stdin))
      (loop $more
        (call $read (local.get $in) (i64.const 1024) (i32.const 16))
        (if (i32.eqz (i32.load8_u (i32.const 16)))
          (then
            (call $print (i32.load (i32.const 20)) (i32.load (i32.const 24)))
            (br $more))))
      (i32.const 0)))
  (core instance $guest (instantiate $guest
    (with "libc" (instance $libc))
    (with "host" (instance $host_core))))

  (func $run (result (result)) (canon lift (core func $guest "run")))
  (instance $command (export "run" (func $run)))
  (export "wasi:cli/run@0.2.0" (instance $command)))
