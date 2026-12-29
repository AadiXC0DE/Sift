cask "sift" do
  version "2.5.0"
  sha256 "4e0b3a1eda30e02bd0ea8e3bab335dc21ca40fdf32eda576e8131c4cde5fcec9"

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
