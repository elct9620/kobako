# frozen_string_literal: true

require_relative "../registry"

# What one guest-to-host dispatch costs the Ruby side while it holds the
# GVL: decoding the arguments, finding the Service, calling it, and encoding
# its reply. The dispatch is driven directly, with no Guest Binary, so the
# boundary and the guest's codec stay out of the time; the Services do no I/O,
# as a Service waiting on I/O lets the GVL go.
bound = {
  "Noop" => -> {}, "Echo" => ->(value) { value }, "Greet" => ->(name:) { name },
  "Small" => -> { Array.new(16) { |i| i } }, "Large" => -> { Array.new(256) { |i| i } }
}

# A callable dispatching one call to +target+ with +args+ and +kwargs+, built
# in the worker, where kobako is loaded.
dispatcher = lambda do |target, args, kwargs|
  services = Kobako::Catalog::Services.new
  bound.each { |name, service| services.bind("Bench::#{name}", service) }
  handles = Kobako::Catalog::Handles.new
  failure = Kobako::Transport::BlockFailure.new
  no_block = ->(_bytes) { raise "a dispatch without a block never yields" }
  call = Kobako::Transport::Call.new(
    target: "Bench::#{target}", method_name: "call", block_given: false,
    payload: Kobako::Payload::Arguments.new(args: args, kwargs: kwargs).encode
  )
  -> { Kobako::Transport::Dispatcher.dispatch(call, services, handles, failure, no_block) }
end

{
  "empty-call" => ["A call answering nil", "Noop", [], {}],
  "integer-argument" => ["A call taking an Integer", "Echo", [42], {}],
  "keyword-argument" => ["A call taking a keyword", "Greet", [], { name: :alice }],
  "return-16" => ["A call answering 16 Integers", "Small", [], {}],
  "return-256" => ["A call answering 256 Integers", "Large", [], {}]
}.each do |name, (title, target, args, kwargs)|
  Kobako::Bench::V2.row(
    id: "dispatch_glue/#{name}", title: title, unit: "time per dispatch", iterations: 1000,
    sandbox: ->(_rate) { dispatcher.call(target, args, kwargs) }, step: :call.to_proc
  )
end
