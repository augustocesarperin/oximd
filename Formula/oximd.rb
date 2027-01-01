class Oximd < Formula
  desc "Convert PDF, Word, Excel, PowerPoint, EPUB and HTML to Markdown"
  homepage "https://github.com/augustocesarperin/oximd"
  version "2.0.0"
  license "AGPL-3.0-or-later"

  on_macos do
    on_arm do
      url "https://github.com/augustocesarperin/oximd/releases/download/v2.0.0/oximd-aarch64-apple-darwin.tar.gz"
      sha256 "7fef4bfb3c4e6a074858cc9f9c3b7fd5e889585b61821ea5994b5566782c46c5"
    end
    on_intel do
      url "https://github.com/augustocesarperin/oximd/releases/download/v2.0.0/oximd-x86_64-apple-darwin.tar.gz"
      sha256 "4a5760e798a8fd33df277ef3313219fc35c811e493a5de8772685fd009cea99b"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/augustocesarperin/oximd/releases/download/v2.0.0/oximd-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "bf21575d9f97223421e4d923635bc84ca51ce1685f91c4846e84f8cd1b322165"
    end
    on_intel do
      url "https://github.com/augustocesarperin/oximd/releases/download/v2.0.0/oximd-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "db064bda4b7d521cba855a4230a0fecf6cf38edece6b4a85167fbf527aeb463d"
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
