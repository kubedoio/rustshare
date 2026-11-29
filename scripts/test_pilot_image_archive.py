#!/usr/bin/env python3
"""Focused stdlib tests for archive-to-image identity binding."""

from __future__ import annotations

import hashlib
import importlib.util
import io
import json
import tarfile
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "inspect_pilot_image_archive", Path(__file__).with_name("inspect_pilot_image_archive.py")
)
ARCHIVE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader
SPEC.loader.exec_module(ARCHIVE)


def digest(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def json_bytes(value: object) -> bytes:
    return json.dumps(value, separators=(",", ":")).encode()


def write_tar(path: Path, entries: dict[str, bytes]) -> None:
    with tarfile.open(path, "w") as archive:
        for name, data in entries.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))


def oci_fixture(*, extra_image: bool = False) -> tuple[Path, str, str, str]:
    layer = b"layer payload"
    config = json_bytes({
        "architecture": "amd64", "os": "linux",
        "rootfs": {"type": "layers", "diff_ids": [digest(layer)]},
        "config": {},
    })
    config_desc = {"mediaType": ARCHIVE.OCI_CONFIG, "digest": digest(config), "size": len(config)}
    manifest = json_bytes({
        "schemaVersion": 2, "mediaType": ARCHIVE.OCI_MANIFEST,
        "config": config_desc,
        "layers": [{"mediaType": "application/vnd.oci.image.layer.v1.tar", "digest": digest(layer), "size": len(layer)}],
    })
    manifest_desc = {"mediaType": ARCHIVE.OCI_MANIFEST, "digest": digest(manifest), "size": len(manifest),
                     "platform": {"os": "linux", "architecture": "amd64"}}
    index = json_bytes({"schemaVersion": 2, "manifests": [manifest_desc] + ([manifest_desc] if extra_image else [])})
    root = {"mediaType": ARCHIVE.OCI_INDEX, "digest": digest(index), "size": len(index),
            "annotations": {ARCHIVE.IMAGE_NAME_ANNOTATION: "docker.io/library:pilot", ARCHIVE.REFERENCE_NAME_ANNOTATION: "pilot"}}
    # Correct normalized reference for rustshare-backend:pilot.
    root["annotations"][ARCHIVE.IMAGE_NAME_ANNOTATION] = "docker.io/library/rustshare-backend:pilot"
    top = json_bytes({"schemaVersion": 2, "manifests": [root]})
    index_digest = hashlib.sha256(index).hexdigest()
    entries = {
        "oci-layout": json_bytes({"imageLayoutVersion": "1.0.0"}),
        "index.json": top,
        f"blobs/sha256/{index_digest}": index,
        f"blobs/sha256/{hashlib.sha256(manifest).hexdigest()}": manifest,
        f"blobs/sha256/{hashlib.sha256(config).hexdigest()}": config,
        f"blobs/sha256/{hashlib.sha256(layer).hexdigest()}": layer,
    }
    path = Path(tempfile.mkstemp(suffix=".tar")[1])
    write_tar(path, entries)
    return path, digest(index), digest(manifest), digest(config)


def docker_fixture() -> tuple[Path, str]:
    layer = b"legacy layer"
    config = json_bytes({"architecture": "amd64", "os": "linux",
                         "rootfs": {"type": "layers", "diff_ids": [digest(layer)]}, "config": {}})
    config_name = hashlib.sha256(config).hexdigest() + ".json"
    path = Path(tempfile.mkstemp(suffix=".tar")[1])
    write_tar(path, {"manifest.json": json_bytes([{"Config": config_name, "RepoTags": ["rustshare-backend:pilot"], "Layers": ["layer/layer.tar"]}]),
                     config_name: config, "layer/layer.tar": layer})
    return path, digest(config)


