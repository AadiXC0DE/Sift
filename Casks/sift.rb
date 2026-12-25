cask "sift" do
  version "2.0.0"
  sha256 "32421f7b38753a3ac139bc9582fac5c9132591dced683012a01124244010bc77"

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
