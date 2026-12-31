class Oximd < Formula
  desc "Convert PDF, Word, Excel, PowerPoint, EPUB and HTML to Markdown"
  homepage "https://github.com/augustocesarperin/oximd"
  version "@VERSION@"
  license "AGPL-3.0-or-later"

  on_macos do
    on_arm do
      url "https://github.com/augustocesarperin/oximd/releases/download/v@VERSION@/oximd-aarch64-apple-darwin.tar.gz"
      sha256 "@aarch64-apple-darwin@"
    end
    on_intel do
      url "https://github.com/augustocesarperin/oximd/releases/download/v@VERSION@/oximd-x86_64-apple-darwin.tar.gz"
      sha256 "@x86_64-apple-darwin@"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/augustocesarperin/oximd/releases/download/v@VERSION@/oximd-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "@aarch64-unknown-linux-gnu@"
    end
    on_intel do
      url "https://github.com/augustocesarperin/oximd/releases/download/v@VERSION@/oximd-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "@x86_64-unknown-linux-gnu@"
    end
  end

  def install
    bin.install "oximd"
  end

  test do
    (testpath/"page.html").write "<h1>Title</h1><p>Text</p>"
    system bin/"oximd", "page.html"
    assert_match "# Title", (testpath/"page.md").read
  end
end
