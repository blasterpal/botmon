class Botmon < Formula
  desc "Monitor resource usage and history for local coding agents"
  homepage "https://github.com/blasterpal/botmon"
  url "https://github.com/blasterpal/botmon/releases/download/v0.1.0/botmon-0.1.0-aarch64-apple-darwin.tar.gz"
  version "0.1.0"
  sha256 "f3e655ae70c0819b4dc3cdf28b2c3d2f259a75652aaf4eb6b23afeed4abb7146"

  depends_on arch: :arm64
  depends_on :macos

  def install
    bin.install "botmon"
  end

  def caveats
    <<~EOS
      Run botmon to open the dashboard. If another collector is already
      running, stop it before enabling the Homebrew service.
      To collect only in this terminal, run botmon collect.
    EOS
  end

  service do
    run [opt_bin/"botmon", "collect"]
    keep_alive true
    run_at_load true
    process_type :background
  end

  test do
    assert_equal "botmon #{version}", shell_output("#{bin}/botmon --version").strip
  end
end
