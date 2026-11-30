# frozen_string_literal: true

require_relative "../registry"

# What the guest pays per invocation before the script's first line runs,
# for input a Host App controls: compiling the script, and defining each
# bound Service. Both happen before a script can record a span, so no
# segment of a run shows them.
plain = ->(rate) { Kobako::Sandbox.new(sample_rate: rate) }
one_statement = { step: ->(sandbox) { sandbox.eval("nil") } }

# Compiling a statement; it costs the same whether the statement runs, so
# the source is statements that do nothing. A per-statement time growing
# with the count is a compiler going super-linear.
[100, 400].each do |count|
  source = (["nil"] * count).join("\n")
  Kobako::Bench::V2.row(
    id: "guest_setup/statements-#{count}", title: "Compiling one of #{count} statements",
    unit: "time per statement", sandbox: plain, step: ->(sandbox) { sandbox.eval(source) },
    minus: one_statement, per: count - 1
  )
end

# Defining a bound Service the script never calls, by the shape of its path:
# a top-level name, names sharing one namespace, and names each in its own.
count = 32
{
  "top" => ->(i) { "Svc#{i}" },
  "shared-namespace" => ->(i) { "Bench::Svc#{i}" },
  "own-namespace" => ->(i) { "Bench#{i}::Svc#{i}" }
}.each do |shape, path|
  Kobako::Bench::V2.row(
    id: "guest_setup/bound-service-#{shape}-k#{count}", title: "Defining a bound Service, #{shape.tr("-", " ")}",
    unit: "time per Service",
    sandbox: ->(rate) { plain.call(rate).tap { |sandbox| count.times { |i| sandbox.bind(path.call(i), -> { 1 }) } } },
    step: ->(sandbox) { sandbox.eval("nil") }, minus: { sandbox: plain, **one_statement }, per: count
  )
end
