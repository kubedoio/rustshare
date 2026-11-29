# Pilot image BuildKit metadata investigation — 2026-11-29

## Failed qualification attempt

Protected-main Pilot Release run `46243854433` failed during archive identity verification with `invalid BuildKit config digest`. BuildKit logs recorded config `sha256:ad5b7403ac9c5b2966ab560221545f1231118a1eeaa993388b330f5759d82704`, platform manifest `sha256:b2ea63c2def62c196c1ab2e17d12ec9e8959971df9e1070091e15b62524b7d2d`, and manifest-list/Docker image ID `sha256:95e81f6cd155ea6b11c3e7f7d7684f62132ade550848da7261cfc30bbdce664f`.

Archive SHA-256 was `4d46f72e996af5f3889203add2b46346fc1515e37b168d47da5fee26ed40f08f`. The workflow failed before retaining the archive or running Trivy, and before disposable acceptance. The archive graph therefore cannot be independently checked for this attempt. It is **not qualified** and must not be promoted.

The Buildx metadata JSON was not retained, so the failure evidence does not distinguish an absent `containerimage.config.digest` field from a malformed value. Docker's current [Buildx build documentation](https://docs.docker.com/reference/cli/docker/buildx/build/) shows `--load --metadata-file` normally emits both `containerimage.config.digest` and `containerimage.digest`.

## Verification behavior

The follow-up requires `containerimage.digest` and verifies that it identifies the unique tagged image target in the saved OCI/Docker archive graph. That graph must resolve to one config blob whose digest is computed from its bytes. A present `containerimage.config.digest` must be a valid SHA-256 digest and equal the archive config digest; if Buildx omits that optional field, the archive graph supplies the config identity. Docker's image ID must independently match a root/index, manifest, or config identity in the same graph. Any mismatch, missing graph edge, extra runnable image, or secret/redaction failure blocks qualification.

## Decision

The failed run is diagnostic history only. A later protected-main candidate must be built once, retain its archive and metadata, pass exact-image SBOM and scan gates, and run disposable acceptance against that same artifact before it can be considered qualified.
