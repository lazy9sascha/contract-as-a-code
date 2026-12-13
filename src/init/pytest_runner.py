import sys
from pathlib import Path

import pytest


class SelectedFile:
    passed = False
    failed = False

    def pytest_configure(self, config):
        self.root = config.rootpath

    def pytest_runtest_logreport(self, report):
        if report.when != "call" or hasattr(report, "wasxfail"):
            return
        path = report.nodeid.partition("::")[0]
        if (self.root / path).resolve() != selected:
            return
        if report.passed:
            self.passed = True
        elif report.failed and not str(getattr(report, "longrepr", "")).startswith("[XPASS(strict)]"):
            self.failed = True


selected = Path(sys.argv[-1]).resolve()
result = SelectedFile()
status = pytest.main(sys.argv[1:], plugins=[result])
if status == 1 and result.failed:
    print("\nCAAC_TEST_FAILED")
if not status and not result.passed:
    sys.exit(f"No tests passed in {sys.argv[-1]}. Skips, XFAIL and XPASS do not count.")
sys.exit(status)
