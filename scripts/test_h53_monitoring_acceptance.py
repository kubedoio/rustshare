import unittest
from pathlib import Path
from unittest.mock import patch

from h53_monitoring_acceptance import prometheus_start_time, verify_exposition


class MetricsExpositionTest(unittest.TestCase):
    def test_bounded_labels_pass_and_private_marker_fails(self):
        clean = '\n'.join(
            [
                'http_requests_total{method="GET",path="<spa_fallback>",status="200"} 1',
                'http_requests_total{method="GET",path="/api/{*path}",status="404"} 1',
                'http_requests_total{method="OTHER",path="<spa_fallback>",status="405"} 1',
            ]
        )
        verify_exposition(clean, "synthetic-marker")

        with self.assertRaisesRegex(RuntimeError, "marker appeared"):
            verify_exposition(clean + '\n# synthetic-marker', "synthetic-marker")

    def test_unbounded_fallback_label_fails(self):
        with self.assertRaisesRegex(RuntimeError, "SPA fallback"):
            verify_exposition(
                'http_requests_total{method="GET",path="/private/name",status="200"} 1',
                "synthetic-marker",
            )

    def test_extension_method_label_is_required(self):
        with self.assertRaisesRegex(RuntimeError, "extension method"):
            verify_exposition(
                '\n'.join(
                    [
                        'http_requests_total{method="GET",path="<spa_fallback>",status="200"} 1',
                        'http_requests_total{method="GET",path="/api/{*path}",status="404"} 1',
                        'http_requests_total{method="X-PRIVATE",path="<spa_fallback>",status="405"} 1',
                    ]
                ),
                "synthetic-marker",
            )


class NginxMonitoringConfigTest(unittest.TestCase):
    def test_nginx_status_is_probed_and_alerted_on_probe_result(self):
        root = Path(__file__).resolve().parents[1]
        scrape_config = (root / "docker/monitoring/prometheus.yml").read_text()
        alert_config = (root / "docker/monitoring/alerts.yml").read_text()
        nginx_job = (
            scrape_config.split('job_name: elembra-nginx', 1)[1]
            .split('job_name:', 1)[0]
        )

        self.assertIn('metrics_path: /probe', nginx_job)
        self.assertIn('http://nginx:80/nginx-status', nginx_job)
        self.assertIn('replacement: blackbox-exporter:9115', nginx_job)
        self.assertIn(
            'expr: up{job="elembra-nginx"} == 0 or probe_success{job="elembra-nginx"} == 0',
            alert_config,
        )


class PrometheusRuntimeInfoTest(unittest.TestCase):
    @patch(
        "h53_monitoring_acceptance.get",
        return_value=(200, b'{"status":"success","data":{"startTime":"2026-12-01T20:12:37Z"}}'),
    )
    def test_reads_process_start_from_runtime_info_api(self, get):
        self.assertEqual(prometheus_start_time("http://prometheus"), 1796155957.0)
        get.assert_called_once_with("http://prometheus/api/v1/status/runtimeinfo")


if __name__ == "__main__":
    unittest.main()
