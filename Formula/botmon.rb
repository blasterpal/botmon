class Botmon < Formula
  desc "Monitor resource usage and history for local coding agents"
  homepage "https://github.com/blasterpal/botmon"
  url "https://github.com/blasterpal/botmon/releases/download/v0.2.0/botmon-0.2.0-aarch64-apple-darwin.tar.gz"
  version "0.2.0"
  sha256 "5fbeb937d37635f930714013a7bfa96c6bd42252057546e0c8f70225ef64fdc3"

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
