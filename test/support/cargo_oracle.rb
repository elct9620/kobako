# frozen_string_literal: true

require "open3"
require "rbconfig"
require_relative "paths"

# Test helper for driving a Rust "oracle" subprocess from a Minitest test.
#
# The oracle pattern:
#
#   1. Build a Rust binary of +crates/kobako-parity+ via
#      +cargo build --release --manifest-path ...+. The build result is
#      memoised per binary name so a slow cargo invocation happens once
#      even when multiple tests share the helper.
#   2. Spawn the binary as a long-lived subprocess via +Open3.popen2+;
#      both pipes are switched to +binmode+ so binary payloads survive
#      intact.
#   3. Exchange length-prefixed binary frames over stdin / stdout. The
#      frame header is a 4-byte big-endian +u32+ whose high bit is an
#      error flag and whose low 31 bits encode the payload length.
#
# +cargo+ is not assumed to be on PATH. Callers check +#ensure_built.status+
# and +skip+ on +:no_cargo+ (clean checkout without Rust toolchain) or
# +flunk+ on +:build_failed+ (build broken — surface the captured output).
class CargoOracle
  ERROR_FLAG = 0x8000_0000

  # The ext's target directory, so an oracle's release build reuses the
  # dependencies the ext's build compiled rather than compiling them again;
  # cargo's own +CARGO_TARGET_DIR+ names it where one is set.
  TARGET_DIR = File.expand_path(ENV.fetch("CARGO_TARGET_DIR") { TestPaths.source("target") })

  # Set once every oracle is built, and inherited by the processes started
  # after: each then only finds its binary, as a build of its own would
  # re-link the one another process is spawning.
  BUILT_ENV_VAR = "KOBAKO_ORACLES_BUILT"

  # Outcome of a one-shot +cargo build --release+ for a single binary.
  # +status+ is one of +:ok+, +:no_cargo+, +:build_failed+; +error+
  # carries the captured combined stdout/stderr on +:build_failed+ and
  # is +nil+ otherwise.
  BuildResult = Data.define(:status, :error)

  # Per-test-process build cache, keyed by +bin_name+. Indexed by name
  # rather than by +CargoOracle+ instance so two tests asking for the
  # same oracle (constructed independently) still share the build.
  @builds = {}

  class << self
    attr_reader :builds

    # Build every oracle of +crate_dir+ before the processes driving them
    # start, and leave +BUILT_ENV_VAR+ set for them. Without cargo the
    # oracle checks say so themselves.
    def build_all(crate_dir)
      return unless cargo_on_path?

      system(*build_command(crate_dir, "--bins"), exception: true)
      ENV[BUILT_ENV_VAR] = "1"
    end

    # The release build of +crate_dir+'s binaries +selection+ names.
    def build_command(crate_dir, *selection)
      ["cargo", "build", "--release", "--manifest-path", File.join(crate_dir, "Cargo.toml"),
       "--target-dir", TARGET_DIR, *selection]
    end

    # Asks cargo itself rather than a POSIX shell, which Windows lacks.
    def cargo_on_path?
      system("cargo", "--version", out: File::NULL, err: File::NULL)
    end
  end

  # +crate_dir+ is the Rust crate root (the directory containing
  # +Cargo.toml+). +bin_name+ is the +[[bin]]+ target the oracle is
  # built from.
  def initialize(crate_dir:, bin_name:)
    @crate_dir = crate_dir
    @bin_name = bin_name
  end

  attr_reader :bin_name

  # Absolute path to the oracle binary under +TARGET_DIR+. The host's
  # executable suffix follows the name, so on Windows it is the +.exe+
  # cargo wrote.
  def binary_path
    @binary_path ||= File.join(TARGET_DIR, "release", "#{@bin_name}#{RbConfig::CONFIG["EXEEXT"]}")
  end

  # Memoised build of the oracle binary. Returns a +BuildResult+. Safe
  # to call from +setup+ on every test method — the actual cargo
  # invocation happens once per process.
  def ensure_built
    self.class.builds[@bin_name] ||= cargo_build
  end

  # Spawn the oracle subprocess and return a +Channel+ facade. The
  # caller owns the lifecycle — call +#close+ in +teardown+ or wrap
  # the whole exchange in +#open+ to get automatic cleanup.
  def spawn
    Channel.new(*Open3.popen2(binary_path))
  end

  # Spawn the oracle, yield the +Channel+ facade, and close it on block
  # exit (including on exception). Preferred for tests that exchange
  # many frames inside a single test method.
  def open
    channel = spawn
    yield channel
  ensure
    channel&.close
  end

  private

  def cargo_build
    return existing_build if ENV.key?(BUILT_ENV_VAR)
    return BuildResult.new(status: :no_cargo, error: nil) unless self.class.cargo_on_path?

    out, status = Open3.capture2e(*self.class.build_command(@crate_dir, "--bin", @bin_name))
    return BuildResult.new(status: :ok, error: nil) if status.success? && File.executable?(binary_path)

    BuildResult.new(status: :build_failed, error: out)
  end

  def existing_build
    return BuildResult.new(status: :ok, error: nil) if File.executable?(binary_path)

    BuildResult.new(status: :build_failed,
                    error: "#{binary_path} is missing; `rake test` builds it before the processes start")
  end

  # Framed I/O channel to a spawned oracle subprocess. +send_frame+
  # writes a length-prefixed frame; +read_frame+ returns +[body,
  # error_flag]+ where +body+ is the binary payload and +error_flag+ is
  # +true+ when the oracle set the high bit of the length word. Both
  # pipes are forced to +binmode+ at construction so callers never
  # need to remember.
  #
  # Named +Channel+ rather than +Process+ so +Process.kill+ inside it
  # reaches +::Process+.
  class Channel
    # The longest an oracle may take to answer one frame: a guest past its
    # default 60-second deadline still answers within it, so one that has
    # not answered is stuck, and the suite must not wait on it.
    ANSWER_DEADLINE = 120

    def initialize(stdin, stdout, wait_thr)
      @stdin = stdin
      @stdout = stdout
      @wait_thr = wait_thr
      @stdin.binmode
      @stdout.binmode
      @stdout.timeout = ANSWER_DEADLINE
    end

    def send_frame(payload)
      @stdin.write([payload.bytesize].pack("N"))
      @stdin.write(payload)
      @stdin.flush
    end

    # Read one result frame. Returns +[body, error_flag]+. Raises
    # +EOFError+ if the stream closed before a full header arrived,
    # +IOError+ if the body is shorter than the header advertised, and
    # +IO::TimeoutError+ once the oracle, stuck past ANSWER_DEADLINE, was
    # killed.
    def read_frame
      word = read_header
      body = read_body(word & ~ERROR_FLAG)
      [body, word.anybits?(ERROR_FLAG)]
    rescue IO::TimeoutError
      Process.kill(:KILL, @wait_thr.pid)
      raise IO::TimeoutError, "the oracle answered nothing within #{ANSWER_DEADLINE}s and was killed; " \
                              "what the frame it was sent asks for never finished"
    end

    # Close both pipes and reap the oracle; one that has not exited within
    # ANSWER_DEADLINE of its stdin closing is killed.
    def close
      safe_close(@stdin)
      drain_stdout
      safe_close(@stdout)
      return if @wait_thr.join(ANSWER_DEADLINE)

      Process.kill(:KILL, @wait_thr.pid)
      @wait_thr.join
    end

    private

    def read_header
      hdr = @stdout.read(4)
      raise EOFError, "oracle stdout closed; no header" if hdr.nil? || hdr.bytesize < 4

      hdr.unpack1("N")
    end

    def read_body(len)
      return "".b if len.zero?

      body = @stdout.read(len)
      return body unless body.nil? || body.bytesize != len

      raise IOError, "oracle stdout truncated (header said #{len} bytes, got #{body&.bytesize.inspect})"
    end

    def safe_close(io)
      io&.close unless io&.closed?
    end

    # Drain any remaining stdout so the child can exit cleanly. The
    # rescue is intentional — we only care about a tidy shutdown, not
    # the bytes themselves.
    def drain_stdout
      @stdout&.read
    rescue StandardError
      nil
    end
  end
end
