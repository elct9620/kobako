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

    # The command soaking +paths+ for +budget+ seconds in the container.
    def soak(paths, budget:, root: ROOT)
      volumes = VOLUMES.flat_map { |volume, mount| ["--volume", "#{volume}:#{mount}"] }
      ["docker", "run", "--rm", "--name", NAME, "--volume", "#{root}:/src:ro", *volumes,
       "--env", "CARGO_TARGET_DIR=/target", "--env", "BUNDLE_PATH=/bundle", "--env", "SOAK_BUDGET=#{budget}",
       IMAGE, "/src/tasks/support/soak/linux.sh", *paths]
    end

    def stop = system("docker", "kill", NAME, out: File::NULL, err: File::NULL)
  end
end
