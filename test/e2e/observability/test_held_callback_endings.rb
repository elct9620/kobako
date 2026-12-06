# frozen_string_literal: true

require "test_helper"

# E2E — a call into the Host App's Ruby other than a Service, which ends the
# run by raising an exception that is not a StandardError or by throwing,
# closes its span with what ended the run. Each runs as a child process under
# both GVL modes: a throw that loses its target crashes the process, so a
# crash fails through the child's status.
class TestObservabilityHeldCallbackEndings < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  PRELUDE = <<~RUBY
    require "kobako"
    class KeepsExecution
      attr_reader :execution
      def emit(execution, _error) = @execution = execution
    end
    class InterruptsOpen
      def open(*) = raise(Interrupt)
      def stat(_path) = File.stat(RbConfig.ruby)
    end
    def last_exit(keeper, name)
      keeper.execution.events.select { |event| event.name == name && event.phase == :exit }.last.payload
    end
    def sandbox(keeper, **)
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                          subscribers: [keeper], **)
    end
    def credential_sandbox(keeper, &value)
      mock = Kobako::Network::Mock.new.tap { |m| m.resolve("api.test", to: "93.184.216.34") }
      sandbox(keeper, network: mock).network(:web) do |net|
        net.endpoint "api.test", port: 443
        net.credential(:bearer, placeholder: "kobako-token", &value)
      end
    end
    REQUEST = 'Net::HTTP.start("api.test", 443, use_ssl: true) { |h| h.get("/", { "Authorization" => "Bearer kobako-token" }) }'
  RUBY

  SCRIPT = <<~RUBY
    filesystem = KeepsExecution.new
    begin
      sandbox(filesystem).mount("/m", InterruptsOpen.new).eval('File.read("/m/a")')
    rescue Interrupt
    end
    policy = KeepsExecution.new
    tmpfs = Kobako::Filesystem::Tmpfs.new
    catch(:out) { sandbox(policy).mount("/d", tmpfs, access: :read_write) { throw :out }.eval('File.write("/d/a", "x")') }
    credential = KeepsExecution.new
    catch(:out) { credential_sandbox(credential) { throw :out }.eval(REQUEST) }
    network = KeepsExecution.new
    resolving = Kobako::Network::Mock.new.tap { |m| m.resolve("api.test", to: "93.184.216.34") }
    catch(:out) do
      sandbox(network, network: resolving).network(:web) do |net|
        net.endpoint "api.test", port: 443
        net.policy(:connect) { throw :out }
      end.eval(REQUEST)
    end
    print last_exit(filesystem, "filesystem:call")[:exception]&.first, " ",
          last_exit(policy, "mount:policy") == { forced: true }, " ",
          last_exit(credential, "network:credential") == { forced: true }, " ",
          last_exit(network, "network:policy") == { forced: true }
  RUBY

  %i[hold release].each do |gvl|
    # @behavior OB-102
    define_method(:"test_a_non_service_callback_that_ends_the_run_closes_its_span_with_what_ended_it_under_#{gvl}") do
      assert_equal "Interrupt true true true", run_ruby("#{PRELUDE}#{SCRIPT}", gvl.to_s),
                   "under gvl: :#{gvl}, a Ruby Filesystem's open raising Interrupt must close filesystem:call with " \
                   "Interrupt as the exception, and a Mount's block, a credential, or a policy(:connect) " \
                   "block throwing must close its span as forced"
    end
  end
end
