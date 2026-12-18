#!/usr/bin/env python3
"""Keep public share tokens out of Nginx access logs and referrers."""

from pathlib import Path
import re


config = (Path(__file__).resolve().parents[1] / "docker/nginx.conf").read_text()
log_format = re.search(r"log_format safe ([\s\S]*?);", config)
assert log_format, "Nginx must define the safe access log format"
assert "access_log /var/log/nginx/access.log safe;" in config
assert "access_log /var/log/nginx/access.log;" not in config
log_fields = set(re.findall(r"\$([a-zA-Z0-9_]+)", log_format.group(1)))
assert log_fields == {
    "remote_addr",
    "time_iso8601",
    "request_method",
    "status",
    "body_bytes_sent",
    "request_time",
    "upstream_response_time",
    "request_id",
}
assert config.count('add_header Referrer-Policy "no-referrer" always;') == 4
