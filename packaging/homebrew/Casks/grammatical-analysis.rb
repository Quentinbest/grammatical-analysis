cask "grammatical-analysis" do
  version "0.11.0"
  sha256 :no_check

  url "https://github.com/Quentinbest/grammatical-analysis/releases/download/v#{version}/Grammatical.Analysis_#{version}_universal.dmg"
  name "Grammatical Analysis"
  desc "Local-first English sentence structure and contextual word analysis desktop app"
  homepage "https://github.com/Quentinbest/grammatical-analysis"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :big_sur"

  app "Grammatical Analysis.app"

  zap trash: [
    "~/Library/Application Support/com.grammatical-analysis.app",
    "~/Library/Caches/com.grammatical-analysis.app",
    "~/Library/Logs/com.grammatical-analysis.app",
    "~/Library/Preferences/com.grammatical-analysis.app.plist",
  ]

  caveats <<~EOS
    Until a Developer ID certificate is provisioned, install or upgrade with:
      brew install --cask grammatical-analysis
      brew upgrade --cask grammatical-analysis

    If macOS Gatekeeper blocks the ad-hoc signed app on first launch, run:
      xattr -dr com.apple.quarantine "/Applications/Grammatical Analysis.app"

    Ad-hoc signed builds change code signature hashes on each release.
    After upgrading, re-enable Grammatical Analysis under:
      System Settings -> Privacy & Security -> Accessibility
  EOS
end
