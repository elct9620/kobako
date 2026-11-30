# frozen_string_literal: true

require_relative "../soak"

module Soak
  # The Linux container a soak runs in beside the host's own, as most of
  # CI runs on Linux. Named volumes keep the build between runs.
  module Container
    DIRECTORY = __dir__
    IMAGE = "kobako-soak"
    NAME = "kobako-soak-#{Process.pid}".freeze
    VOLUMES = { "kobako-soak-target" => "/target", "kobako-soak-bundle" => "/bundle",
                "kobako-soak-registry" => "/opt/cargo/registry" }.freeze

    module_function

    def available? = system("docker", "info", out: File::NULL, err: File::NULL)

    # The channel +rust-toolchain.toml+ pins, which the image installs.
    def channel(root: ROOT)
      File.read(File.join(root, "rust-toolchain.toml"))[/^channel\s*=\s*"([^"]+)"/, 1]
    end

    def build(root: ROOT)
      ["docker", "build", "--quiet", "--tag", IMAGE, "--build-arg", "CHANNEL=#{channel(root: root)}", DIRECTORY]
    end

    # The command soaking +paths+ for +budget+ seconds in the container. A
    # failed run's output outlives the container under +tmp/soak/linux+.
    def soak(paths, budget:, root: ROOT)
      mounts = VOLUMES.merge(root => "/src:ro", File.join(root, "tmp", "soak", "linux") => "/logs")
      volumes = mounts.flat_map { |source, mount| ["--volume", "#{source}:#{mount}"] }
      settings = { "CARGO_TARGET_DIR" => "/target", "BUNDLE_PATH" => "/bundle", "SOAK_LOGS" => "/logs",
                   "SOAK_BUDGET" => budget, "SOAK_RUNS" => ENV.fetch("SOAK_RUNS", RUNS) }.flat_map do |name, value|
        [
          "--env", "#{name}=#{value}"
        ]
      end
      ["docker", "run", "--rm", "--name", NAME, *volumes, *settings, IMAGE, "/src/tasks/support/soak/linux.sh", *paths]
    end

    def stop = system("docker", "kill", NAME, out: File::NULL, err: File::NULL)
  end
end
