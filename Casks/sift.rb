cask "sift" do
  version "2.2.1"
  sha256 "5f9f5c07dc0a85e54f6d2a008c9daaa38ccbc45d5566cb77b56dc794548961ff"

  url "https://github.com/AadiXC0DE/Sift/releases/download/v#{version}/Sift_#{version}_universal.dmg",
      verified: "github.com/AadiXC0DE/Sift/"
  name "Sift"
  desc "Keyboard-first Gmail client for macOS"
  homepage "https://usesift.xyz"

  depends_on macos: :ventura

  app "Sift.app"

  caveats <<~EOS
    One tiny macOS detour: Sift is not notarized by Apple yet.
    Homebrew verifies the download, but macOS may still show a warning.
    First-launch steps, including when Open Anyway is missing:
      https://usesift.xyz/download#first-launch
  EOS
end
