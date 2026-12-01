import unittest

from h53_monitoring_acceptance import verify_exposition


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


if __name__ == "__main__":
    unittest.main()
