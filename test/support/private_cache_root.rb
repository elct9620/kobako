# frozen_string_literal: true

require "tmpdir"

# Redirects the compiled-artifact cache root (XDG_CACHE_HOME) to a private
# tmpdir for a block, so a test owns every cache entry and never touches the
# developer's real cache.
module PrivateCacheRoot
  def with_private_cache_root
    original = ENV.fetch("XDG_CACHE_HOME", nil)
    Dir.mktmpdir do |dir|
      ENV["XDG_CACHE_HOME"] = dir
      yield dir
    end
  ensure
    ENV["XDG_CACHE_HOME"] = original
  end

  # The artifacts the cache rooted at +dir+ holds.
  def cached_artifacts(dir) = Dir.glob(File.join(dir, "kobako", "*.cwasm"))
end