class ArchiveTests(unittest.TestCase):
    def test_oci_index_binds_root_manifest_and_config(self):
        path, root, manifest, config = oci_fixture()
        try:
            result = ARCHIVE.inspect_archive(path, "rustshare-backend:pilot")
            self.assertEqual(result["ARCHIVE_ROOT_DIGEST"], root)
            self.assertEqual(result["ARCHIVE_MANIFEST_DIGEST"], manifest)
            self.assertEqual(result["ARCHIVE_CONFIG_DIGEST"], config)
            self.assertIn(root, result["ARCHIVE_TARGET_DIGESTS"])
            self.assertEqual(result["ARCHIVE_SHA256"], hashlib.sha256(path.read_bytes()).hexdigest())
        finally:
            path.unlink()

    def test_classic_docker_archive_uses_config_digest_and_diffids(self):
        path, config = docker_fixture()
        try:
            result = ARCHIVE.inspect_archive(path, "rustshare-backend:pilot")
            self.assertEqual(result["ARCHIVE_CONFIG_DIGEST"], config)
            self.assertEqual(result["ARCHIVE_ROOT_DIGEST"], config)
        finally:
            path.unlink()

    def test_full_verification_binds_engine_index_buildkit_and_trivy_config_id(self):
        path, root, _manifest, config_digest = oci_fixture()
        with tempfile.TemporaryDirectory() as directory:
            inspect_path = Path(directory) / "inspect.json"
            metadata_path = Path(directory) / "buildkit.json"
            inspect_path.write_text(json.dumps([{
                "Id": root, "Os": "linux", "Architecture": "amd64",
                "RootFS": {"Type": "layers", "Layers": [digest(b"layer payload")]},
                "Config": {},
            }]), encoding="utf-8")
            metadata_path.write_text(json.dumps({
                "containerimage.config.digest": config_digest,
                "containerimage.digest": root,
            }), encoding="utf-8")
            try:
                verified = ARCHIVE.verify_archive(path, "rustshare-backend:pilot", root, inspect_path, metadata_path)
                self.assertEqual(verified["DOCKER_IMAGE_ID_KIND"], "index")
                self.assertEqual(verified["ARCHIVE_CONFIG_DIGEST"], config_digest)
                self.assertEqual(verified["BUILDKIT_CONFIG_DIGEST_SOURCE"], "buildkit-metadata")
                metadata_path.write_text(json.dumps({"containerimage.digest": root}), encoding="utf-8")
                graph_verified = ARCHIVE.verify_archive(path, "rustshare-backend:pilot", root, inspect_path, metadata_path)
                self.assertEqual(graph_verified["BUILDKIT_CONFIG_DIGEST"], "")
                self.assertEqual(graph_verified["BUILDKIT_CONFIG_DIGEST_SOURCE"], "archive-graph")
                with self.assertRaisesRegex(ARCHIVE.ArchiveError, "not bound"):
                    ARCHIVE.verify_archive(path, "rustshare-backend:pilot", "sha256:" + "f" * 64, inspect_path, metadata_path)
                metadata_path.write_text(json.dumps({
                    "containerimage.config.digest": "invalid",
                    "containerimage.digest": root,
                }), encoding="utf-8")
                with self.assertRaisesRegex(ARCHIVE.ArchiveError, "invalid BuildKit config digest"):
                    ARCHIVE.verify_archive(path, "rustshare-backend:pilot", root, inspect_path, metadata_path)
                metadata_path.write_text(json.dumps({
                    "containerimage.config.digest": "sha256:" + "f" * 64,
                    "containerimage.digest": root,
                }), encoding="utf-8")
                with self.assertRaisesRegex(ARCHIVE.ArchiveError, "BuildKit config digest differs"):
                    ARCHIVE.verify_archive(path, "rustshare-backend:pilot", root, inspect_path, metadata_path)
            finally:
                path.unlink()

    def test_rejects_multiple_runnable_images(self):
        path, *_ = oci_fixture(extra_image=True)
        try:
            with self.assertRaisesRegex(ARCHIVE.ArchiveError, "exactly one runnable"):
                ARCHIVE.inspect_archive(path, "rustshare-backend:pilot")
        finally:
            path.unlink()

    def test_rejects_wrong_image_tag_and_malformed_paths(self):
        path, *_ = oci_fixture()
        try:
            with self.assertRaisesRegex(ARCHIVE.ArchiveError, "image name"):
                ARCHIVE.inspect_archive(path, "other:pilot")
        finally:
            path.unlink()
        for value in ("../escape", "/absolute", "a//b", "a/./b", "a/../b"):
            with self.subTest(value=value), self.assertRaises(ARCHIVE.ArchiveError):
                ARCHIVE.safe_path(value, "fixture")

    def test_rejects_wrong_config_or_index_digest(self):
        path, *_ = oci_fixture()
        try:
            with tarfile.open(path, "r:") as source:
                entries = {m.name: source.extractfile(m).read() for m in source.getmembers() if m.isfile()}
            index_path = next(k for k in entries if k.startswith("blobs/sha256/") and json.loads(entries[k]).get("manifests"))
            index = json.loads(entries[index_path])
            index["manifests"][0]["digest"] = "sha256:" + "0" * 64
            entries[index_path] = json_bytes(index)
            write_tar(path, entries)
            with self.assertRaisesRegex(ARCHIVE.ArchiveError, "digest mismatch"):
                ARCHIVE.inspect_archive(path, "rustshare-backend:pilot")
        finally:
            path.unlink()

    def test_rejects_corrupted_config_blob(self):
        path, *_ = oci_fixture()
        try:
            with tarfile.open(path, "r:") as source:
                entries = {m.name: source.extractfile(m).read() for m in source.getmembers() if m.isfile()}
            config_path = next(k for k, value in entries.items() if k.startswith("blobs/sha256/") and b'"rootfs"' in value)
            entries[config_path] = b"X" + entries[config_path][1:]
            write_tar(path, entries)
            with self.assertRaisesRegex(ARCHIVE.ArchiveError, "image config digest mismatch"):
                ARCHIVE.inspect_archive(path, "rustshare-backend:pilot")
        finally:
            path.unlink()


if __name__ == "__main__":
    unittest.main()
