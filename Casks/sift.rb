cask "sift" do
  version "2.2.0"
  sha256 "3b2b1be573ae5330df62c39eb079ca4bdfcfe13ecef298b65ff95199d9708c7d"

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
