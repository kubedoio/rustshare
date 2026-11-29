#!/usr/bin/env python3
"""Verify a saved pilot image's archive graph and its Docker/BuildKit identities."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import tarfile
from pathlib import Path, PurePosixPath
from typing import Any


class ArchiveError(ValueError):
    pass


OCI_INDEX = "application/vnd.oci.image.index.v1+json"
OCI_MANIFEST = "application/vnd.oci.image.manifest.v1+json"
DOCKER_MANIFEST = "application/vnd.docker.distribution.manifest.v2+json"
OCI_CONFIG = "application/vnd.oci.image.config.v1+json"
DOCKER_CONFIG = "application/vnd.docker.container.image.v1+json"
ATTESTATION_TYPE = "attestation-manifest"
ATTESTATION_REFERENCE_TYPE = "vnd.docker.reference.type"
ATTESTATION_REFERENCE_DIGEST = "vnd.docker.reference.digest"
IMAGE_NAME_ANNOTATION = "io.containerd.image.name"
REFERENCE_NAME_ANNOTATION = "org.opencontainers.image.ref.name"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ArchiveError(message)


def digest_value(value: Any, field: str) -> str:
    require(
        isinstance(value, str) and re.fullmatch(r"sha256:[0-9a-f]{64}", value) is not None,
        f"invalid {field} digest",
    )
    return value


def file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def safe_path(value: Any, field: str) -> str:
    require(isinstance(value, str) and value, f"invalid {field} path")
    require("\\" not in value, f"invalid {field} path")
    require(not value.startswith("/") and all(part not in ("", ".", "..") for part in value.split("/")), f"unsafe {field} path")
    path = PurePosixPath(value)
    return path.as_posix()


class Archive:
    def __init__(self, path: Path):
        self.path = path
        self.tar = tarfile.open(path, "r:")
        self.members: dict[str, tarfile.TarInfo] = {}
        for member in self.tar.getmembers():
            raw_name = member.name[:-1] if member.isdir() and member.name.endswith("/") else member.name
            name = safe_path(raw_name, "archive member")
            if member.isdir():
                continue
            require(name not in self.members, f"duplicate archive member: {name}")
            require(member.isfile(), f"non-regular archive member: {name}")
            self.members[name] = member

    def close(self) -> None:
        self.tar.close()

    def bytes(self, path: str, *, limit: int = 64 * 1024 * 1024) -> bytes:
        name = safe_path(path, "referenced")
        member = self.members.get(name)
        require(member is not None, f"archive member is missing: {name}")
        require(member.size <= limit, f"archive metadata is too large: {name}")
        stream = self.tar.extractfile(member)
        require(stream is not None, f"archive member is unreadable: {name}")
        data = stream.read(limit + 1)
        require(len(data) == member.size and len(data) <= limit, f"archive member size mismatch: {name}")
        return data

    def member_sha256(self, path: str, *, expected_size: int | None = None) -> str:
        name = safe_path(path, "referenced")
        member = self.members.get(name)
        require(member is not None, f"archive member is missing: {name}")
        if expected_size is not None:
            require(member.size == expected_size, f"archive member size mismatch: {name}")
        stream = self.tar.extractfile(member)
        require(stream is not None, f"archive member is unreadable: {name}")
        digest = hashlib.sha256()
        size = 0
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            size += len(block)
            digest.update(block)
        require(size == member.size, f"archive member size mismatch: {name}")
        return digest.hexdigest()

    def json(self, path: str) -> dict[str, Any] | list[Any]:
        try:
            value = json.loads(self.bytes(path))
        except (json.JSONDecodeError, UnicodeDecodeError) as error:
            raise ArchiveError(f"invalid JSON archive member: {path}") from error
        require(isinstance(value, (dict, list)), f"invalid JSON structure: {path}")
        return value

    def blob(self, descriptor: dict[str, Any], field: str, *, load_data: bool = True) -> tuple[str, bytes | None]:
        require(isinstance(descriptor, dict), f"invalid {field} descriptor")
        digest = digest_value(descriptor.get("digest"), f"{field} descriptor")
        require(type(descriptor.get("size")) is int and descriptor["size"] >= 0, f"invalid {field} size")
        path = f"blobs/sha256/{digest.split(':', 1)[1]}"
        actual = self.member_sha256(path, expected_size=descriptor["size"])
        require(actual == digest.split(":", 1)[1], f"{field} digest mismatch")
        data = self.bytes(path) if load_data else None
        return digest, data


def expected_image_name(tag: str) -> str:
    require(bool(tag) and ":" in tag and "/" not in tag, "expected tag must be repository:tag")
    repository, _ = tag.rsplit(":", 1)
    if "." not in repository and ":" not in repository and repository != "localhost":
        return f"docker.io/library/{tag}"
    return tag


def _manifest_config(archive: Archive, descriptor: dict[str, Any]) -> tuple[str, dict[str, Any], str, list[str]]:
    media_type = descriptor.get("mediaType")
    require(media_type in (OCI_MANIFEST, DOCKER_MANIFEST), "unsupported image manifest media type")
    manifest_digest, manifest_bytes = archive.blob(descriptor, "image manifest")
    try:
        manifest = json.loads(manifest_bytes)
    except json.JSONDecodeError as error:
        raise ArchiveError("invalid image manifest JSON") from error
    require(isinstance(manifest, dict) and manifest.get("schemaVersion") == 2, "invalid image manifest")
    config_descriptor = manifest.get("config")
    require(isinstance(config_descriptor, dict), "image manifest has no config descriptor")
    config_digest, config_bytes = archive.blob(config_descriptor, "image config")
    require(config_descriptor.get("mediaType") in (OCI_CONFIG, DOCKER_CONFIG), "unsupported image config media type")
    try:
        config = json.loads(config_bytes)
    except json.JSONDecodeError as error:
        raise ArchiveError("invalid image config JSON") from error
    require(isinstance(config, dict), "invalid image config")
    rootfs = config.get("rootfs")
    require(isinstance(rootfs, dict) and rootfs.get("type") == "layers", "image config rootfs is invalid")
    diff_ids = rootfs.get("diff_ids")
    require(isinstance(diff_ids, list) and all(re.fullmatch(r"sha256:[0-9a-f]{64}", d or "") for d in diff_ids), "image config diff IDs are invalid")
    layers = manifest.get("layers")
    require(isinstance(layers, list), "image manifest layers are invalid")
    layer_digests = []
    for layer in layers:
        require(isinstance(layer, dict), "image layer descriptor is invalid")
        layer_digest, _ = archive.blob(layer, "image layer", load_data=False)
        layer_digests.append(layer_digest)
    require(len(diff_ids) == len(layer_digests), "image config and manifest layer counts differ")
    return manifest_digest, config, config_digest, layer_digests


def _oci_graph(archive: Archive, tag: str) -> dict[str, Any]:
    root = archive.json("index.json")
    require(isinstance(root, dict) and root.get("schemaVersion") == 2, "invalid OCI index")
    descriptors = root.get("manifests")
    require(isinstance(descriptors, list) and len(descriptors) == 1, "OCI archive must have exactly one tagged root descriptor")
    root_descriptor = descriptors[0]
    require(isinstance(root_descriptor, dict), "invalid OCI root descriptor")
    annotations = root_descriptor.get("annotations", {})
    require(isinstance(annotations, dict), "invalid OCI root annotations")
    image_name = expected_image_name(tag)
    require(annotations.get(IMAGE_NAME_ANNOTATION) == image_name, "OCI root image name does not match requested tag")
    require(annotations.get(REFERENCE_NAME_ANNOTATION) == tag.rsplit(":", 1)[1], "OCI root reference tag mismatch")
    root_digest = digest_value(root_descriptor.get("digest"), "OCI root")

    if root_descriptor.get("mediaType") in (OCI_MANIFEST, DOCKER_MANIFEST):
        manifest_digest, config, config_digest, layer_digests = _manifest_config(archive, root_descriptor)
        return {
            "ARCHIVE_FORMAT": "oci",
            "ARCHIVE_ROOT_DIGEST": root_digest,
            "ARCHIVE_ROOT_MEDIA_TYPE": root_descriptor["mediaType"],
            "ARCHIVE_MANIFEST_DIGEST": manifest_digest,
            "ARCHIVE_CONFIG_DIGEST": config_digest,
            "ARCHIVE_CONFIG": config,
            "ARCHIVE_LAYER_DIGESTS": layer_digests,
            "ARCHIVE_TARGET_DIGESTS": [root_digest, manifest_digest, config_digest],
        }

    require(root_descriptor.get("mediaType") == OCI_INDEX, "unsupported OCI root media type")
    root_index_digest, root_index_bytes = archive.blob(root_descriptor, "OCI root index")
    try:
        image_index = json.loads(root_index_bytes)
    except json.JSONDecodeError as error:
        raise ArchiveError("invalid nested OCI index JSON") from error
    require(isinstance(image_index, dict) and image_index.get("schemaVersion") == 2, "invalid nested OCI index")
    children = image_index.get("manifests")
    require(isinstance(children, list) and children, "nested OCI index has no descriptors")
    runnable: list[dict[str, Any]] = []
    attestation_descriptors: list[dict[str, Any]] = []
    for child in children:
        require(isinstance(child, dict), "invalid nested OCI descriptor")
        child_annotations = child.get("annotations", {})
        require(isinstance(child_annotations, dict), "invalid nested OCI annotations")
        if child_annotations.get(ATTESTATION_REFERENCE_TYPE) == ATTESTATION_TYPE:
            attestation_descriptors.append(child)
            continue
        platform = child.get("platform")
        require(isinstance(platform, dict), "OCI image descriptor has no platform")
        require(platform.get("os") != "unknown" and platform.get("architecture") != "unknown", "unknown platform is not a runnable image")
        runnable.append(child)
    require(len(runnable) == 1, "OCI archive must contain exactly one runnable platform image")
    image_descriptor = runnable[0]
    image_manifest_digest = digest_value(image_descriptor.get("digest"), "platform manifest")
    for attestation in attestation_descriptors:
        annotations = attestation["annotations"]
        require(
            annotations.get(ATTESTATION_REFERENCE_DIGEST) == image_manifest_digest,
            "OCI attestation descriptor does not reference the runnable image",
        )
        require(
            isinstance(attestation.get("platform"), dict)
            and attestation["platform"].get("os") == "unknown"
            and attestation["platform"].get("architecture") == "unknown",
            "OCI attestation descriptor platform is ambiguous",
        )
        # Check that the referenced attestation manifest is well-formed and content-addressed.
        attestation_digest, attestation_bytes = archive.blob(attestation, "OCI attestation manifest")
        try:
            attestation_manifest = json.loads(attestation_bytes)
        except json.JSONDecodeError as error:
            raise ArchiveError("invalid OCI attestation manifest JSON") from error
        require(
            isinstance(attestation_manifest, dict)
            and attestation_manifest.get("schemaVersion") == 2
            and isinstance(attestation_manifest.get("layers"), list),
            "invalid OCI attestation manifest",
        )
        for layer in attestation_manifest["layers"]:
            archive.blob(layer, "OCI attestation layer", load_data=False)

    manifest_digest, config, config_digest, layer_digests = _manifest_config(archive, image_descriptor)
    return {
        "ARCHIVE_FORMAT": "oci-index",
        "ARCHIVE_ROOT_DIGEST": root_index_digest,
        "ARCHIVE_ROOT_MEDIA_TYPE": root_descriptor["mediaType"],
        "ARCHIVE_MANIFEST_DIGEST": manifest_digest,
        "ARCHIVE_CONFIG_DIGEST": config_digest,
        "ARCHIVE_CONFIG": config,
        "ARCHIVE_LAYER_DIGESTS": layer_digests,
        "ARCHIVE_TARGET_DIGESTS": [root_digest, root_index_digest, image_manifest_digest, manifest_digest, config_digest],
    }


def _docker_graph(archive: Archive, tag: str) -> dict[str, Any]:
    entries = archive.json("manifest.json")
    require(isinstance(entries, list) and len(entries) == 1, "Docker archive must contain exactly one image entry")
    entry = entries[0]
    require(isinstance(entry, dict), "invalid Docker archive manifest entry")
    repo_tags = entry.get("RepoTags")
    require(isinstance(repo_tags, list) and repo_tags == [tag], "Docker archive must contain exactly the requested image tag")
    config_path = safe_path(entry.get("Config"), "Docker config")
    config_bytes = archive.bytes(config_path)
    config_digest = "sha256:" + hashlib.sha256(config_bytes).hexdigest()
    try:
        config = json.loads(config_bytes)
    except json.JSONDecodeError as error:
        raise ArchiveError("invalid Docker image config JSON") from error
    require(isinstance(config, dict), "invalid Docker image config")
    rootfs = config.get("rootfs")
    require(isinstance(rootfs, dict) and rootfs.get("type") == "layers", "Docker image config rootfs is invalid")
    diff_ids = rootfs.get("diff_ids")
    require(isinstance(diff_ids, list) and all(re.fullmatch(r"sha256:[0-9a-f]{64}", d or "") for d in diff_ids), "Docker config diff IDs are invalid")
    layer_paths = entry.get("Layers")
    require(isinstance(layer_paths, list) and len(layer_paths) == len(diff_ids), "Docker manifest/config layer counts differ")
    layer_digests = []
    for layer_path in layer_paths:
        layer_path = safe_path(layer_path, "Docker layer")
        layer_digest = "sha256:" + archive.member_sha256(layer_path)
        layer_digests.append(layer_digest)
    require(layer_digests == diff_ids, "Docker layer content does not match config DiffIDs")
    return {
        "ARCHIVE_FORMAT": "docker-archive",
        "ARCHIVE_ROOT_DIGEST": config_digest,
        "ARCHIVE_ROOT_MEDIA_TYPE": "docker-archive-config",
        "ARCHIVE_MANIFEST_DIGEST": "",
        "ARCHIVE_CONFIG_DIGEST": config_digest,
        "ARCHIVE_CONFIG": config,
        "ARCHIVE_LAYER_DIGESTS": layer_digests,
        "ARCHIVE_TARGET_DIGESTS": [config_digest],
    }


def _check_docker_manifest_sidecar(archive: Archive, tag: str, result: dict[str, Any]) -> None:
    if "manifest.json" not in archive.members or result["ARCHIVE_FORMAT"] == "docker-archive":
        return
    entries = archive.json("manifest.json")
    require(isinstance(entries, list) and len(entries) == 1, "OCI archive Docker sidecar must contain one image entry")
    entry = entries[0]
    require(isinstance(entry, dict) and entry.get("RepoTags") == [tag], "OCI archive Docker sidecar tag mismatch")
    config_path = safe_path(entry.get("Config"), "Docker sidecar config")
    config_digest = "sha256:" + hashlib.sha256(archive.bytes(config_path)).hexdigest()
    require(config_digest == result["ARCHIVE_CONFIG_DIGEST"], "OCI and Docker sidecar config digests differ")
    layers = entry.get("Layers")
    require(isinstance(layers, list), "OCI archive Docker sidecar layers are invalid")
    sidecar_digests = []
    for path in layers:
        sidecar_digests.append("sha256:" + archive.member_sha256(safe_path(path, "Docker sidecar layer")))
    require(sidecar_digests == result["ARCHIVE_LAYER_DIGESTS"], "OCI and Docker sidecar layer digests differ")


def inspect_archive(archive_path: Path, image_tag: str) -> dict[str, Any]:
    archive = Archive(archive_path)
    try:
        if "index.json" in archive.members:
            require("oci-layout" in archive.members, "OCI index has no oci-layout marker")
            oci_layout = archive.json("oci-layout")
            require(isinstance(oci_layout, dict) and oci_layout.get("imageLayoutVersion") == "1.0.0", "unsupported OCI layout version")
            result = _oci_graph(archive, image_tag)
            _check_docker_manifest_sidecar(archive, image_tag, result)
        else:
            require("manifest.json" in archive.members, "archive has neither OCI index nor Docker manifest")
            result = _docker_graph(archive, image_tag)
        result.pop("ARCHIVE_CONFIG")
        result["ARCHIVE_SHA256"] = file_sha256(archive_path)
        result["ARCHIVE_TOP_LEVEL_TARGET_DIGEST"] = result["ARCHIVE_ROOT_DIGEST"]
        return result
    finally:
        archive.close()


def verify_archive(
    archive_path: Path,
    image_tag: str,
    docker_engine_image_id: str,
    docker_inspect_path: Path,
    buildkit_metadata_path: Path,
) -> dict[str, Any]:
    docker_engine_image_id = digest_value(docker_engine_image_id, "Docker engine image ID")
    result = inspect_archive(archive_path, image_tag)
    archive = Archive(archive_path)
    try:
        # Re-read the bounded config JSON after the archive graph has established the
        # unique tagged target; layers are streamed for hashing and never buffered.
        if result["ARCHIVE_FORMAT"] == "oci-index":
            root = archive.json("index.json")
            top = root["manifests"][0]
            index = json.loads(archive.bytes(f"blobs/sha256/{top['digest'].split(':')[1]}"))
            descriptor = next(
                child for child in index["manifests"]
                if child.get("annotations", {}).get(ATTESTATION_REFERENCE_TYPE) != ATTESTATION_TYPE
            )
            manifest = json.loads(archive.bytes(f"blobs/sha256/{descriptor['digest'].split(':')[1]}"))
            config_descriptor = manifest["config"]
            config_bytes = archive.bytes(f"blobs/sha256/{config_descriptor['digest'].split(':')[1]}")
        elif result["ARCHIVE_FORMAT"] == "oci":
            root = archive.json("index.json")["manifests"][0]
            manifest = json.loads(archive.bytes(f"blobs/sha256/{root['digest'].split(':')[1]}"))
            config_descriptor = manifest["config"]
            config_bytes = archive.bytes(f"blobs/sha256/{config_descriptor['digest'].split(':')[1]}")
        else:
            entry = archive.json("manifest.json")[0]
            config_bytes = archive.bytes(safe_path(entry["Config"], "Docker config"))
        config = json.loads(config_bytes)
        require(hashlib.sha256(config_bytes).hexdigest() == result["ARCHIVE_CONFIG_DIGEST"].split(":")[1], "archive config changed during verification")
        require(
            docker_engine_image_id in result["ARCHIVE_TARGET_DIGESTS"],
            "Docker engine image ID is not bound to the unique tagged archive target",
        )
        try:
            docker_inspect = json.loads(docker_inspect_path.read_text(encoding="utf-8"))
            buildkit = json.loads(buildkit_metadata_path.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, UnicodeDecodeError) as error:
            raise ArchiveError("Docker inspect or BuildKit metadata is invalid JSON") from error
        require(isinstance(docker_inspect, list) and len(docker_inspect) == 1, "Docker inspect must contain exactly one image")
        inspect = docker_inspect[0]
        require(isinstance(inspect, dict) and inspect.get("Id") == docker_engine_image_id, "Docker inspect image ID mismatch")
        require(isinstance(buildkit, dict), "BuildKit metadata is invalid")
        has_buildkit_config = "containerimage.config.digest" in buildkit
        raw_buildkit_config = buildkit.get("containerimage.config.digest")
        # Buildx metadata normally includes the config digest. Some `--load`
        # exporters omit it; in that case the required image digest below must
        # bind to the archive graph, whose manifest binds the unique config blob.
        if has_buildkit_config:
            try:
                buildkit_config = digest_value(raw_buildkit_config, "BuildKit config")
            except ArchiveError as error:
                safe_value = (
                    repr(raw_buildkit_config)
                    if isinstance(raw_buildkit_config, str)
                    and re.fullmatch(r"sha256:[0-9a-f]{0,64}", raw_buildkit_config)
                    else "<noncanonical value>"
                )
                safe_keys = sorted(
                    key for key in buildkit
                    if isinstance(key, str) and re.fullmatch(r"[A-Za-z0-9._-]{1,80}", key)
                )
                raise ArchiveError(
                    f"invalid BuildKit config digest {safe_value}; metadata keys: {safe_keys}"
                ) from error
        else:
            buildkit_config = ""
        buildkit_digest = digest_value(buildkit.get("containerimage.digest"), "BuildKit image")
        require(
            not buildkit_config or buildkit_config == result["ARCHIVE_CONFIG_DIGEST"],
            "BuildKit config digest differs from archive config",
        )
        require(buildkit_digest in result["ARCHIVE_TARGET_DIGESTS"], "BuildKit image digest is not present in archive graph")
        require(docker_engine_image_id in result["ARCHIVE_TARGET_DIGESTS"], "Docker engine image ID is not bound to archive graph")
        require(inspect.get("Os") == config.get("os"), "Docker inspect OS differs from archive config")
        require(inspect.get("Architecture") == config.get("architecture"), "Docker inspect architecture differs from archive config")
        rootfs = inspect.get("RootFS", {})
        require(isinstance(rootfs, dict) and rootfs.get("Type") == "layers", "Docker inspect rootfs is invalid")
        require(rootfs.get("Layers") == config.get("rootfs", {}).get("diff_ids"), "Docker inspect rootfs differs from archive config")
        require(inspect.get("Config") == config.get("config"), "Docker inspect config differs from archive config")
        require(file_sha256(archive_path) == result["ARCHIVE_SHA256"], "archive changed during identity verification")
        result["DOCKER_ENGINE_IMAGE_ID"] = docker_engine_image_id
        result["DOCKER_IMAGE_ID_KIND"] = (
            "index" if docker_engine_image_id == result["ARCHIVE_ROOT_DIGEST"] and result["ARCHIVE_FORMAT"] == "oci-index"
            else "manifest" if docker_engine_image_id == result["ARCHIVE_MANIFEST_DIGEST"] and result["ARCHIVE_MANIFEST_DIGEST"]
            else "config"
        )
        result["BUILDKIT_CONFIG_DIGEST"] = buildkit_config
        result["BUILDKIT_CONFIG_DIGEST_SOURCE"] = "buildkit-metadata" if buildkit_config else "archive-graph"
        result["BUILDKIT_IMAGE_DIGEST"] = buildkit_digest
        return result
    finally:
        archive.close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--image-tag", required=True)
    parser.add_argument("--docker-engine-image-id", required=True)
    parser.add_argument("--docker-inspect", required=True, type=Path)
    parser.add_argument("--buildkit-metadata", required=True, type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    try:
        result = verify_archive(
            args.archive,
            args.image_tag,
            args.docker_engine_image_id,
            args.docker_inspect,
            args.buildkit_metadata,
        )
        output = json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n"
        if args.output:
            args.output.write_text(output, encoding="utf-8")
        else:
            print(output, end="")
    except Exception as error:
        print(f"Pilot image archive verification failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
