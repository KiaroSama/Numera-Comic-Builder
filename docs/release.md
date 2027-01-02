# Portable releases

Tag `2.4` identifies package `2.4.0`. Only this tag can enter the current release workflow. Earlier releases retain their original files. The publisher uses a self-signed certificate. Verify the pinned fingerprint independently before trusting downloads. The release page lists the actual published builds. A successful CI build alone produces downloadable test binaries. [Releases](https://github.com/KiaroSama/Numera-Comic-Builder/releases) · [CI](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)

The pinned SHA-256 fingerprint of the publisher certificate in DER format is `A32F6793460263A453BE7407F75F94F8B04EBEEFD2EDB318E0A1F4AEACE22720`. A self-signed certificate does not confer public trust. Compare this fingerprint with an independent copy before relying on it.

## What changed in 2.4

- Migrated direct text shaping from `rustybuzz 0.20.1` to `harfrust 0.16.2` (`font-types 0.12.7`, `read-fonts 0.47.0`), eliminating `RUSTSEC-2026-0206` while keeping the exact shaping fingerprint (`71b2a16043e4b2823b07082bdf21696051b2be1de47a0623844109099ee4f4ac`) and replay digests.
- Enforced `xtask release-licenses` inside the CI `Package and manifest integrity` job so missing upstream dependency license notices fail before tagging.
- Improved Windows Git Bash compatibility in release scripts (`MSYS2_ARG_CONV_EXCL`, CRLF trimming, `LC_ALL=C comm`, binary `sha256sum` marker normalization, and `python3` fallback).
- Replaced the README `tag` badge with `skills | 9 native` and removed the duplicate tags link.
- Portable installer recognizes `2.3.0` receipts alongside `0.1.0`, `2.0.0`, `2.1.0`, and `2.2.0`.
- `ttf-parser 0.25.1` (`RUSTSEC-2026-0192`, zero vulnerabilities) remains solely as a non-optional upstream dependency of `fontdue 0.9.5` and `pdf_oxide 0.3.83`.

## What changed in 2.3

- Bundled four native MIT writing and translation guides (`persian`, `persian-writing`, `avoid-ai-writing`, and `ux-writing`) directly under `skills/` across all 13 host formats and 17 manifests (nine native skills total). Every translation or translation review now requires loading all four guides alongside the English Humanizer guide.
- Merged 16 audit and regression fixes covering credential bearer redaction, cast identity role separation, ordered reference prompts, duplicate angle rejection, still-PNG (APNG) enforcement, zero-alpha visibility checks for sheets and individual crops, local art-only lettering reserves, shot-bound Story2Board appearance and render constraints, literal dash-leading Story2Board arguments, normalized non-empty geometry boxes, and same-aspect native anchor/placement validation.
- Upgraded pinned Rust toolchain to `1.101.0` and updated safe Cargo dependencies (`anyhow 1.0.107`, `flate2 1.2.0`, `pdf_oxide 0.3.83`, `rustix 1.1.7`, `serde_json 1.0.158`, `ureq 3.6.1`, `zip 9.10.1`).
- Reduced unnecessary allocations and repeated work on opaque PDF export (`Cow::Borrowed`), CPU page verification (direct scanline comparison), outline dilation (precomputed disk radii), and revision JSON/PNG verification.
- Portable installer preserves historical `2.2.0` pre-writing-skill receipt recognition while verifying `2.3.0` against the nine-skill inventory.

## What changed in 2.2

- A missing essential beat now leaves its source spans uncovered unless another mapped essential beat accounts for them. This makes omissions visible before review.
- An exact receipt replay can restore an accepted original after a reference changes. New submissions still require current references. Retrying a saved revision checks that the directory change reached storage.
- PNG comparisons check explicit gamma and chromaticity values. Derived grayscale references retain the source gamma. [New page revisions](project-format.md#color-evidence-for-page-revisions) preserve color evidence while unchanged books keep their existing hashes.
- MCP export previews now reject reserved book directories and explain when a page needs color conversion for PDF. While a source still needs review, `inspect` and the read-only `review` command show `needs_coverage` for a draft. They withhold approval digests until the source is ready.
- The portable installer recognizes the previous 2.1.0 release. The packaging check compares every Cargo identifier in the SPDX inventory with the locked dependency version.

For PDF delivery, check the source color profile before composing. A PNG with standalone gamma or chromaticity data needs a compatible ICC profile or explicit color conversion. If export reports this condition, normalize a copy of the source, compose a new revision and review it before publishing. The original approved book remains available.

## What changed in 2.1

- Check source coverage before asking for editorial approval. Inspect a specific book with `inspect --book`. A manual book can still proceed without source mapping.
- Run `cast sheet-chroma` before ordering companion artwork. Use `cast gallery` to compare every view offline, then record human approval separately. Image services must echo the attempt number on retries.
- Use `scene-report` to check how the adaptation handles individual facts. Use `storage-report` to see which files the book retains. Both reports leave editorial decisions untouched.
- Check the export disclosure before sharing a ZIP. A combined archive can include both editions, text maps, fonts and editable sources. Fixed-layout EPUB can include separately reviewed [page descriptions](project-format.md#reviewed-image-descriptions-for-epub).
- The installer checks ownership and concurrent changes during recovery. If it reports a conflict, preserve the reported file and resolve it before trying again.
- The current workflow publishes signed packages only. It checks the complete job list, the live coverage badge and the release inventory before publication.

## Choose and verify a download

| System | Target suffix | Archive |
| --- | --- | --- |
| Windows on Intel or AMD | x86_64-pc-windows-msvc | ZIP |
| Windows on Arm | aarch64-pc-windows-msvc | ZIP |
| Linux on Intel or AMD | x86_64-unknown-linux-gnu | tar.gz |
| Linux on Arm | aarch64-unknown-linux-gnu | tar.gz |

Each archive contains one native binary in `bin/`, 17 descriptors covering 13 host formats, five authoring and four writing skills, the shared configuration and eight command guides. Font and ICC notices travel with the installer. The SPDX inventory and Rust dependency notices are under `notices/`. The inventory includes optional and target-specific packages from the locked source tree. The four archives use the same product version. Release artifacts contain no source books, generated pages, model weights or credentials.

Check the SHA-256 of your download against its line in `SHA256SUMS`. For a signed release, obtain the expected certificate fingerprint from the publisher through a trusted channel. The signed checksum list covers the public `publisher.json`, which identifies the publisher, certificate fingerprint, tag, commit and CI build. The published certificate, detached signatures and GitHub attestations let you verify an archive before opening it. Replace the archive name and fingerprint below. OpenSSL and GitHub CLI are used here for verification.

```sh
archive=numera-comic-builder-2.4-x86_64-unknown-linux-gnu.tar.gz
openssl x509 -in publisher-cert.pem -noout -fingerprint -sha256
# Compare the fingerprint before trusting this key.
openssl x509 -in publisher-cert.pem -noout -pubkey > verified-publisher.pem
openssl dgst -sha256 -verify verified-publisher.pem -signature SHA256SUMS.sig SHA256SUMS
openssl dgst -sha256 -verify verified-publisher.pem -signature "$archive.sig" "$archive"
sha256sum "$archive"
gh attestation verify "$archive" --repo KiaroSama/Numera-Comic-Builder
```

After unpacking, use the same detached-signature command on `bin/numera-comic-builder` or `bin/numera-comic-builder.exe` with the adjacent `.sig`. Windows also exposes the Authenticode signer and RFC 3161 timestamp through `Get-AuthenticodeSignature`. A self-signed publisher needs an independently trusted certificate fingerprint.

## Build and publication evidence

The release workflow accepts a dispatch on an existing tag. Supply the successful CI run ID for the exact commit on the default branch. CI runs on dispatch and the release workflow also accepts older push runs for the same commit. The workflow waits for separate successful Gitleaks push jobs for the default branch and the tag at that commit. A stable release also requires all 18 CI jobs, including the native workspace tests and executable builds for every target. The release workflow checks each downloaded artifact's digest and executable architecture, then stages the files in `install/skill-files.txt`. GitHub Actions runs the Rust packaging commands.

Dispatch after CI has uploaded all four `binary-<target>` artifacts. Each contains the single executable at its root. Use the real run ID returned by GitHub.

```powershell
gh workflow run release.yml --repo KiaroSama/Numera-Comic-Builder --ref 2.4 -f ci_run_id=RUN_ID
```

Stable signing requires the existing protected environment `numera-signing`, an assigned reviewer, exact deployment tag policies for the chosen stable tag, and the package version on that tag. Both signing jobs use the protected environment and may request separate approvals. The Windows job checks the pinned certificate and uses the Windows SDK `signtool.exe` to sign both executables with an RFC 3161 timestamp. The packaging job verifies detached SHA-256 signatures for every executable, each archive and the checksum list. It also checks that a modified checksum list fails verification.

A stable release publishes 14 files. It includes four archives and their four signatures, the SPDX inventory, the publisher identity JSON, its certificate and public key, and the checksum list and its signature. The original `v0.1.0` tag retains its historical workflow and its six published prerelease files.

If publication is interrupted, rerun the failed GitHub Actions job within the artifact retention period. A new dispatch for the same tag, commit and CI build can recover the same draft from its original packaged artifact for seven days. The publisher verifies previously uploaded files, retries missing uploads and checks all public digests before marking the release complete. A retry of an already published release verifies its assets without replacing them. If a draft belongs to another operation, its bytes differ or its original artifact has expired, inspect the draft and prior run before making any changes.

The [native staging check](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.4/.github/scripts/stage-native-binary.ps1) compares the embedded PNG digest reported by `doctor` with the SHA-256 of `docs/brand/Logo.png` at the tested revision. Run `Get-FileHash docs/brand/Logo.png -Algorithm SHA256` to repeat the source check. Windows also extracts the executable icon. Extraction confirms that an icon exists. The PNG comparison establishes byte identity, while the publisher signature and attestation establish separate release evidence.

## Repository administrator setup

Run the following PowerShell 7 block as one command with an authenticated GitHub CLI account that administers this repository. It sets the repository description, homepage and topics, enables dependency alerts and Dependabot security updates, and disables automatic merging. The repository's CodeQL workflow runs advanced Rust analysis. Gitleaks and version update schedules are also defined in the repository. GitHub App installations require the account owner's selection of this repository in each app. The last three calls open those permission screens. Check each requested permission before accepting.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $PSNativeCommandUseErrorActionPreference = $true
    $repo = 'KiaroSama/Numera-Comic-Builder'
    gh api --method PUT "repos/$repo/vulnerability-alerts"
    gh api --method PUT "repos/$repo/automated-security-fixes"
    gh api --method PATCH "repos/$repo" -F allow_auto_merge=false --silent
    gh repo edit $repo --description 'Adapt novels into editable English comics with a Rust CLI, cast references and paired editions.' --homepage "https://github.com/$repo" --add-topic rust --add-topic manga --add-topic comics --add-topic image-generation --add-topic agent-skills
    Start-Process 'https://github.com/apps/socket-security/installations/new'
    Start-Process 'https://github.com/apps/semgrep-code/installations/new'
    Start-Process 'https://github.com/apps/coderabbitai/installations/new'
}
```

In repository Settings → Environments, protect `numera-signing` with at least one reviewer. Under deployment branches and tags choose selected tags, then allow the literal tag `2.4`. Use the same approved signing identity and custody process as the publisher's reference workflow. Add the non-secret environment variable `NUMERA_CERT_SHA256` as the expected DER certificate SHA-256 in hex, without colons. Add the environment secrets `NUMERA_SIGNING_PFX_BASE64` and `NUMERA_SIGNING_PASSWORD` directly through the account's trusted secret-management process. GitHub scopes environment secrets to their own repository. Do not pass private keys or passwords through a chat or commit. [Reference deployment](https://github.com/KiaroSama/Numera-Emoji-Mapper/deployments/numera-signing)

Protect stable tags with an active repository ruleset restricting tag creation, updates and deletion to release maintainers. Configure GitHub Actions to allow the pinned workflow actions and the release job's explicit permissions. Once an app is installed, use an actual pull request to confirm that it ran. Review the real check conclusions and findings before recording a bot or platform as verified.

### Windows signing on hosted runners

Only the protected release job imports the private key into its temporary user store. For a self-signed certificate the disposable Windows runner verifies the fingerprint, temporarily trusts the public leaf in the machine root store and removes it during cleanup. The signing step times out after eight minutes. Installing the CLI does not add the certificate to a reader’s trust store.
