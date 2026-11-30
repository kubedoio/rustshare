#!/usr/bin/env python3
"""Decide whether Pilot log scans are complete and safe to qualify."""

from __future__ import annotations

import argparse
import json
import re

SERVICES = ("postgres", "rustfs", "backend", "nginx", "chat-observer", "chat-bootstrap")


def evaluate_scan_gate(
    combined_producer_status: int,
    combined_redactor_status: int,
    service_results: list[tuple[str, int, int]],
) -> dict[str, object]:
    if any(type(status) is not int or not 0 <= status <= 255 for status in (combined_producer_status, combined_redactor_status)):
        raise ValueError("invalid combined status")
    if len({service for service, _, _ in service_results}) != len(service_results):
        raise ValueError("duplicate service result")
    if any(service not in SERVICES for service, _, _ in service_results):
        raise ValueError("unknown service")
    if any(
        type(status) is not int or not 0 <= status <= 255
        for _, producer_status, redactor_status in service_results
        for status in (producer_status, redactor_status)
    ):
        raise ValueError("invalid service status")

    combined_match = combined_redactor_status == 10
    service_match = any(redactor_status == 10 for _, _, redactor_status in service_results)
    combined_result = (
        "sensitive_match" if combined_match
        else "no_match" if combined_producer_status == 0 and combined_redactor_status == 0
        else "failed"
    )
    services_complete = {service for service, _, _ in service_results} == set(SERVICES)
    producers_complete = combined_producer_status == 0 and all(
        producer_status == 0 for _, producer_status, _ in service_results
    )
    redactors_valid = combined_redactor_status in {0, 10} and all(
        redactor_status in {0, 10} for _, _, redactor_status in service_results
    )

    if combined_result == "failed":
        diagnostic_status = "failed"
    elif combined_match != service_match:
        diagnostic_status = "unresolved"
    elif not services_complete or not producers_complete or not redactors_valid:
        diagnostic_status = "incomplete"
    else:
        diagnostic_status = "complete"

    sensitive_match = combined_match or service_match
    qualification_safe = (
        diagnostic_status == "complete"
        and combined_result == "no_match"
        and not sensitive_match
    )
    return {
        "combined_log_scan_result": combined_result,
        "diagnostic_collection_status": diagnostic_status,
        "sensitive_match": sensitive_match,
        "qualification_safe": qualification_safe,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--combined-status", nargs=2, type=int, required=True)
    parser.add_argument("--service-result", nargs=3, action="append", default=[])
    args = parser.parse_args()
    try:
        service_results = []
        for service, producer_status, redactor_status in args.service_result:
            if not re.fullmatch(r"[0-9]+", producer_status) or not re.fullmatch(r"[0-9]+", redactor_status):
                raise ValueError("invalid service status")
            service_results.append((service, int(producer_status), int(redactor_status)))
        result = evaluate_scan_gate(
            *args.combined_status,
            service_results,
        )
    except Exception:
        print("Pilot log scan gate evaluation failed.")
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
