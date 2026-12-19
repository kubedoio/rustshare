#!/usr/bin/env python3
"""Require both release images to share a successful main qualification run."""

import argparse
import json
import re
import subprocess
import sys


def gh(*args):
    result = subprocess.run(["gh", *args], check=True, capture_output=True, text=True)
    return result.stdout


def qualification_runs(image, repo, source_sha, server_url):
    statement = json.loads(
        gh(
            "attestation",
            "verify",
            image,
            "--repo",
            repo,
            "--signer-workflow",
            f"{repo}/.github/workflows/release.yml",
            "--source-digest",
            source_sha,
            "--source-ref",
            "refs/heads/main",
            "--format",
            "json",
        )
    )
    runs = set()
    for item in statement:
        predicate = item.get("verificationResult", {}).get("statement", {}).get("predicate", {})
        invocation = (
            predicate.get("runDetails", {})
            .get("metadata", {})
            .get("invocationId", "")
        )
        prefix = f"{server_url.rstrip('/')}/{repo}/actions/runs/"
        match = re.fullmatch(re.escape(prefix) + r"(\d+)/attempts/(\d+)", invocation)
        if match:
            runs.add((match.group(1), match.group(2)))
    return runs


def successful_qualification(run_id, attempt, repo, source_sha):
    details = json.loads(
        gh(
            "run",
            "view",
            run_id,
            "--attempt",
            attempt,
            "--repo",
            repo,
            "--json",
            "databaseId,attempt,conclusion,status,event,headBranch,headSha,workflowName,jobs",
        )
    )
    basic_run_identity = (
        details.get("databaseId") == int(run_id)
        and details.get("attempt") == int(attempt)
        and details.get("conclusion") == "success"
        and details.get("status") == "completed"
        and details.get("event") == "workflow_dispatch"
        and details.get("headBranch") == "main"
        and details.get("headSha") == source_sha
        and details.get("workflowName") == "Release"
    )
    if not basic_run_identity:
        return False

    jobs = {job.get("name"): job for job in details.get("jobs", [])}
    required_steps = {
        "Build and push Docker image": (
            "Build and push candidate",
            "Build and push observer candidate",
        ),
        "Attest artifacts": ("Attest Docker image", "Attest Chat observer image"),
        "Publish verified image references": ("Publish verified image references",),
    }
    for job_name, step_names in required_steps.items():
        job = jobs.get(job_name)
        if not job or job.get("conclusion") != "success" or job.get("status") != "completed":
            return False
        steps = {step.get("name"): step for step in job.get("steps", [])}
        if any(
            not (step := steps.get(step_name))
            or step.get("conclusion") != "success"
            or step.get("status") != "completed"
            for step_name in step_names
        ):
            return False
    return True


def image_labels(image):
    reference = image.removeprefix("oci://")
    subprocess.run(["docker", "pull", reference], check=True, capture_output=True, text=True)
    result = subprocess.run(
        ["docker", "image", "inspect", reference, "--format", '{{json .Config.Labels}}'],
        check=True, capture_output=True, text=True,
    )
    return json.loads(result.stdout)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", required=True)
    parser.add_argument("--source-sha", required=True)
    parser.add_argument("--server-url", default="https://github.com")
    parser.add_argument("--version", required=True)
    parser.add_argument("--github-output")
    parser.add_argument("backend_image")
    parser.add_argument("observer_image")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.source_sha):
        parser.error("--source-sha must be a full lowercase commit SHA")

    backend_runs = qualification_runs(args.backend_image, args.repo, args.source_sha, args.server_url)
    observer_runs = qualification_runs(args.observer_image, args.repo, args.source_sha, args.server_url)
    for run_id, attempt in sorted(backend_runs & observer_runs):
        if successful_qualification(run_id, attempt, args.repo, args.source_sha):
            for image in (args.backend_image, args.observer_image):
                labels = image_labels(image)
                if labels.get("org.opencontainers.image.version") != args.version:
                    print("Qualified image OCI version does not match the requested release version.", file=sys.stderr)
                    return 1
                if labels.get("org.opencontainers.image.revision") != args.source_sha:
                    print("Qualified image OCI revision does not match the requested source commit.", file=sys.stderr)
                    return 1
            if args.github_output:
                with open(args.github_output, "a", encoding="utf-8") as output:
                    output.write(f"qualification_run_id={run_id}\nqualification_attempt={attempt}\n")
            print(f"Both release images are attested by successful qualification run {run_id}, attempt {attempt}.")
            return 0
    print("No shared successful main-branch qualification attests both release image digests.", file=sys.stderr)
    return 1


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except subprocess.CalledProcessError as error:
        detail = (error.stderr or "").strip()
        print(f"GitHub attestation/run verification failed: {detail or error}", file=sys.stderr)
        raise SystemExit(1)
