# Froxel store listings

Use fastlane from the repository root with Ruby, fastlane and Python Pillow installed.
The App Store Connect record is 6827318762. Both stores use `com.lonje.froxel`.
Deliver reads the listing key and issuer from the ignored `secrets/ios/` directory.
Supply uses Google Application Default Credentials with the androidpublisher scope
or a service account selected by `GOOGLE_APPLICATION_CREDENTIALS`.

## Read and compare

    fastlane diff
    fastlane diff only:play
    fastlane diff only:apple platform:ios,macos
    fastlane pull only:apple
    fastlane pull only:play

Diff downloads into a temporary directory. It reports text differences and compares
image content because stores re-encode images. Apple's screenshots are left out: they are
not in this repository. Pull overwrites matching local files
after a successful download. Inspect Git changes and remove obsolete local screenshots
before replacing a gallery. Play shares its numeric screenshot filenames with F-Droid.
Apple contact details and review notes stay out of this public repository.

## Where the text lives (2026-12-15)

- Google Play and F-Droid: `metadata/android/<language>/` (title, short and full
  description), en-US and 33 translations. This is F-Droid's copy. The texts are edited in
  the infrastructure repository (`infra/googleplay/listings/froxel/`, since 2026-12-20), from
  which Google Play gets them through Terraform, and copied here after a change.
  `push_play` sends only the images, which stay here.
- App Store: each version's description, keywords, promotional text and URLs are in
  Terraform in the infrastructure repository (`infra/appstore/texts/froxel/`); this folder
  keeps release notes, copyright and App Review details. `pull` drops the text files.

## Update a listing

Review the diff and obtain approval for each store update first.

    fastlane push_apple platform:ios
    fastlane push_apple platform:macos
    fastlane push_play images:true

The Apple commands send text only; `images:true` on Play replaces its gallery. Apple needs an editable version.
App information, categories, privacy links and permissions are managed in the
studio Terraform configuration. Builds, release notes and review submissions
follow [the release workflow](../docs/releasing.md). The Microsoft Store package
and release notes go through `tools/msstore_submit.py`.

App Store screenshots moved to the infrastructure repository on 2026-12-20 (`infra/appstore/screenshots/`), and
Terraform places them (`infra/appstore/screenshots.tf`, App Asset Library); `push_apple screenshots:true` refuses.
