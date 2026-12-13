import sys
from pathlib import Path

import pytest


class SelectedFile:
    passed = False

    def pytest_configure(self, config):
        self.root = config.rootpath

    def pytest_runtest_logreport(self, report):
        if report.when == "call" and report.passed and not hasattr(report, "wasxfail"):
            path = report.nodeid.partition("::")[0]
            if (self.root / path).resolve() == selected:
                self.passed = True


selected = Path(sys.argv[-1]).resolve()
result = SelectedFile()
status = pytest.main(sys.argv[1:], plugins=[result])
if not status and not result.passed:
    sys.exit(f"No tests passed in {sys.argv[-1]}. Skips, XFAIL and XPASS do not count.")
sys.exit(status)
